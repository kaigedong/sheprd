//! GitHub's thread state can change without a new Greptile review or a push.
//! Read it alongside the hosted service, never during rendering.
use serde::Deserialize;
use serde_json::json;
use sheprd_github::{Server, Tokens};
use sheprd_review::{
    ChatInsights, Finding, FindingStatus, PullRequestTarget, model::title_from_body,
};
use std::time::{Duration, Instant};

// Match the automation reader's bound, with one deadline for the whole PR.
const MAX_THREAD_PAGES: usize = 20;

// i18n: data
const QUERY: &str = r#"query($owner:String!, $repo:String!, $number:Int!, $after:String) {
  repository(owner:$owner, name:$repo) {
    pullRequest(number:$number) {
      reviewThreads(first:100, after:$after) {
        pageInfo { hasNextPage endCursor }
        nodes {
          isResolved path line startLine originalLine originalStartLine
          comments(first:1) { nodes { author { __typename login } url body } }
        }
      }
    }
  }
}"#;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Threads {
    page_info: PageInfo,
    nodes: Vec<Thread>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    end_cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Thread {
    is_resolved: bool,
    path: String,
    line: Option<u32>,
    start_line: Option<u32>,
    original_line: Option<u32>,
    original_start_line: Option<u32>,
    comments: Comments,
}

#[derive(Deserialize)]
struct Comments {
    nodes: Vec<Comment>,
}

#[derive(Deserialize)]
struct Comment {
    author: Option<Author>,
    url: String,
    #[serde(rename = "body", deserialize_with = "comment_title")]
    title: String,
}

// Retain only the bounded title when collecting many pages.
fn comment_title<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    String::deserialize(deserializer).map(|body| title_from_body(&body))
}

#[derive(Deserialize)]
struct Author {
    #[serde(rename = "__typename")]
    kind: String,
    login: String,
}

impl Author {
    fn is_greptile(&self) -> bool {
        // Only GitHub App bots, with the same logins as sheprd-automate.
        self.kind == "Bot" // i18n: data
            && ["greptile", "greptile[bot]", "greptile-apps", "greptile-apps[bot]"]
                .iter().any(|login| self.login.eq_ignore_ascii_case(login))
    }
}

fn read(tokens: &Tokens, target: &PullRequestTarget) -> Option<Vec<Thread>> {
    let (owner, repo) = target.repository.split_once('/')?;
    let token = tokens.for_owner(&Server::GitHub, owner)?;
    let deadline = Instant::now() + Duration::from_secs(30);
    collect_threads(|after| {
        let timeout = deadline.checked_duration_since(Instant::now())?;
        let mut response = sheprd_github::graphql(
            "chat_reviews",
            token,
            QUERY,
            json!({"owner":owner, "repo":repo, "number":target.pr_number, "after":after}),
            timeout.min(Duration::from_secs(10)),
            || false,
            &mut None,
        )
        .inspect_err(|error| tracing::debug!(category="reviews", %error, "Thread lookup failed"))
        .ok()?;
        serde_json::from_value(
            response["data"]["repository"]["pullRequest"]["reviewThreads"].take(),
        )
        .ok()
    })
}

// A later page can disambiguate an ID or invalidate a seemingly unique
// range match. Never apply a partial set, even if a later request fails.
fn collect_threads(mut page: impl FnMut(Option<&str>) -> Option<Threads>) -> Option<Vec<Thread>> {
    let mut threads = Vec::new();
    let mut after = None;
    for _ in 0..MAX_THREAD_PAGES {
        let Threads { page_info, nodes } = page(after.as_deref())?;
        threads.extend(nodes.into_iter().filter(Thread::is_greptile));
        if !page_info.has_next_page {
            return Some(threads);
        }
        let cursor = page_info.end_cursor?;
        if cursor.is_empty() || after.as_ref() == Some(&cursor) {
            return None;
        }
        after = Some(cursor);
    }
    None
}

impl Thread {
    fn is_greptile(&self) -> bool {
        self.comments
            .nodes
            .first()
            .and_then(|comment| comment.author.as_ref())
            .is_some_and(Author::is_greptile)
    }

    fn matches_location(&self, finding: &Finding) -> bool {
        let Some(comment) = self.comments.nodes.first() else {
            return false;
        };
        if finding.file_path.as_ref() != Some(&self.path) {
            return false;
        }
        let matches_range = |start: Option<u32>, end: Option<u32>| {
            end.is_some()
                && finding.line_start == start.or(end)
                && finding.line_end.is_none_or(|line| Some(line) == end)
        };
        (matches_range(self.original_start_line, self.original_line)
            || matches_range(self.start_line, self.line))
            && finding.title == comment.title
    }
}

// Repeated reviews can share a title and range. Only consider those
// weaker matches when no discussion ID matched and no URL was supplied.
fn matching_thread<'a>(threads: &'a [Thread], finding: &Finding) -> Option<&'a Thread> {
    let discussion = finding
        .url
        .as_deref()
        .filter(|url| url.contains("#discussion_r"));
    let mut exact = threads.iter().filter(|thread| {
        let Some(comment) = thread.comments.nodes.first() else {
            return false;
        };
        if let Some(url) = discussion {
            return url == comment.url;
        }
        comment
            .url
            .split_once("#discussion_r")
            .is_some_and(|(_, id)| id == finding.id)
    });
    if let Some(thread) = exact.next() {
        return exact.next().is_none().then_some(thread);
    }
    if discussion.is_some() {
        return None;
    }
    let mut locations = threads
        .iter()
        .filter(|thread| thread.matches_location(finding));
    let thread = locations.next()?;
    locations.next().is_none().then_some(thread)
}

fn belongs(f: &Finding, target: &PullRequestTarget) -> bool {
    !f.is_security()
        && f.pr_number == Some(target.pr_number)
        && f.repository
            .as_ref()
            .is_some_and(|repo| repo.eq_ignore_ascii_case(&target.repository))
}

pub(super) fn reconcile(
    insights: &mut ChatInsights,
    targets: &[PullRequestTarget],
    tokens: Option<&Tokens>,
) {
    let mut rows = std::mem::take(&mut insights.review_findings);
    rows.append(&mut insights.resolved_findings);
    for target in targets {
        if !rows.iter().any(|f| belongs(f, target)) {
            continue;
        }
        let Some(threads) = tokens.and_then(|tokens| read(tokens, target)) else {
            insights.incomplete = true;
            continue;
        };
        apply(&mut rows, target, &threads);
    }
    rows.append(&mut insights.security_findings);
    insights.set_findings(rows);
}

fn apply(rows: &mut Vec<Finding>, target: &PullRequestTarget, threads: &[Thread]) {
    let mut seen = std::collections::HashSet::new();
    rows.retain_mut(|row| {
        if !belongs(row, target) {
            return true;
        }
        if let Some(thread) = matching_thread(threads, row) {
            row.status = if thread.is_resolved {
                FindingStatus::Addressed
            } else {
                FindingStatus::Open
            };
            if let Some(comment) = thread.comments.nodes.first() {
                row.url = Some(comment.url.clone());
                return seen.insert(&comment.url);
            }
        }
        true
    });
}

#[cfg(test)]
mod tests;
