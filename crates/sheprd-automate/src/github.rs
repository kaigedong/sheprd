//! GitHub pull request, Greptile review, CI check, and issue queries for
//! `pr_agents` and `issue_agents` steps. Uses paginated `gh api graphql`
//! queries with bounded output, deadlines, and cancellation so the daemon
//! stays lightweight and works on remote hosts too.

use serde_json::Value;
use sheprd_automation::IssueSort;
use sheprd_core_client::agent::Until;
use std::{
    collections::HashSet,
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    thread,
    time::Duration,
};

const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
const POLL: Duration = Duration::from_millis(100);
/// Bounded GraphQL pagination limits so large repositories still surface older
/// high-priority issues and open PRs without unbounded API calls.
const MAX_PR_PAGES: usize = 6;
const MAX_ISSUE_PAGES: usize = 10;

pub mod land;
mod pull;
pub(crate) use pull::linked;

#[cfg(test)]
pub(crate) use pull::GreptileReview;
pub use pull::{
    PrGate, PullRequest, fetch_pr, gate, happened, list_open_prs, list_pr_states,
    matches_pr_condition,
};
#[cfg(test)]
use pull::{parse_greptile_score, parse_open_prs_page};

const OPEN_PR_LINKS_QUERY: &str = r#"query($owner: String!, $repo: String!, $after: String) {
  repository(owner: $owner, name: $repo) {
    pullRequests(first: 50, after: $after, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number
        headRefName
        closingIssuesReferences(first: 10) { nodes { number } }
      }
    }
  }
}"#;

const OPEN_ISSUES_BY_UPDATED: &str = r#"query($owner: String!, $repo: String!, $after: String) {
  repository(owner: $owner, name: $repo) {
    issues(first: 100, after: $after, states: OPEN, orderBy: {field: UPDATED_AT, direction: DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number title body url createdAt updatedAt
        labels(first: 20) { nodes { name } }
        comments { totalCount }
        reactions { totalCount }
      }
    }
  }
}"#;

const OPEN_ISSUES_BY_CREATED_ASC: &str = r#"query($owner: String!, $repo: String!, $after: String) {
  repository(owner: $owner, name: $repo) {
    issues(first: 100, after: $after, states: OPEN, orderBy: {field: CREATED_AT, direction: ASC}) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number title body url createdAt updatedAt
        labels(first: 20) { nodes { name } }
        comments { totalCount }
        reactions { totalCount }
      }
    }
  }
}"#;

const OPEN_ISSUES_BY_CREATED_DESC: &str = r#"query($owner: String!, $repo: String!, $after: String) {
  repository(owner: $owner, name: $repo) {
    issues(first: 100, after: $after, states: OPEN, orderBy: {field: CREATED_AT, direction: DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number title body url createdAt updatedAt
        labels(first: 20) { nodes { name } }
        comments { totalCount }
        reactions { totalCount }
      }
    }
  }
}"#;

const OPEN_ISSUES_BY_COMMENTS_DESC: &str = r#"query($owner: String!, $repo: String!, $after: String) {
  repository(owner: $owner, name: $repo) {
    issues(first: 100, after: $after, states: OPEN, orderBy: {field: COMMENTS, direction: DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number title body url createdAt updatedAt
        labels(first: 20) { nodes { name } }
        comments { totalCount }
        reactions { totalCount }
      }
    }
  }
}"#;

const ISSUE_QUERY: &str = r#"query($owner: String!, $repo: String!, $number: Int!) {
  repository(owner: $owner, name: $repo) {
    issue(number: $number) {
      state
      number title body url createdAt updatedAt
      labels(first: 20) { nodes { name } }
      comments { totalCount }
      reactions { totalCount }
    }
  }
}"#;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{command} failed: {message}")]
    Command { command: String, message: String },
    #[error("could not run {program}: {source}", program = program.display())]
    Launch {
        program: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("repository origin remote is not a GitHub repository: {0}")]
    NotGitHub(String),
    #[error("gh answered unexpected JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("gh query was stopped on request")]
    Stopped,
    #[error("gh query ran past the step's timeout")]
    TimedOut,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub url: String,
    pub labels: Vec<String>,
    pub comments: u64,
    pub reactions: u64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpenIssues {
    pub issues: Vec<Issue>,
    /// Issue numbers already linked to an open PR (via closing references or branch name).
    pub linked_to_pr: HashSet<u64>,
}

/// Resolves `(owner, repo)` from `repo`'s `origin` remote URL.
pub fn repo_slug(repo: &Path) -> Result<(String, String)> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(repo)
        .args(["remote", "get-url", "origin"])
        .output()
        .map_err(|source| Error::Launch {
            program: PathBuf::from("git"),
            source,
        })?;
    if !output.status.success() {
        return Err(Error::Command {
            command: "git remote get-url origin".to_owned(),
            message: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    let url = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    parse_github_slug(&url).ok_or(Error::NotGitHub(url))
}

/// Parses `owner/repo` from HTTPS or SSH GitHub remote URLs.
pub fn parse_github_slug(remote: &str) -> Option<(String, String)> {
    let trimmed = remote.trim().trim_end_matches('/');
    let path = trimmed
        .strip_prefix("https://github.com/")
        .or_else(|| trimmed.strip_prefix("http://github.com/"))
        .or_else(|| trimmed.strip_prefix("git@github.com:"))
        .or_else(|| trimmed.strip_prefix("ssh://git@github.com/"))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    if owner.is_empty() || name.is_empty() || name.contains('/') {
        return None;
    }
    Some((owner.to_owned(), name.to_owned()))
}

/// Lists open issues (ordered in GraphQL according to `sort`) and linked open PRs
/// across bounded GraphQL pages.
pub fn list_open_issues(
    repo: &Path,
    gh: Option<&Path>,
    sort: IssueSort,
    until: Until<'_>,
) -> Result<OpenIssues> {
    let (owner, name) = repo_slug(repo)?;
    let query = match sort {
        IssueSort::Importance => OPEN_ISSUES_BY_UPDATED,
        IssueSort::Oldest => OPEN_ISSUES_BY_CREATED_ASC,
        IssueSort::Newest => OPEN_ISSUES_BY_CREATED_DESC,
        IssueSort::MostCommented => OPEN_ISSUES_BY_COMMENTS_DESC,
    };
    let mut issues = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_ISSUE_PAGES {
        let cursor = after.as_deref().map(|after| ("after", after));
        let data = graphql(repo, gh, query, &owner, &name, cursor.as_slice(), until)?;
        let (page_issues, next) = parse_open_issues_page(&data);
        issues.extend(page_issues);
        match next {
            Some(cursor) => after = Some(cursor),
            None => break,
        }
    }
    let mut linked_to_pr = HashSet::new();
    let mut pr_after: Option<String> = None;
    for _ in 0..MAX_PR_PAGES {
        let data = graphql(
            repo,
            gh,
            OPEN_PR_LINKS_QUERY,
            &owner,
            &name,
            pr_after.as_deref().map(|after| ("after", after)).as_slice(),
            until,
        )?;
        let (page_links, next) = parse_pr_links_page(&data);
        linked_to_pr.extend(page_links);
        match next {
            Some(cursor) => pr_after = Some(cursor),
            None => break,
        }
    }
    Ok(OpenIssues {
        issues,
        linked_to_pr,
    })
}

/// Fetches a single issue by number directly so older open issues beyond the
/// bounded open-issue listing are still resolved. Returns `Ok(None)` when the
/// issue does not exist or is not open.
pub fn fetch_issue(
    repo: &Path,
    gh: Option<&Path>,
    number: u64,
    until: Until<'_>,
) -> Result<Option<Issue>> {
    let (owner, name) = repo_slug(repo)?;
    let num_text = number.to_string();
    let data = graphql(
        repo,
        gh,
        ISSUE_QUERY,
        &owner,
        &name,
        &[("number", num_text.as_str())],
        until,
    )?;
    let Some(node) = data.pointer("/data/repository/issue") else {
        return Ok(None);
    };
    if node.is_null() {
        return Ok(None);
    }
    if node.get("state").and_then(Value::as_str) != Some("OPEN") {
        return Ok(None);
    }
    Ok(parse_issue_node(node))
}

fn find_gh(explicit: Option<&Path>) -> PathBuf {
    if let Some(path) = explicit {
        return path.to_path_buf();
    }
    if let Some(custom) = std::env::var_os("HERDR_AUTOMATE_GH").filter(|v| !v.is_empty()) {
        return PathBuf::from(custom);
    }
    let name = if cfg!(windows) { "gh.exe" } else { "gh" };
    let mut candidates = std::env::var_os("PATH")
        .map(|path| {
            std::env::split_paths(&path)
                .map(|dir| dir.join(name))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for dir in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/home/linuxbrew/.linuxbrew/bin",
    ] {
        candidates.push(Path::new(dir).join(name));
    }
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .unwrap_or_else(|| PathBuf::from(name))
}

/// Which end of an answer past [`MAX_OUTPUT`] to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    Start,
    End,
}

/// Runs `gh` in `repo` and returns what it printed. `command` names it in
/// an error.
fn run_gh(
    repo: &Path,
    gh: Option<&Path>,
    command: &str,
    args: &[String],
    keep: Keep,
    until: Until<'_>,
) -> Result<Vec<u8>> {
    run(
        &find_gh(gh),
        repo,
        &format!("gh {command}"),
        args,
        keep,
        until,
    )
}

/// Runs `program` in `cwd` as [`run_gh`] does `gh`.
pub fn run(
    program: &Path,
    cwd: &Path,
    command: &str,
    args: &[String],
    keep: Keep,
    until: Until<'_>,
) -> Result<Vec<u8>> {
    check_until(until)?;
    let mut child = sheprd_client::new_command(program)
        .current_dir(cwd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|source| Error::Launch {
            program: program.to_owned(),
            source,
        })?;
    let stdout = drain(child.stdout.take(), keep);
    let stderr = drain(child.stderr.take(), Keep::Start);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|source| Error::Launch {
            program: program.to_owned(),
            source,
        })? {
            break status;
        }
        if let Err(error) = check_until(until) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        thread::sleep(POLL);
    };
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    if !status.success() {
        let said = if stderr.trim_ascii().is_empty() {
            &stdout
        } else {
            &stderr
        };
        return Err(Error::Command {
            command: command.to_owned(),
            message: String::from_utf8_lossy(said).trim().to_owned(),
        });
    }
    Ok(stdout)
}

fn graphql(
    repo: &Path,
    gh: Option<&Path>,
    query: &str,
    owner: &str,
    name: &str,
    variables: &[(&str, &str)],
    until: Until<'_>,
) -> Result<Value> {
    let mut args = vec![
        "api".to_owned(),
        "graphql".to_owned(),
        "-f".to_owned(),
        format!("query={query}"),
        "-F".to_owned(),
        format!("owner={owner}"),
        "-F".to_owned(),
        format!("repo={name}"),
    ];
    for (key, value) in variables {
        args.push("-F".to_owned());
        args.push(format!("{key}={value}"));
    }
    let stdout = run_gh(repo, gh, "api graphql", &args, Keep::Start, until)?;
    let body: Value = serde_json::from_slice(&stdout)?;
    if let Some(errors) = body.get("errors").and_then(Value::as_array)
        && !errors.is_empty()
    {
        let message = errors
            .iter()
            .filter_map(|e| e.get("message").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(Error::Command {
            command: "gh api graphql".to_owned(),
            message,
        });
    }
    Ok(body)
}

fn check_until(until: Until<'_>) -> Result<()> {
    match until.check() {
        Ok(()) => Ok(()),
        Err(sheprd_core_client::Error::Stopped) => Err(Error::Stopped),
        Err(_) => Err(Error::TimedOut),
    }
}

fn drain(stream: Option<impl Read + Send + 'static>, keep: Keep) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let Some(mut stream) = stream else {
            return bytes;
        };
        match keep {
            Keep::Start => {
                let _ = stream.take(MAX_OUTPUT).read_to_end(&mut bytes);
            }
            Keep::End => {
                let most = usize::try_from(MAX_OUTPUT).unwrap_or(usize::MAX);
                let mut chunk = vec![0; 64 * 1024];
                while let Ok(read) = stream.read(&mut chunk) {
                    if read == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&chunk[..read]);
                    // Dropped in batches, so a long log is not shifted per read.
                    if bytes.len() > most.saturating_mul(2) {
                        bytes.drain(..bytes.len() - most);
                    }
                }
                bytes.drain(..bytes.len().saturating_sub(most));
            }
        }
        bytes
    })
}

fn next_cursor(body: &Value, connection: &str) -> Option<String> {
    let has_next = body
        .pointer(&format!(
            "/data/repository/{connection}/pageInfo/hasNextPage"
        ))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !has_next {
        return None;
    }
    body.pointer(&format!("/data/repository/{connection}/pageInfo/endCursor"))
        .and_then(Value::as_str)
        .filter(|cursor| !cursor.is_empty())
        .map(str::to_owned)
}

pub fn parse_open_issues_page(body: &Value) -> (Vec<Issue>, Option<String>) {
    let issues = body
        .pointer("/data/repository/issues/nodes")
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().filter_map(parse_issue_node).collect())
        .unwrap_or_default();
    (issues, next_cursor(body, "issues"))
}

pub fn parse_pr_links_page(body: &Value) -> (HashSet<u64>, Option<String>) {
    let mut linked = HashSet::new();
    if let Some(prs) = body
        .pointer("/data/repository/pullRequests/nodes")
        .and_then(Value::as_array)
    {
        for pr in prs {
            if let Some(refs) = pr
                .pointer("/closingIssuesReferences/nodes")
                .and_then(Value::as_array)
            {
                for item in refs {
                    if let Some(number) = item.get("number").and_then(Value::as_u64) {
                        linked.insert(number);
                    }
                }
            }
            if let Some(branch) = pr.get("headRefName").and_then(Value::as_str)
                && let Some(number) = issue_number_from_branch(branch)
            {
                linked.insert(number);
            }
        }
    }
    (linked, next_cursor(body, "pullRequests"))
}

fn parse_issue_node(node: &Value) -> Option<Issue> {
    let number = node.get("number")?.as_u64()?;
    let title = node.get("title")?.as_str()?.to_owned();
    let body = node
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let url = node.get("url")?.as_str()?.to_owned();
    let created_at = node
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let updated_at = node
        .get("updatedAt")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let labels = node
        .pointer("/labels/nodes")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|label| label.get("name").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let comments = node
        .pointer("/comments/totalCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let reactions = node
        .pointer("/reactions/totalCount")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    Some(Issue {
        number,
        title,
        body,
        url,
        labels,
        comments,
        reactions,
        created_at,
        updated_at,
    })
}

/// Deterministic importance score for ranking open issues.
pub fn importance_score(issue: &Issue) -> i64 {
    let mut score = 0i64;
    for label in &issue.labels {
        let lower = label.to_ascii_lowercase();
        if lower.contains("p0")
            || lower.contains("critical")
            || lower.contains("urgent")
            || lower.contains("blocker")
            || lower.contains("sev0")
            || lower.contains("sev-0")
        {
            score += 1_000;
        } else if lower.contains("security") || lower.contains("vulnerability") {
            score += 800;
        } else if lower.contains("p1")
            || lower.contains("high")
            || lower.contains("sev1")
            || lower.contains("sev-1")
            || lower.contains("crash")
        {
            score += 500;
        } else if lower == "bug" || lower.contains("regression") {
            score += 250;
        } else if lower.contains("p2") || lower.contains("medium") || lower.contains("sev2") {
            score += 150;
        } else if lower.contains("p3")
            || lower.contains("low")
            || lower.contains("minor")
            || lower.contains("nit")
        {
            score -= 200;
        } else if lower.contains("backlog") || lower.contains("icebox") {
            score -= 400;
        }
    }
    score += i64::try_from(issue.reactions.min(1_000)).unwrap_or(1_000) * 10;
    score += i64::try_from(issue.comments.min(1_000)).unwrap_or(1_000) * 3;
    score
}

/// Filters `issues` by required `labels` (any match) and `exclude_labels`, then sorts them.
pub fn filter_and_sort_issues(
    issues: &mut Vec<Issue>,
    labels: &[String],
    exclude_labels: &[String],
    sort: IssueSort,
) {
    issues.retain(|issue| {
        let has_required = labels.is_empty()
            || labels.iter().any(|wanted| {
                issue
                    .labels
                    .iter()
                    .any(|has| has.eq_ignore_ascii_case(wanted))
            });
        let has_excluded = exclude_labels.iter().any(|blocked| {
            issue
                .labels
                .iter()
                .any(|has| has.eq_ignore_ascii_case(blocked))
        });
        has_required && !has_excluded
    });
    match sort {
        IssueSort::Importance => issues.sort_by(|a, b| {
            importance_score(b)
                .cmp(&importance_score(a))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.number.cmp(&b.number))
        }),
        IssueSort::Newest => issues.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.number.cmp(&a.number))
        }),
        IssueSort::Oldest => issues.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.number.cmp(&b.number))
        }),
        IssueSort::MostCommented => issues.sort_by(|a, b| {
            b.comments
                .cmp(&a.comments)
                .then_with(|| b.reactions.cmp(&a.reactions))
                .then_with(|| a.number.cmp(&b.number))
        }),
    }
}

/// Deterministic git-safe branch name for an automated issue worktree.
pub fn issue_branch_name(issue: &Issue) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in issue.title.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 36 {
            break;
        }
    }
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        format!("agent/gh-{}", issue.number)
    } else {
        format!("agent/gh-{}-{slug}", issue.number)
    }
}

/// Recognizes an issue number in a branch name such as `agent/gh-42-fix-crash`.
pub fn issue_number_from_branch(branch: &str) -> Option<u64> {
    let tail = branch
        .strip_prefix("agent/gh-")
        .or_else(|| branch.strip_prefix("agent/issue-"))
        .or_else(|| branch.strip_prefix("issue-"))
        .or_else(|| branch.strip_prefix("fix/issue-"))?;
    let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
