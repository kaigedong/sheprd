//! Domain models for Greptile account info, repositories, pull request reviews,
//! code review findings, and Greptile Security findings.
//!
//! All text received from Greptile is treated as untrusted: strings are
//! stripped of control and bidirectional-override characters and length-capped.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Maximum length of a sanitized single-line title or summary.
const MAX_TITLE: usize = 240;
/// Maximum length of a sanitized body or suggested code snippet.
const MAX_BODY: usize = 2_048;
/// Maximum length of a sanitized file path or URL.
const MAX_PATH: usize = 512;

/// Severity of a Greptile finding, ordered most severe first.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "UPPERCASE")]
pub enum Severity {
    /// Critical / release-blocking bug or vulnerability.
    P0,
    /// High-impact bug or security issue.
    P1,
    /// Moderate issue or hardening recommendation.
    P2,
    /// Informational or unranked review note.
    #[default]
    Info,
}

impl Severity {
    /// Short badge label (`P0`, `P1`, `P2`, `Info`).
    pub const fn badge(self) -> &'static str {
        match self {
            Self::P0 => "P0",
            Self::P1 => "P1",
            Self::P2 => "P2",
            Self::Info => "Info",
        }
    }

    /// Lowercase token used by Greptile filters and mod state.
    pub const fn key(self) -> &'static str {
        match self {
            Self::P0 => "p0",
            Self::P1 => "p1",
            Self::P2 => "p2",
            Self::Info => "info",
        }
    }

    /// Greptile API filter string (`P0`, `P1`, `P2`), or `None` for `Info`.
    pub const fn api_filter(self) -> Option<&'static str> {
        match self {
            Self::P0 => Some("P0"),
            Self::P1 => Some("P1"),
            Self::P2 => Some("P2"),
            Self::Info => None,
        }
    }

    /// Parses a severity token from Greptile responses (`P0`, `critical`, `high`, etc.).
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "P0" | "CRITICAL" | "SEV0" | "0" => Self::P0,
            "P1" | "HIGH" | "SEV1" | "1" => Self::P1,
            "P2" | "MEDIUM" | "MODERATE" | "LOW" | "SEV2" | "2" => Self::P2,
            _ => Self::Info,
        }
    }
}

/// Resolution status of a Greptile finding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FindingStatus {
    #[default]
    Open,
    Addressed,
}

impl FindingStatus {
    pub const fn api_filter(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Addressed => "addressed",
        }
    }
}

/// Whether a finding comes from Greptile Security or general Code Review.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FindingKind {
    Security,
    #[default]
    Review,
}

/// One Greptile organization returned by `get_me`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organization {
    pub id: String,
    pub handle: String,
    pub name: String,
    pub role: Option<String>,
}

/// Account identity returned by `get_me`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountInfo {
    pub email: Option<String>,
    pub name: Option<String>,
    pub organizations: Vec<Organization>,
}

/// A repository recognized by Greptile (`list_repositories`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repository {
    pub name: String,
    pub remote: String,
    pub default_branch: String,
    pub remote_url: Option<String>,
}

/// A unified Greptile finding (either a PR review comment or a Greptile Security finding).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub title: String,
    pub body: String,
    pub severity: Severity,
    pub kind: FindingKind,
    pub status: FindingStatus,
    pub file_path: Option<String>,
    pub line_start: Option<u32>,
    pub line_end: Option<u32>,
    pub repository: Option<String>,
    pub pr_number: Option<u64>,
    pub url: Option<String>,
    pub suggested_code: Option<String>,
    pub rule: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
}

impl Finding {
    /// Short `file:line` location string for compact display.
    pub fn location(&self) -> Option<String> {
        let path = self.file_path.as_deref().filter(|s| !s.is_empty())?;
        match (self.line_start, self.line_end) {
            (Some(start), Some(end)) if end > start => Some(format!("{path}:{start}-{end}")),
            (Some(start), _) => Some(format!("{path}:{start}")),
            _ => Some(path.to_owned()),
        }
    }

    /// True if this finding is a Greptile Security finding.
    pub const fn is_security(&self) -> bool {
        matches!(self.kind, FindingKind::Security)
    }
}

/// Summary totals for Greptile findings (both review and security).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingsSummary {
    pub total: usize,
    pub open: usize,
    pub security_open: usize,
    pub p0: usize,
    pub p1: usize,
    pub p2: usize,
}

/// Pull request review metadata from `get_merge_request` / `list_code_reviews`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestReview {
    pub repository: String,
    pub pr_number: u64,
    pub title: Option<String>,
    pub status: Option<String>,
    /// Greptile 0–5 production-readiness confidence score, when present.
    pub confidence_score: Option<u8>,
    pub unaddressed_count: usize,
    pub addressed_count: usize,
    pub url: Option<String>,
}

/// Filter parameters for `list_analytics_findings`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindingsFilter {
    pub severities: Vec<Severity>,
    pub security: Option<bool>,
    pub statuses: Vec<FindingStatus>,
    pub repository_names: Vec<String>,
    pub author_logins: Vec<String>,
    pub search: Option<String>,
    pub start_time: Option<DateTime<Utc>>,
    pub end_time: Option<DateTime<Utc>>,
}

/// Result of `list_analytics_findings`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyticsFindings {
    pub findings: Vec<Finding>,
    pub summary: FindingsSummary,
}

/// Aggregated Greptile insights shown in an ACP chat's right pane.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatInsights {
    pub repository: String,
    pub reviews: Vec<PullRequestReview>,
    /// Open code review findings/issues (sorted by severity).
    pub review_findings: Vec<Finding>,
    /// Open Greptile Security findings (sorted by severity).
    pub security_findings: Vec<Finding>,
    /// Addressed findings of the chat's own pull requests (resolved
    /// conversations), shown folded under the open ones.
    #[serde(default)]
    pub resolved_findings: Vec<Finding>,
    pub fetched_at: Option<DateTime<Utc>>,
    /// Some finding reads failed, so the lists may be missing open findings
    /// and an empty list must not read as a clean review.
    #[serde(default)]
    pub incomplete: bool,
}

impl ChatInsights {
    /// Total number of open findings across review and security.
    pub fn total_open(&self) -> usize {
        self.review_findings.len() + self.security_findings.len()
    }

    /// True if there are any reviews, review findings, or security findings to show.
    pub fn has_content(&self) -> bool {
        !self.reviews.is_empty()
            || !self.review_findings.is_empty()
            || !self.security_findings.is_empty()
            || !self.resolved_findings.is_empty()
    }

    /// Highest confidence score among associated PR reviews, if any.
    pub fn best_confidence(&self) -> Option<u8> {
        self.reviews.iter().filter_map(|r| r.confidence_score).min()
    }
}

/// Greptile v2 REST repository indexing status (`GET /v2/repositories/{id}`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexStatus {
    pub repository: String,
    pub remote: String,
    pub branch: String,
    pub status: String,
    pub files_processed: Option<u64>,
    pub num_files: Option<u64>,
}

/// Greptile v2 REST search hit (`POST /v2/search`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    pub repository: String,
    pub filepath: String,
    pub linestart: Option<u32>,
    pub lineend: Option<u32>,
    pub summary: String,
}

/// Greptile v2 REST query response (`POST /v2/query`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryAnswer {
    pub message: String,
    pub sources: Vec<SearchHit>,
}

/// Confirmation returned when Greptile queues an asynchronous code review for
/// a GitHub pull request or GitLab merge request (`trigger_code_review`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriggeredReview {
    pub repository: String,
    pub pr_number: u64,
    /// Optional status token reported by Greptile (e.g. `"queued"`, `"accepted"`).
    pub status: Option<String>,
    /// Optional review run ID if the server included one.
    pub review_id: Option<String>,
    /// Sanitized confirmation message from Greptile.
    pub message: String,
}

/// Metadata and status of a Greptile code review run (`list_code_reviews` /
/// `get_code_review`), used to track a triggered review as it runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeReviewRun {
    pub id: String,
    pub repository: Option<String>,
    pub pr_number: Option<u64>,
    pub status: Option<String>,
    pub summary: Option<String>,
    pub confidence_score: Option<u8>,
    pub created_at: Option<DateTime<Utc>>,
}

/// Strips ASCII control characters (except spaces/tabs) and Unicode bidi
/// override characters, collapses runs of whitespace on single-line strings,
/// and caps output at `max_chars` characters.
pub fn clean_line(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars));
    let mut last_space = true;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !last_space && out.chars().count() < max_chars {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        if is_forbidden_char(ch) {
            continue;
        }
        if out.chars().count() >= max_chars {
            break;
        }
        out.push(ch);
        last_space = false;
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Preserves newlines for multi-line bodies/code while removing control & bidi chars.
pub fn clean_multiline(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars));
    for ch in raw.chars() {
        if ch != '\n' && ch != '\t' && is_forbidden_char(ch) {
            continue;
        }
        if out.chars().count() >= max_chars {
            break;
        }
        out.push(ch);
    }
    out.trim().to_owned()
}

/// Sanitizes an optional external URL, allowing only `https://` links.
pub fn clean_https_url(raw: Option<&str>) -> Option<String> {
    let raw = raw?.trim();
    if raw.is_empty() || raw.len() > MAX_PATH {
        return None;
    }
    let parsed = url::Url::parse(raw).ok()?;
    (parsed.scheme() == "https").then(|| parsed.into())
}

fn is_forbidden_char(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
        )
}

/// First non-empty line of a markdown comment body, cleaned for compact titles.
/// Greptile opens each comment with an HTML severity badge
/// (`<a href=""><img alt="P1" …></a> **Title**`): markup is dropped so the
/// title reads as text.
pub fn title_from_body(body: &str) -> String {
    for line in body.lines() {
        let title = plain_title(line);
        if !title.is_empty() {
            return title;
        }
    }
    plain_title(body)
}

/// HTML elements review services put in titles, stripped as markup. Other
/// angle brackets (`Vec<String>`, `a < b`) stay text.
const TITLE_TAGS: &[&str] = &[
    "a", "b", "br", "code", "del", "div", "em", "i", "img", "kbd", "p", "picture", "s", "small",
    "source", "span", "strong", "sub", "sup", "u",
];

/// A single-line title with HTML badges, bold markers, and leading markdown
/// list or heading marks removed. Code spans stay as written, so `__init__`
/// or `src/**/*.rs` keep their meaning.
fn plain_title(raw: &str) -> String {
    let mut tagless = String::with_capacity(raw.len());
    for (index, part) in raw.split('`').enumerate() {
        if index > 0 {
            tagless.push('`');
        }
        if index % 2 == 1 {
            tagless.push_str(part);
        } else {
            tagless.push_str(&strip_tags(part));
        }
    }
    let text = strip_bold(&tagless);
    let trimmed = text.trim().trim_start_matches('#').trim_start();
    let stripped = trimmed
        .strip_prefix("* ")
        .or_else(|| trimmed.strip_prefix("- "))
        .or_else(|| trimmed.strip_prefix("> "))
        .unwrap_or(trimmed);
    clean_line(stripped, MAX_TITLE)
}

/// `raw` without the [`TITLE_TAGS`] elements; other angle brackets stay.
fn strip_tags(raw: &str) -> String {
    let mut text = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        let tail = &rest[open..];
        match tail.find('>').filter(|_| is_title_tag(tail)) {
            Some(close) => {
                text.push(' ');
                rest = &tail[close + 1..];
            }
            None => {
                text.push('<');
                rest = &tail[1..];
            }
        }
    }
    text.push_str(rest);
    text
}

/// `raw` without the `**` that open or close bold text: one opening a word
/// after a space or the start, or closing one before a space, punctuation, or
/// the end. A glob's `/**/` is neither, and code spans stay as written.
fn strip_bold(raw: &str) -> String {
    let chars: Vec<char> = raw.chars().collect();
    let mut text = String::with_capacity(raw.len());
    let mut in_code = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '`' {
            in_code = !in_code;
        } else if !in_code && c == '*' && chars.get(i + 1) == Some(&'*') {
            let before = i.checked_sub(1).map(|b| chars[b]);
            let after = chars.get(i + 2).copied();
            let opens = before.is_none_or(|c| c.is_whitespace() || c == '(')
                && after.is_some_and(|c| !c.is_whitespace());
            let closes = before.is_some_and(|c| !c.is_whitespace())
                && after.is_none_or(|c| c.is_whitespace() || ".,:;!?)".contains(c));
            if opens || closes {
                i += 2;
                continue;
            }
        }
        text.push(c);
        i += 1;
    }
    text
}

/// Whether `tail`, starting at `<`, opens or closes one of [`TITLE_TAGS`].
fn is_title_tag(tail: &str) -> bool {
    let name = tail[1..].strip_prefix('/').unwrap_or(&tail[1..]);
    let end = name
        .find(|c: char| !c.is_ascii_alphanumeric())
        .unwrap_or(name.len());
    let (tag, after) = name.split_at(end);
    TITLE_TAGS.iter().any(|t| t.eq_ignore_ascii_case(tag))
        && after.starts_with([' ', '>', '/', '\t', '\n'])
}

/// Parses `get_me` JSON payload into [`AccountInfo`].
pub(crate) fn parse_account_info(value: &Value) -> AccountInfo {
    let user = value
        .get("user")
        .or_else(|| value.get("principal"))
        .unwrap_or(value);
    let email = str_field(user, &["email"]).map(|s| clean_line(s, MAX_TITLE));
    let name = str_field(user, &["name", "login", "username"]).map(|s| clean_line(s, MAX_TITLE));
    let organizations = value
        .get("organizations")
        .or_else(|| value.get("orgs"))
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|org| {
                    let id = str_field(org, &["id", "orgId"])
                        .map(|s| clean_line(s, 128))
                        .unwrap_or_default();
                    let handle = str_field(org, &["handle", "slug", "name"])
                        .map(|s| clean_line(s, 128))
                        .unwrap_or_else(|| id.clone());
                    let name = str_field(org, &["name", "displayName", "handle"])
                        .map(|s| clean_line(s, MAX_TITLE))
                        .unwrap_or_else(|| handle.clone());
                    if id.is_empty() && handle.is_empty() {
                        return None;
                    }
                    let role = str_field(org, &["role"]).map(|s| clean_line(s, 64));
                    Some(Organization {
                        id,
                        handle,
                        name,
                        role,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    AccountInfo {
        email,
        name,
        organizations,
    }
}

/// Parses `list_repositories` JSON payload into [`Vec<Repository>`].
pub(crate) fn parse_repositories(value: &Value) -> Vec<Repository> {
    let list = value
        .as_array()
        .or_else(|| value.get("repositories").and_then(Value::as_array))
        .or_else(|| value.get("items").and_then(Value::as_array));
    let Some(list) = list else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|item| {
            let name = str_field(item, &["name", "repository", "fullName"])?;
            let remote = str_field(item, &["remote", "provider"]).unwrap_or("github");
            let default_branch =
                str_field(item, &["defaultBranch", "default_branch", "branch"]).unwrap_or("main");
            let remote_url = clean_https_url(str_field(item, &["remoteUrl", "remote_url"]));
            Some(Repository {
                name: clean_line(name, MAX_PATH),
                remote: clean_line(remote, 64),
                default_branch: clean_line(default_branch, 128),
                remote_url,
            })
        })
        .collect()
}

/// Parses `get_merge_request` JSON payload into a review summary and findings.
pub(crate) fn parse_merge_request(
    repository: &str,
    pr_number: u64,
    value: &Value,
) -> (PullRequestReview, Vec<Finding>) {
    let mr = value
        .get("mergeRequest")
        .or_else(|| value.get("pullRequest"))
        .unwrap_or(value);
    let analysis = value
        .get("reviewAnalysis")
        .or_else(|| mr.get("reviewAnalysis"))
        .unwrap_or(mr);
    let confidence_score = analysis
        .get("confidenceScore")
        .or_else(|| analysis.get("confidence_score"))
        .or_else(|| analysis.get("score"))
        .and_then(Value::as_u64)
        .map(|s| s.min(5) as u8);
    let title = str_field(mr, &["title"]).map(|s| clean_line(s, MAX_TITLE));
    let status = str_field(analysis, &["status", "reviewStatus"])
        .or_else(|| str_field(mr, &["state", "status"]))
        .map(|s| clean_line(s, 64));
    let url = clean_https_url(str_field(mr, &["url", "htmlUrl", "webUrl"]));

    let comments_root = value.get("comments").or_else(|| mr.get("comments"));
    let mut findings = parse_comment_list(comments_root, Some(repository), Some(pr_number));
    if findings.is_empty()
        && let Some(unaddressed) = analysis.get("unaddressedComments")
    {
        findings = parse_comment_list(Some(unaddressed), Some(repository), Some(pr_number));
    }

    let unaddressed_count = analysis
        .get("unaddressedCount")
        .or_else(|| analysis.get("unaddressedCommentsCount"))
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or_else(|| {
            findings
                .iter()
                .filter(|f| f.status == FindingStatus::Open)
                .count()
        });
    let addressed_count = analysis
        .get("addressedCount")
        .or_else(|| analysis.get("addressedCommentsCount"))
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or_else(|| {
            findings
                .iter()
                .filter(|f| f.status == FindingStatus::Addressed)
                .count()
        });

    let review = PullRequestReview {
        repository: clean_line(repository, MAX_PATH),
        pr_number,
        title,
        status,
        confidence_score,
        unaddressed_count,
        addressed_count,
        url,
    };
    (review, findings)
}

/// Parses `list_merge_request_comments` or `search_greptile_comments` payloads.
pub(crate) fn parse_comments(
    value: &Value,
    default_repo: Option<&str>,
    default_pr: Option<u64>,
) -> Vec<Finding> {
    let root = value
        .get("comments")
        .or_else(|| value.get("items"))
        .or_else(|| value.get("results"))
        .unwrap_or(value);
    parse_comment_list(Some(root), default_repo, default_pr)
}

fn parse_comment_list(
    root: Option<&Value>,
    default_repo: Option<&str>,
    default_pr: Option<u64>,
) -> Vec<Finding> {
    let Some(root) = root else {
        return Vec::new();
    };
    let list = root
        .as_array()
        .or_else(|| root.get("greptile").and_then(Value::as_array))
        .or_else(|| root.get("items").and_then(Value::as_array));
    let Some(list) = list else {
        return Vec::new();
    };
    let mut findings: Vec<Finding> = list
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| parse_single_finding(item, idx, default_repo, default_pr, false))
        .collect();
    sort_findings(&mut findings);
    findings
}

/// Parses `list_analytics_findings` JSON payload into [`AnalyticsFindings`].
pub(crate) fn parse_analytics_findings(value: &Value, force_security: bool) -> AnalyticsFindings {
    let list = value
        .as_array()
        .or_else(|| value.get("findings").and_then(Value::as_array))
        .or_else(|| value.get("items").and_then(Value::as_array))
        .or_else(|| value.get("results").and_then(Value::as_array));
    let mut findings: Vec<Finding> = list
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(idx, item)| parse_single_finding(item, idx, None, None, force_security))
        .collect();
    sort_findings(&mut findings);

    let totals = value.get("summary").or_else(|| value.get("totals"));
    let summary = FindingsSummary {
        total: totals
            .and_then(|t| t.get("total").and_then(Value::as_u64))
            .map(|n| n as usize)
            .unwrap_or(findings.len()),
        open: totals
            .and_then(|t| t.get("open").and_then(Value::as_u64))
            .map(|n| n as usize)
            .unwrap_or_else(|| {
                findings
                    .iter()
                    .filter(|f| f.status == FindingStatus::Open)
                    .count()
            }),
        security_open: totals
            .and_then(|t| {
                t.get("securityOpen")
                    .or_else(|| t.get("security"))
                    .and_then(Value::as_u64)
            })
            .map(|n| n as usize)
            .unwrap_or_else(|| {
                findings
                    .iter()
                    .filter(|f| f.status == FindingStatus::Open && f.is_security())
                    .count()
            }),
        p0: findings
            .iter()
            .filter(|f| f.status == FindingStatus::Open && f.severity == Severity::P0)
            .count(),
        p1: findings
            .iter()
            .filter(|f| f.status == FindingStatus::Open && f.severity == Severity::P1)
            .count(),
        p2: findings
            .iter()
            .filter(|f| f.status == FindingStatus::Open && f.severity == Severity::P2)
            .count(),
    };
    AnalyticsFindings { findings, summary }
}

fn parse_single_finding(
    item: &Value,
    idx: usize,
    default_repo: Option<&str>,
    default_pr: Option<u64>,
    force_security: bool,
) -> Option<Finding> {
    if item.get("isGreptileComment").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let body_raw = str_field(
        item,
        &[
            "body",
            "content",
            "description",
            "comment",
            "message",
            "summary",
        ],
    )
    .unwrap_or("");
    let title_raw = str_field(item, &["title", "summary", "headline"]);
    let title = match title_raw {
        Some(t) if !plain_title(t).is_empty() => plain_title(t),
        _ if !body_raw.trim().is_empty() => title_from_body(body_raw),
        _ => return None,
    };
    let body = clean_multiline(body_raw, MAX_BODY);

    let id = ["id", "commentId", "findingId"]
        .iter()
        .find_map(|key| {
            let value = item.get(key)?;
            value
                .as_str()
                .map(|s| clean_line(s, 128))
                .filter(|s| !s.is_empty())
                .or_else(|| value.as_u64().map(|n| n.to_string()))
        })
        .unwrap_or_else(|| {
            // Each response starts at index zero. Never alias unrelated rows across feeds.
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut hash = DefaultHasher::new();
            (default_repo, default_pr, item).hash(&mut hash);
            format!("finding-{}-{idx}", hash.finish())
        });

    let is_security = force_security
        || item
            .get("isSecurity")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        || item
            .get("security")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        || str_field(item, &["category", "type", "kind"])
            .is_some_and(|c| c.to_ascii_lowercase().contains("security"));
    let kind = if is_security {
        FindingKind::Security
    } else {
        FindingKind::Review
    };

    let severity = str_field(item, &["severity", "priority", "level"])
        .map(Severity::parse)
        .unwrap_or(if is_security {
            Severity::P1
        } else {
            Severity::Info
        });

    let addressed = [
        "isResolved",
        "resolved",
        "is_resolved",
        "addressed",
        "isAddressed",
        "is_addressed",
    ]
    .iter()
    .find_map(|key| item.get(key).and_then(Value::as_bool))
    .unwrap_or_else(|| {
        str_field(item, &["status", "state"]).is_some_and(|s| {
            matches!(
                s.trim().to_ascii_lowercase().as_str(),
                "addressed" | "resolved" | "fixed"
            )
        })
    });
    let status = if addressed {
        FindingStatus::Addressed
    } else {
        FindingStatus::Open
    };

    let file_path = str_field(item, &["filePath", "file_path", "path", "file"])
        .map(|s| clean_line(s, MAX_PATH))
        .filter(|s| !s.is_empty());
    let line_start = num_u32(item, &["lineStart", "line_start", "line", "startLine"]);
    let line_end = num_u32(item, &["lineEnd", "line_end", "endLine"]);
    let repository = str_field(item, &["repository", "repositoryName", "repo"])
        .or(default_repo)
        .map(|s| clean_line(s, MAX_PATH));
    let pr_number = item
        .get("prNumber")
        .or_else(|| item.get("pr_number"))
        .or_else(|| item.get("mergeRequestNumber"))
        .or_else(|| item.get("number"))
        .and_then(Value::as_u64)
        .or(default_pr);
    let url = clean_https_url(str_field(item, &["url", "htmlUrl", "webUrl", "commentUrl"]));
    let suggested_code = str_field(item, &["suggestedCode", "suggested_code", "suggestion"])
        .map(|s| clean_multiline(s, MAX_BODY))
        .filter(|s| !s.is_empty());
    let rule = str_field(item, &["cwe", "ruleId", "rule", "ruleName"])
        .or_else(|| {
            item.get("linkedMemory")
                .and_then(|m| str_field(m, &["title", "name", "id"]))
        })
        .map(|s| clean_line(s, 128))
        .filter(|s| !s.is_empty());
    let created_at = str_field(item, &["createdAt", "created_at", "timestamp"])
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc));

    Some(Finding {
        id,
        title,
        body,
        severity,
        kind,
        status,
        file_path,
        line_start,
        line_end,
        repository,
        pr_number,
        url,
        suggested_code,
        rule,
        created_at,
    })
}

/// Sorts findings: open before addressed, security before review, highest severity first.
pub(crate) fn sort_findings(findings: &mut [Finding]) {
    findings.sort_by(|a, b| {
        let a_open = a.status == FindingStatus::Open;
        let b_open = b.status == FindingStatus::Open;
        b_open
            .cmp(&a_open)
            .then_with(|| b.is_security().cmp(&a.is_security()))
            .then_with(|| a.severity.cmp(&b.severity))
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Parses a `trigger_code_review` MCP tool result (either a structured JSON
/// object or a plain-text confirmation string).
pub(crate) fn parse_triggered_review(
    repository: &str,
    pr_number: u64,
    value: &Value,
) -> TriggeredReview {
    let default_message = format!("Queued review for {repository}#{pr_number}");
    if let Some(text) = value.as_str() {
        let cleaned = clean_line(text, MAX_TITLE);
        return TriggeredReview {
            repository: clean_line(repository, MAX_PATH),
            pr_number,
            status: Some("queued".to_owned()),
            review_id: None,
            message: if cleaned.is_empty() {
                default_message
            } else {
                cleaned
            },
        };
    }
    let root = value
        .get("review")
        .or_else(|| value.get("data"))
        .unwrap_or(value);
    let status = str_field(root, &["status", "state"])
        .or_else(|| str_field(value, &["status", "state"]))
        .map(|s| clean_line(s, 64))
        .filter(|s| !s.is_empty())
        .or_else(|| Some("queued".to_owned()));
    let review_id = str_field(root, &["reviewId", "review_id", "id"])
        .or_else(|| str_field(value, &["reviewId", "review_id", "id"]))
        .map(|s| clean_line(s, 128))
        .filter(|s| !s.is_empty());
    let message = str_field(value, &["message", "detail", "summary"])
        .or_else(|| str_field(root, &["message", "detail", "summary"]))
        .map(|s| clean_line(s, MAX_TITLE))
        .filter(|s| !s.is_empty())
        .unwrap_or(default_message);
    TriggeredReview {
        repository: clean_line(repository, MAX_PATH),
        pr_number,
        status,
        review_id,
        message,
    }
}

/// Parses a `list_code_reviews` MCP tool result into review run summaries.
pub(crate) fn parse_code_review_runs(value: &Value) -> Vec<CodeReviewRun> {
    let items = value
        .as_array()
        .or_else(|| value.get("reviews").and_then(Value::as_array))
        .or_else(|| value.get("codeReviews").and_then(Value::as_array))
        .or_else(|| value.get("data").and_then(Value::as_array));
    let Some(items) = items else {
        return Vec::new();
    };
    items.iter().filter_map(parse_code_review_run).collect()
}

/// Parses a single `get_code_review` MCP tool result.
pub(crate) fn parse_code_review_run(value: &Value) -> Option<CodeReviewRun> {
    let item = value
        .get("review")
        .or_else(|| value.get("codeReview"))
        .or_else(|| value.get("data"))
        .unwrap_or(value);
    let id = str_field(item, &["id", "reviewId", "review_id"])
        .map(|s| clean_line(s, 128))
        .filter(|s| !s.is_empty())?;
    let repository = str_field(item, &["repository", "repositoryName", "name", "repo"])
        .map(|s| clean_line(s, MAX_PATH))
        .filter(|s| !s.is_empty());
    let pr_number = item
        .get("prNumber")
        .or_else(|| item.get("pr_number"))
        .or_else(|| item.get("mergeRequestNumber"))
        .or_else(|| item.get("number"))
        .and_then(Value::as_u64);
    let status = str_field(item, &["status", "state"])
        .map(|s| clean_line(s, 64))
        .filter(|s| !s.is_empty());
    let summary = str_field(item, &["summary", "body", "message"])
        .map(|s| clean_line(s, MAX_TITLE))
        .filter(|s| !s.is_empty());
    let confidence_score = item
        .get("confidenceScore")
        .or_else(|| item.get("confidence_score"))
        .or_else(|| item.get("confidence"))
        .and_then(Value::as_u64)
        .and_then(|v| u8::try_from(v).ok())
        .filter(|v| *v <= 5);
    let created_at = str_field(item, &["createdAt", "created_at", "timestamp"])
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&Utc));
    Some(CodeReviewRun {
        id,
        repository,
        pr_number,
        status,
        summary,
        confidence_score,
        created_at,
    })
}

fn str_field<'a>(value: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
}

fn num_u32(value: &Value, keys: &[&str]) -> Option<u32> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_u64))
        .and_then(|n| u32::try_from(n).ok())
}
