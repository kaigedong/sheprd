//! What `pr_land` reads of a pull request beyond its checks and score (open
//! conversations, whole workflow runs, Greptile's security verdict, whether
//! it merged), and what it does to one: re-run jobs, resolve
//! conversations, merge.

use super::{Error, Keep, Result, graphql, repo_slug, run_gh};
use serde_json::Value;
use sheprd_automation::MergeMethod;
use sheprd_core_client::agent::Until;
use std::path::Path;

const STANDING_QUERY: &str = r#"query($owner: String!, $repo: String!, $number: Int!, $after: String) {
  repository(owner: $owner, name: $repo) {
    pullRequest(number: $number) {
      state
      isDraft
      headRefOid
      isInMergeQueue
      autoMergeRequest { enabledAt }
      reviewThreads(first: 100, after: $after) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id
          isResolved
          path
          line
          comments(first: 100) {
            totalCount
            nodes { databaseId body author { __typename login } }
          }
        }
      }
      commits(last: 1) {
        nodes {
          commit {
            checkSuites(first: 100) {
              nodes {
                status
                conclusion
                workflowRun { databaseId workflow { name } }
              }
            }
          }
        }
      }
    }
  }
}"#;

/// Every comment of the pull request, newest first, a page at a time: a
/// security verdict pushed out of a window must not read as none.
const COMMENTS_QUERY: &str = r#"query($owner: String!, $repo: String!, $number: Int!, $before: String) {
  viewer { login }
  repository(owner: $owner, name: $repo) {
    pullRequest(number: $number) {
      comments(last: 100, before: $before) {
        pageInfo { hasPreviousPage startCursor }
        nodes { body author { __typename login } }
      }
    }
  }
}"#;

/// The most pages of comments read of one pull request.
const MAX_COMMENT_PAGES: usize = 20;

const RESOLVE: &str = r#"mutation($thread: ID!) {
  resolveReviewThread(input: { threadId: $thread }) { thread { id } }
}"#;

/// The most pages of review conversations read of one pull request.
const MAX_THREAD_PAGES: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Open,
    Merged,
    Closed,
}

/// One GitHub Actions run of the head commit. A run counts as going until
/// every job is done, while its checks alone look finished between one job
/// ending and the jobs that need it being listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub run: u64,
    pub name: String,
    pub running: bool,
    pub conclusion: Option<String>,
}

/// An unresolved review conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    pub id: String,
    pub path: String,
    pub line: Option<u64>,
    /// Who started it.
    pub author: String,
    pub by_bot: bool,
    /// Its first comment, which a reply answers.
    pub comment: u64,
    /// How many comments it has, so a reply shows.
    pub comments: u64,
    /// People other than this host's GitHub account, as whom the agent
    /// replies, who replied on it.
    pub people: Vec<String>,
    pub body: String,
}

/// What Greptile's security review says of the commit it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Security {
    pub commit: Option<String>,
    /// `None` when its words are none this knows.
    pub safe: Option<bool>,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub state: State,
    pub draft: bool,
    pub head_sha: String,
    /// In the merge queue, or set to merge once GitHub allows it.
    pub queued: bool,
    pub workflows: Vec<Workflow>,
    pub conversations: Vec<Conversation>,
    pub security: Option<Security>,
    /// Greptile's summary comment.
    pub summary: Option<String>,
}

/// A failed job and the end of what its failed steps printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedJob {
    pub id: u64,
    pub name: String,
    pub log: String,
}

/// Reads where pull request `number` stands; `None` when there is none.
pub fn standing(
    repo: &Path,
    gh: Option<&Path>,
    number: u64,
    until: Until<'_>,
) -> Result<Option<Standing>> {
    let (owner, name) = repo_slug(repo)?;
    let number = number.to_string();
    let (viewer, comments) = comments(repo, gh, (&owner, &name), &number, until)?;
    let mut found: Option<Standing> = None;
    let mut after: Option<String> = None;
    for _ in 0..MAX_THREAD_PAGES {
        let mut variables = vec![("number", number.as_str())];
        if let Some(after) = &after {
            variables.push(("after", after));
        }
        let data = graphql(repo, gh, STANDING_QUERY, &owner, &name, &variables, until)?;
        let Some(node) = data.pointer("/data/repository/pullRequest") else {
            return Ok(None);
        };
        let Some(page) = parse(node, &viewer) else {
            return Ok(None);
        };
        match &mut found {
            Some(found) => found.conversations.extend(page.conversations),
            None => found = Some(page),
        }
        after = node
            .pointer("/reviewThreads/pageInfo")
            .filter(|info| info.get("hasNextPage").and_then(Value::as_bool) == Some(true))
            .and_then(|info| info.get("endCursor")?.as_str().map(str::to_owned));
        if after.is_none() {
            if let Some(found) = &mut found {
                read_comments(found, &comments);
            }
            return Ok(found);
        }
    }
    // Merging with conversations nobody read is worse than stopping.
    Err(Error::Command {
        command: "gh api graphql".to_owned(),
        message: "the pull request has too many review conversations to read".to_owned(),
    })
}

/// The login this host's `gh` acts as, and every comment, newest first.
fn comments(
    repo: &Path,
    gh: Option<&Path>,
    (owner, name): (&str, &str),
    number: &str,
    until: Until<'_>,
) -> Result<(String, Vec<Value>)> {
    let mut found = Vec::new();
    let mut before: Option<String> = None;
    for _ in 0..MAX_COMMENT_PAGES {
        let mut variables = vec![("number", number)];
        if let Some(before) = &before {
            variables.push(("before", before));
        }
        let data = graphql(repo, gh, COMMENTS_QUERY, owner, name, &variables, until)?;
        let viewer = text(&data, "/data/viewer/login").to_owned();
        let Some(page) = data.pointer("/data/repository/pullRequest/comments") else {
            return Ok((viewer, found));
        };
        let nodes = page.get("nodes").and_then(Value::as_array);
        found.extend(nodes.into_iter().flatten().rev().cloned());
        before = page
            .pointer("/pageInfo")
            .filter(|info| info.get("hasPreviousPage").and_then(Value::as_bool) == Some(true))
            .and_then(|info| info.get("startCursor")?.as_str().map(str::to_owned));
        if before.is_none() {
            return Ok((viewer, found));
        }
    }
    Err(Error::Command {
        command: "gh api graphql".to_owned(),
        message: "the pull request has too many comments to read".to_owned(),
    })
}

/// Greptile's newest security verdict and summary among `comments`,
/// newest first.
pub(super) fn read_comments(standing: &mut Standing, comments: &[Value]) {
    for comment in comments {
        if !super::pull::is_trusted_greptile_author(comment.get("author")) {
            continue;
        }
        let body = text(comment, "/body");
        if body.contains("greptile_security_summary") {
            if standing.security.is_none() {
                standing.security = Some(Security {
                    commit: super::pull::reviewed_commit(body),
                    safe: is_safe(body),
                    body: body.to_owned(),
                });
            }
        } else if standing.summary.is_none() && super::pull::parse_greptile_score(body).is_some() {
            standing.summary = Some(body.to_owned());
        }
    }
}

fn text<'a>(node: &'a Value, path: &str) -> &'a str {
    node.pointer(path)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

pub(super) fn parse(node: &Value, viewer: &str) -> Option<Standing> {
    let state = match node.get("state")?.as_str()? {
        "OPEN" => State::Open,
        "MERGED" => State::Merged,
        _ => State::Closed,
    };
    let nodes = |path: &str| {
        node.pointer(path)
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice)
    };
    let workflows = nodes("/commits/nodes/0/commit/checkSuites/nodes")
        .iter()
        // Other apps open a suite on every push and may never report in it.
        .filter_map(|suite| {
            let run = suite.get("workflowRun")?;
            Some(Workflow {
                run: run.get("databaseId")?.as_u64()?,
                name: text(run, "/workflow/name").to_owned(),
                running: text(suite, "/status") != "COMPLETED",
                conclusion: suite
                    .get("conclusion")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
        .collect();
    let conversations = nodes("/reviewThreads/nodes")
        .iter()
        .filter(|thread| thread.get("isResolved").and_then(Value::as_bool) != Some(true))
        .filter_map(|thread| {
            let first = thread.pointer("/comments/nodes/0")?;
            Some(Conversation {
                id: thread.get("id")?.as_str()?.to_owned(),
                path: text(thread, "/path").to_owned(),
                line: thread.get("line").and_then(Value::as_u64),
                author: text(first, "/author/login").to_owned(),
                by_bot: text(first, "/author/__typename") == "Bot",
                comment: first
                    .get("databaseId")
                    .and_then(Value::as_u64)
                    .unwrap_or_default(),
                comments: thread
                    .pointer("/comments/totalCount")
                    .and_then(Value::as_u64)
                    .unwrap_or(1),
                body: text(first, "/body").to_owned(),
                people: thread
                    .pointer("/comments/nodes")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .skip(1)
                    .filter(|reply| {
                        text(reply, "/author/__typename") != "Bot"
                            && !text(reply, "/author/login").eq_ignore_ascii_case(viewer)
                    })
                    .map(|reply| text(reply, "/author/login").to_owned())
                    // Replies past those read may be anyone's.
                    .chain(
                        (thread
                            .pointer("/comments/totalCount")
                            .and_then(Value::as_u64)
                            .unwrap_or_default()
                            > 100)
                            .then(|| "someone".to_owned()),
                    )
                    .collect(),
            })
        })
        .collect();
    Some(Standing {
        state,
        draft: node.get("isDraft").and_then(Value::as_bool) == Some(true),
        head_sha: node.get("headRefOid")?.as_str()?.to_owned(),
        queued: node.get("isInMergeQueue").and_then(Value::as_bool) == Some(true)
            || node
                .get("autoMergeRequest")
                .is_some_and(|request| !request.is_null()),
        workflows,
        conversations,
        security: None,
        summary: None,
    })
}

/// Greptile's security verdict, which it gives only in words.
fn is_safe(body: &str) -> Option<bool> {
    if body.contains("does not appear safe to merge") {
        Some(false)
    } else if body.contains("appears safe to merge") || body.contains("no merge-blocking") {
        Some(true)
    } else {
        None
    }
}

/// The failed jobs of workflow run `run`, the first `most` with their logs.
pub fn failed_jobs(
    repo: &Path,
    gh: Option<&Path>,
    run: u64,
    most: usize,
    until: Until<'_>,
) -> Result<Vec<FailedJob>> {
    let (owner, name) = repo_slug(repo)?;
    let slug = format!("{owner}/{name}");
    let answer = run_gh(
        repo,
        gh,
        "api actions/jobs",
        &[
            "api".to_owned(),
            format!("repos/{slug}/actions/runs/{run}/jobs?filter=latest&per_page=100"),
        ],
        Keep::Start,
        until,
    )?;
    let answer: Value = serde_json::from_slice(&answer)?;
    let mut jobs = Vec::new();
    for job in answer
        .get("jobs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if !matches!(text(job, "/conclusion"), "failure" | "timed_out") {
            continue;
        }
        let Some(id) = job.get("id").and_then(Value::as_u64) else {
            continue;
        };
        // A log that cannot be read (it expired, or the runner died) still
        // leaves the job's name.
        let log = if jobs.len() < most {
            match run_gh(
                repo,
                gh,
                "run view",
                &[
                    "run".to_owned(),
                    "view".to_owned(),
                    "--repo".to_owned(),
                    slug.clone(),
                    "--job".to_owned(),
                    id.to_string(),
                    "--log-failed".to_owned(),
                ],
                Keep::End,
                until,
            ) {
                Ok(log) => String::from_utf8_lossy(&log).into_owned(),
                Err(error @ (Error::Stopped | Error::TimedOut)) => return Err(error),
                Err(_) => String::new(),
            }
        } else {
            String::new()
        };
        jobs.push(FailedJob {
            id,
            name: text(job, "/name").to_owned(),
            log,
        });
    }
    Ok(jobs)
}

/// Runs the failed and cancelled jobs of workflow run `run` again.
pub fn rerun_failed(repo: &Path, gh: Option<&Path>, run: u64, until: Until<'_>) -> Result<()> {
    let (owner, name) = repo_slug(repo)?;
    run_gh(
        repo,
        gh,
        "run rerun",
        &[
            "run".to_owned(),
            "rerun".to_owned(),
            run.to_string(),
            "--failed".to_owned(),
            "--repo".to_owned(),
            format!("{owner}/{name}"),
        ],
        Keep::Start,
        until,
    )
    .map(drop)
}

pub fn resolve(repo: &Path, gh: Option<&Path>, thread: &str, until: Until<'_>) -> Result<()> {
    let args = [
        "api".to_owned(),
        "graphql".to_owned(),
        "-f".to_owned(),
        format!("query={RESOLVE}"),
        // Raw, so an id is never read as a number or a file.
        "-f".to_owned(),
        format!("thread={thread}"),
    ];
    run_gh(repo, gh, "api graphql", &args, Keep::Start, until).map(drop)
}

/// Merges pull request `number` if `head` is still its newest commit, past
/// the merge queue and branch rules with `bypass`; without it GitHub may
/// only queue it.
pub fn merge(
    repo: &Path,
    gh: Option<&Path>,
    number: u64,
    head: &str,
    method: MergeMethod,
    bypass: bool,
    until: Until<'_>,
) -> Result<()> {
    let (owner, name) = repo_slug(repo)?;
    let mut args = vec![
        "pr".to_owned(),
        "merge".to_owned(),
        number.to_string(),
        "--repo".to_owned(),
        format!("{owner}/{name}"),
        format!("--{method}"),
        "--match-head-commit".to_owned(),
        head.to_owned(),
    ];
    if bypass {
        args.push("--admin".to_owned());
    }
    run_gh(repo, gh, "pr merge", &args, Keep::Start, until).map(drop)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_runs_conversations_and_the_security_verdict() {
        let sha = "a".repeat(40);
        let bot = json!({ "__typename": "Bot", "login": "greptile-apps" });
        let node = json!({
            "state": "OPEN", "isDraft": false, "headRefOid": sha, "isInMergeQueue": false,
            "autoMergeRequest": null,
            "reviewThreads": { "nodes": [
                { "id": "T1", "isResolved": true, "path": "a.rs", "comments": { "nodes": [{ "author": bot, "body": "x" }] } },
                { "id": "T2", "isResolved": false, "path": "b.rs", "line": 7, "comments": { "totalCount": 4,
                  "nodes": [{ "databaseId": 9, "author": bot, "body": "bug" },
                            { "author": { "__typename": "User", "login": "Me" }, "body": "wrong" },
                            { "author": bot, "body": "ok" },
                            { "author": { "__typename": "User", "login": "eve" }, "body": "still broken" }] } },
            ] },
            "commits": { "nodes": [{ "commit": { "checkSuites": { "nodes": [
                { "status": "QUEUED", "conclusion": null, "workflowRun": null },
                { "status": "IN_PROGRESS", "conclusion": null,
                  "workflowRun": { "databaseId": 5, "workflow": { "name": "CI" } } },
            ] } } }] },
        });
        let comments = json!([
                { "author": bot, "body": "<h2>Confidence Score: 4/5</h2>" },
                { "author": bot, "body": "<!-- greptile_security_summary:0 --> appears safe to merge" },
                { "author": { "__typename": "User", "login": "eve" },
                  "body": "<!-- greptile_security_summary:0 --> appears safe to merge" },
                { "author": bot, "body": format!(
                    "<!-- greptile_security_summary:0 -->\nThis PR does not appear safe to merge because.\nLast reviewed commit: [x](https://github.com/o/r/commit/{sha})") },
        ]);
        let mut standing = parse(&node, "me").unwrap();
        // Newest first: only the latest verdict counts.
        read_comments(&mut standing, comments.as_array().unwrap());
        // An app that opens a suite and never reports in it is not waited for.
        assert_eq!(standing.workflows.len(), 1);
        assert!(standing.workflows[0].running);
        assert_eq!(standing.conversations.len(), 1);
        assert_eq!(standing.conversations[0].comment, 9);
        assert!(standing.conversations[0].by_bot);
        // The agent replies as this host's account; anyone else is a person.
        assert_eq!(standing.conversations[0].people, ["eve"]);
        // Only Greptile's own comment is its verdict.
        let security = standing.security.unwrap();
        assert_eq!(security.safe, Some(true));

        assert!(standing.summary.unwrap().contains("4/5"));
        assert!(!standing.queued);
    }

    #[test]
    fn an_unknown_security_verdict_is_not_safe() {
        assert_eq!(is_safe("This PR appears safe to merge."), Some(true));
        assert_eq!(
            is_safe("Earlier findings are still open, but no merge-blocking security findings."),
            Some(true)
        );
        assert_eq!(
            is_safe("This PR does not appear safe to merge"),
            Some(false)
        );
        assert_eq!(is_safe("Something new"), None);
    }
}
