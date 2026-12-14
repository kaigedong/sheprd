//! Open pull requests: the query, its parsing (CI checks, merge state,
//! Greptile's score from trusted bots only), the conditions `pr_agents`
//! matches, and the requirements `pr_check` waits on.

use super::{MAX_PR_PAGES, Result, graphql, next_cursor, repo_slug};
use serde_json::Value;
use sheprd_automation::{PrCheck, PrCondition, PrEvent};
use sheprd_core_client::agent::Until;
use std::path::Path;

/// Trusted GitHub bot logins for Greptile reviews/comments.
const GREPTILE_BOT_LOGINS: &[&str] = &[
    "greptile",
    "greptile[bot]",
    "greptile-apps",
    "greptile-apps[bot]",
];

/// What a pull request is and where it stands, without its conversation.
macro_rules! pr_state_fields {
    () => {
        r#"
        number
        title
        url
        headRefName
        baseRefName
        headRefOid
        isCrossRepository
        headRepositoryOwner { login }
        baseRepository { owner { login } }
        reviewDecision
        mergeStateStatus
        commits(last: 1) {
          nodes {
            commit {
              statusCheckRollup {
                state
                contexts(first: 100) {
                  pageInfo { hasNextPage endCursor }
                  nodes {
                    __typename
                    ... on CheckRun { name status conclusion checkSuite { app { slug } } }
                    ... on StatusContext { context state }
                  }
                }
              }
            }
          }
        }
"#
    };
}

/// What a query that needs Greptile's review reads too.
macro_rules! pr_conversation_fields {
    () => {
        r#"
        comments(last: 30) {
          nodes {
            id
            updatedAt
            body
            author { __typename login }
          }
        }
        reviews(last: 20) {
          nodes {
            id
            updatedAt
            state
            commit { oid }
            body
            author { __typename login }
          }
        }
"#
    };
}

macro_rules! open_prs_query {
    ($($fields:expr),+) => {
        concat!(
            r#"query($owner: String!, $repo: String!, $after: String) {
  repository(owner: $owner, name: $repo) {
    pullRequests(first: 50, after: $after, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes {"#,
            $($fields,)+
            "      }\n    }\n  }\n}"
        )
    };
}

const OPEN_PRS_QUERY: &str = open_prs_query!(pr_state_fields!(), pr_conversation_fields!());

/// [`OPEN_PRS_QUERY`] without comments and reviews: asked every minute, so
/// it leaves out what makes up most of the answer.
const OPEN_PR_STATES_QUERY: &str = open_prs_query!(pr_state_fields!());

const PR_QUERY: &str = concat!(
    r#"query($owner: String!, $repo: String!, $number: Int!) {
  repository(owner: $owner, name: $repo) {
    pullRequest(number: $number) {
      state"#,
    pr_state_fields!(),
    pr_conversation_fields!(),
    "    }\n  }\n}"
);

/// The checks of one pull request's head commit past those listed with it.
const CHECKS_QUERY: &str = r#"query($owner: String!, $repo: String!, $number: Int!, $after: String!) {
  repository(owner: $owner, name: $repo) {
    pullRequest(number: $number) {
      headRefOid
      commits(last: 1) {
        nodes {
          commit {
            statusCheckRollup {
              state
              contexts(first: 100, after: $after) {
                pageInfo { hasNextPage endCursor }
                nodes {
                  __typename
                  ... on CheckRun { name status conclusion checkSuite { app { slug } } }
                  ... on StatusContext { context state }
                }
              }
            }
          }
        }
      }
    }
  }
}"#;

/// The most further pages of checks read of one pull request.
const MAX_CHECK_PAGES: usize = 20;
const ROLLUP: &str = "/commits/nodes/0/commit/statusCheckRollup";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GreptileReview {
    pub score: u8,
    pub fingerprint: String,
    /// The commit it reviewed: a review's own, or the one Greptile's
    /// summary comment links as its last reviewed commit.
    pub commit: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub head_branch: String,
    pub base_branch: String,
    pub head_sha: String,
    /// GitHub's `isCrossRepository`; `true` when unknown so parsing fails closed.
    pub cross_repository: bool,
    /// Login owning the head repository; `None` when GitHub omits it (deleted fork).
    pub head_owner: Option<String>,
    /// Login owning the base repository the pull request targets.
    pub base_owner: Option<String>,
    pub review_decision: Option<String>,
    pub merge_state: Option<String>,
    pub failed_checks: Vec<String>,
    /// Checks still queued or running on the head commit.
    pub pending_checks: Vec<String>,
    /// Checks on the head commit that were cancelled rather than finished.
    pub cancelled_checks: Vec<String>,
    /// GitHub's verdict over every check of the head commit, which still
    /// counts the checks past the first 100 this query lists; `None` when
    /// the commit has no checks.
    pub ci_state: Option<String>,
    /// Greptile's own check is still running, so its score may be stale.
    pub greptile_pending: bool,
    pub greptile: Option<GreptileReview>,
}

impl PullRequest {
    /// Whether the head branch lives in the base repository itself, so only
    /// people with push access to it could have written the branch. Fork pull
    /// requests, and any whose ownership GitHub did not report, are untrusted.
    pub fn is_same_repository(&self) -> bool {
        !self.cross_repository
            && matches!(
                (self.head_owner.as_deref(), self.base_owner.as_deref()),
                (Some(head), Some(base)) if head.eq_ignore_ascii_case(base)
            )
    }
}

/// Lists open PRs across bounded GraphQL pages, returning `(owner/repo, prs)`.
pub fn list_open_prs(
    repo: &Path,
    gh: Option<&Path>,
    until: Until<'_>,
) -> Result<(String, Vec<PullRequest>)> {
    list_prs(repo, gh, OPEN_PRS_QUERY, until)
}

/// [`list_open_prs`] with each one's checks, review decision and merge state
/// but no Greptile review: what `sheprd.on_pr` polls.
pub fn list_pr_states(
    repo: &Path,
    gh: Option<&Path>,
    until: Until<'_>,
) -> Result<(String, Vec<PullRequest>)> {
    list_prs(repo, gh, OPEN_PR_STATES_QUERY, until)
}

fn list_prs(
    repo: &Path,
    gh: Option<&Path>,
    query: &str,
    until: Until<'_>,
) -> Result<(String, Vec<PullRequest>)> {
    let (owner, name) = repo_slug(repo)?;
    let slug = format!("{owner}/{name}");
    let mut prs = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PR_PAGES {
        let data = graphql(
            repo,
            gh,
            query,
            &owner,
            &name,
            after.as_deref().map(|after| ("after", after)).as_slice(),
            until,
        )?;
        let mut data = data;
        if let Some(nodes) = data
            .pointer_mut("/data/repository/pullRequests/nodes")
            .and_then(Value::as_array_mut)
        {
            for node in nodes {
                read_all_checks(repo, gh, (&owner, &name), node, until)?;
            }
        }
        let (page_prs, next) = parse_open_prs_page(&data);
        prs.extend(page_prs);
        match next {
            Some(cursor) => after = Some(cursor),
            None => break,
        }
    }
    Ok((slug, prs))
}

pub fn parse_open_prs_page(body: &Value) -> (Vec<PullRequest>, Option<String>) {
    let prs = body
        .pointer("/data/repository/pullRequests/nodes")
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().filter_map(parse_pr_node).collect())
        .unwrap_or_default();
    (prs, next_cursor(body, "pullRequests"))
}

/// Whether `author` is a genuine Greptile GitHub App bot (never a regular user
/// or arbitrary substring match).
pub(super) fn is_trusted_greptile_author(author: Option<&Value>) -> bool {
    let Some(author) = author else {
        return false;
    };
    let typename = author
        .get("__typename")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if typename != "Bot" {
        return false;
    }
    let Some(login) = author.get("login").and_then(Value::as_str) else {
        return false;
    };
    let lower = login.to_ascii_lowercase();
    GREPTILE_BOT_LOGINS.contains(&lower.as_str())
}

fn is_trusted_greptile_check(context: &Value, name: &str) -> bool {
    if let Some(slug) = context
        .pointer("/checkSuite/app/slug")
        .and_then(Value::as_str)
    {
        return matches!(
            slug.to_ascii_lowercase().as_str(),
            "greptile" | "greptile-apps"
        );
    }
    matches!(
        name.to_ascii_lowercase().as_str(),
        "greptile" | "greptile review"
    )
}

fn parse_pr_node(node: &Value) -> Option<PullRequest> {
    let number = node.get("number")?.as_u64()?;
    let title = node.get("title")?.as_str()?.to_owned();
    let url = node.get("url")?.as_str()?.to_owned();
    let head_branch = node.get("headRefName")?.as_str()?.to_owned();
    let base_branch = node
        .get("baseRefName")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let head_sha = node.get("headRefOid")?.as_str()?.to_owned();
    let cross_repository = node
        .get("isCrossRepository")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let head_owner = node
        .pointer("/headRepositoryOwner/login")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let base_owner = node
        .pointer("/baseRepository/owner/login")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let review_decision = node
        .get("reviewDecision")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let merge_state = node
        .get("mergeStateStatus")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut failed_checks = Vec::new();
    let mut pending_checks = Vec::new();
    let mut cancelled_checks = Vec::new();
    let ci_state = node
        .pointer("/commits/nodes/0/commit/statusCheckRollup/state")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut greptile_pending = false;
    let mut greptile_check_failed = false;
    if let Some(contexts) = node
        .pointer("/commits/nodes/0/commit/statusCheckRollup/contexts/nodes")
        .and_then(Value::as_array)
    {
        for context in contexts {
            let typename = context
                .get("__typename")
                .and_then(Value::as_str)
                .unwrap_or_default();
            match typename {
                "CheckRun" => {
                    let name = context
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let conclusion = context
                        .get("conclusion")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let status = context
                        .get("status")
                        .and_then(Value::as_str)
                        .unwrap_or("COMPLETED");
                    if status != "COMPLETED" {
                        pending_checks.push(name.to_owned());
                        greptile_pending |= is_trusted_greptile_check(context, name);
                    } else if matches!(conclusion, "CANCELLED" | "STALE") {
                        cancelled_checks.push(name.to_owned());
                    }
                    if matches!(
                        conclusion,
                        "FAILURE" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED"
                    ) {
                        if !name.is_empty() {
                            failed_checks.push(name.to_owned());
                        }
                        if is_trusted_greptile_check(context, name) {
                            greptile_check_failed = true;
                        }
                    }
                }
                "StatusContext" => {
                    let name = context
                        .get("context")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let state = context
                        .get("state")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if matches!(state, "PENDING" | "EXPECTED") {
                        pending_checks.push(name.to_owned());
                        greptile_pending |= is_trusted_greptile_check(context, name);
                    }
                    if matches!(state, "FAILURE" | "ERROR") {
                        if !name.is_empty() {
                            failed_checks.push(name.to_owned());
                        }
                        if is_trusted_greptile_check(context, name) {
                            greptile_check_failed = true;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut latest_greptile: Option<(String, GreptileReview)> = None;
    for path in ["/comments/nodes", "/reviews/nodes"] {
        if let Some(entries) = node.pointer(path).and_then(Value::as_array) {
            for entry in entries {
                if !is_trusted_greptile_author(entry.get("author")) {
                    continue;
                }
                let body = entry
                    .get("body")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let Some(score) = parse_greptile_score(body) else {
                    continue;
                };
                let updated = entry
                    .get("updatedAt")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let id = entry.get("id").and_then(Value::as_str).unwrap_or_default();
                let fingerprint = format!("{id}:{updated}:{score}");
                let commit = entry
                    .pointer("/commit/oid")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| reviewed_commit(body));
                let newer = latest_greptile
                    .as_ref()
                    .is_none_or(|(prev_updated, _)| updated >= *prev_updated);
                if newer {
                    latest_greptile = Some((
                        updated,
                        GreptileReview {
                            score,
                            fingerprint,
                            commit,
                        },
                    ));
                }
            }
        }
    }
    let greptile = latest_greptile.map(|(_, review)| review).or_else(|| {
        greptile_check_failed.then(|| GreptileReview {
            score: 0,
            fingerprint: format!("check:{head_sha}"),
            commit: Some(head_sha.clone()),
        })
    });
    Some(PullRequest {
        number,
        title,
        url,
        head_branch,
        base_branch,
        head_sha,
        cross_repository,
        head_owner,
        base_owner,
        review_decision,
        merge_state,
        failed_checks,
        pending_checks,
        cancelled_checks,
        ci_state,
        greptile_pending,
        greptile,
    })
}

/// Extracts Greptile's `N/5` confidence/review score from a comment or review body.
pub fn parse_greptile_score(body: &str) -> Option<u8> {
    let bytes = body.as_bytes();
    let mut best: Option<u8> = None;
    for index in 0..bytes.len() {
        if bytes[index] != b'/' || index == 0 || index + 1 >= bytes.len() {
            continue;
        }
        let digit = bytes[index - 1];
        let denom = bytes[index + 1];
        if !digit.is_ascii_digit() || denom != b'5' {
            continue;
        }
        if index >= 2 && bytes[index - 2].is_ascii_digit() {
            continue;
        }
        if index + 2 < bytes.len() && bytes[index + 2].is_ascii_digit() {
            continue;
        }
        let score = digit - b'0';
        if score <= 5 {
            let line_start = body[..index].rfind('\n').map_or(0, |pos| pos + 1);
            let line_end = body[index..]
                .find('\n')
                .map_or(body.len(), |pos| index + pos);
            let line = body[line_start..line_end].to_ascii_lowercase();
            if line.contains("confidence") || line.contains("score") || line.contains("greptile") {
                return Some(score);
            }
            best = Some(score);
        }
    }
    best
}

/// Whether `pr` satisfies `condition`, returning a review-level fingerprint when matched.
pub fn matches_pr_condition(pr: &PullRequest, condition: PrCondition) -> Option<String> {
    match condition {
        PrCondition::GreptileBelow5 => pr
            .greptile
            .as_ref()
            .filter(|review| review.score < 5)
            .map(|review| format!("{}:{}", pr.head_sha, review.fingerprint)),
        PrCondition::CiFailed => (!pr.failed_checks.is_empty()).then(|| {
            let mut failed = pr.failed_checks.clone();
            failed.sort();
            format!("{}:{}", pr.head_sha, failed.join(","))
        }),
        PrCondition::ChangesRequested => (pr.review_decision.as_deref()
            == Some("CHANGES_REQUESTED"))
        .then(|| format!("{}:changes_requested", pr.head_sha)),
        PrCondition::Conflicts => {
            matches!(pr.merge_state.as_deref(), Some("CONFLICTING" | "DIRTY"))
                .then(|| format!("{}:conflicts", pr.head_sha))
        }
        PrCondition::Any => Some(pr.head_sha.clone()),
    }
}

/// Whether `pr` is in the state `on` names. But for `CheckFailed`, CI counts once no check is still
/// running, so a failure comes with every check that failed, and a commit
/// with no checks neither passed nor failed. Checks that were only cancelled
/// are no failure: a newer push or a person did that.
pub fn happened(pr: &PullRequest, on: PrEvent) -> bool {
    match on {
        PrEvent::Approved => pr.review_decision.as_deref() == Some("APPROVED"),
        PrEvent::ChangesRequested => {
            matches_pr_condition(pr, PrCondition::ChangesRequested).is_some()
        }
        PrEvent::CheckFailed => check_failed(pr),
        PrEvent::CiFailed => pr.pending_checks.is_empty() && check_failed(pr),
        PrEvent::CiPassed => pr.ci_state.is_some() && matches!(ci_gate(pr), PrGate::Passed(_)),
        PrEvent::Conflicts => matches_pr_condition(pr, PrCondition::Conflicts).is_some(),
    }
}

/// Adds to the pull request `node` its checks past the first page, so that
/// what failed is named in full and nothing still running is missed. Only
/// when some failed: for any other commit GitHub's verdict says enough.
fn read_all_checks(
    repo: &Path,
    gh: Option<&Path>,
    (owner, name): (&str, &str),
    node: &mut Value,
    until: Until<'_>,
) -> Result<()> {
    let failed = node
        .pointer(&format!("{ROLLUP}/state"))
        .and_then(Value::as_str)
        .is_some_and(|state| matches!(state, "FAILURE" | "ERROR"));
    let Some(number) = node.get("number").and_then(Value::as_u64) else {
        return Ok(());
    };
    if !failed {
        return Ok(());
    }
    let number = number.to_string();
    let mut after = next_checks(node);
    for _ in 0..MAX_CHECK_PAGES {
        let Some(cursor) = after else {
            break;
        };
        let mut data = graphql(
            repo,
            gh,
            CHECKS_QUERY,
            owner,
            name,
            &[("number", number.as_str()), ("after", cursor.as_str())],
            until,
        )?;
        let Some(page) = data.pointer_mut("/data/repository/pullRequest") else {
            break;
        };
        let further = if page.get("headRefOid") == node.get("headRefOid") {
            after = next_checks(page);
            page.pointer_mut(&format!("{ROLLUP}/contexts/nodes"))
                .and_then(Value::as_array_mut)
                .map(std::mem::take)
                .unwrap_or_default()
        } else {
            // Pushed to meanwhile: these are another commit's checks, and the
            // rest of this one's stay unknown, which is not finished.
            after = None;
            vec![serde_json::json!({
                "__typename": "CheckRun", "name": "further checks", "status": "QUEUED"
            })]
        };
        if let Some(checks) = node
            .pointer_mut(&format!("{ROLLUP}/contexts/nodes"))
            .and_then(Value::as_array_mut)
        {
            checks.extend(further);
        }
    }
    Ok(())
}

/// Where the next page of a pull request's checks starts.
fn next_checks(node: &Value) -> Option<String> {
    let page = node.pointer(&format!("{ROLLUP}/contexts/pageInfo"))?;
    (page.get("hasNextPage")?.as_bool()?)
        .then(|| page.get("endCursor")?.as_str().map(str::to_owned))
        .flatten()
}

fn check_failed(pr: &PullRequest) -> bool {
    // Past the checks the query lists, only GitHub's verdict tells.
    let unlisted = pr.cancelled_checks.is_empty()
        && matches!(pr.ci_state.as_deref(), Some("FAILURE" | "ERROR"));
    !pr.failed_checks.is_empty() || unlisted
}

/// Reads one pull request afresh; `None` once it is closed or merged.
pub fn fetch_pr(
    repo: &Path,
    gh: Option<&Path>,
    number: u64,
    until: Until<'_>,
) -> Result<Option<PullRequest>> {
    let (owner, name) = repo_slug(repo)?;
    let number = number.to_string();
    let data = graphql(
        repo,
        gh,
        PR_QUERY,
        &owner,
        &name,
        &[("number", number.as_str())],
        until,
    )?;
    let mut data = data;
    let Some(node) = data.pointer_mut("/data/repository/pullRequest") else {
        return Ok(None);
    };
    if node.get("state").and_then(Value::as_str) != Some("OPEN") {
        return Ok(None);
    }
    read_all_checks(repo, gh, (&owner, &name), node, until)?;
    Ok(parse_pr_node(node))
}

/// Where a pull request stands on what `pr_check` requires.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PrGate {
    Passed(String),
    Failed(String),
    /// GitHub has not decided yet: checks running, mergeability being
    /// computed, or no Greptile review of this commit yet.
    Pending(String),
}

/// What `requires` says of `pr`, with a line for the step's log.
pub fn gate(pr: &PullRequest, requires: PrCheck) -> PrGate {
    match requires {
        PrCheck::NoConflicts => match pr.merge_state.as_deref() {
            Some("CONFLICTING" | "DIRTY") => PrGate::Failed("conflicts with its base".to_owned()),
            Some("UNKNOWN") | None => {
                PrGate::Pending("GitHub is still computing mergeability".to_owned())
            }
            Some(_) => PrGate::Passed("no conflicts".to_owned()),
        },
        PrCheck::CiPassed => ci_gate(pr),
        PrCheck::Greptile5 if pr.greptile_pending => {
            PrGate::Pending("Greptile is reviewing".to_owned())
        }
        PrCheck::Greptile5 => match &pr.greptile {
            // A score of an earlier commit says nothing of this one.
            Some(review) if review.commit.as_deref() != Some(pr.head_sha.as_str()) => {
                PrGate::Pending(format!(
                    "Greptile has not reviewed {} yet",
                    short(&pr.head_sha)
                ))
            }
            Some(review) if review.score >= 5 => PrGate::Passed("Greptile 5/5".to_owned()),
            Some(review) => PrGate::Failed(format!("Greptile {}/5", review.score)),
            None => PrGate::Pending("no Greptile review yet".to_owned()),
        },
        PrCheck::Approved => match pr.review_decision.as_deref() {
            Some("APPROVED") => PrGate::Passed("approved".to_owned()),
            Some("CHANGES_REQUESTED") => PrGate::Failed("changes requested".to_owned()),
            _ => PrGate::Pending("waiting for a review".to_owned()),
        },
    }
}

/// Whether every check of the head commit passed. The listed checks name
/// what failed or runs; GitHub's rollup state decides for the checks past
/// those the query lists, so a long list never reads as green by omission.
fn ci_gate(pr: &PullRequest) -> PrGate {
    if !pr.failed_checks.is_empty() {
        return PrGate::Failed(format!("failed: {}", pr.failed_checks.join(", ")));
    }
    if !pr.cancelled_checks.is_empty() {
        return PrGate::Failed(format!("cancelled: {}", pr.cancelled_checks.join(", ")));
    }
    if !pr.pending_checks.is_empty() {
        return PrGate::Pending(format!(
            "{} check(s) running: {}",
            pr.pending_checks.len(),
            pr.pending_checks.join(", ")
        ));
    }
    match pr.ci_state.as_deref() {
        Some("SUCCESS") => PrGate::Passed("every check passed".to_owned()),
        None => PrGate::Passed("the commit has no checks".to_owned()),
        Some("PENDING" | "EXPECTED") => PrGate::Pending("checks are still running".to_owned()),
        Some(state) => PrGate::Failed(format!("checks did not pass ({})", state.to_lowercase())),
    }
}

/// The commit Greptile's summary comment says it last reviewed, from its
/// `.../commit/SHA` link.
pub(super) fn reviewed_commit(body: &str) -> Option<String> {
    let (_, after) = body.rsplit_once("Last reviewed commit")?;
    let (_, link) = after.split_once("/commit/")?;
    let sha = link
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect::<String>();
    (sha.len() == 40).then_some(sha)
}

fn short(sha: &str) -> &str {
    sha.get(..9).unwrap_or(sha)
}

pub(crate) mod linked;
