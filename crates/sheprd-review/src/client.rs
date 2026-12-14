//! High-level blocking Greptile API client combining Streamable HTTP MCP tools
//! (account discovery, repositories, PR reviews, comments, and Greptile Security
//! analytics findings) with Greptile v2 REST endpoints (indexing, search, query).

use crate::{
    Error, Result, ServiceConfig,
    capabilities::Capabilities,
    mcp::{DEFAULT_TIMEOUT, McpTransport},
    model::{
        AccountInfo, AnalyticsFindings, ChatInsights, CodeReviewRun, Finding, FindingStatus,
        FindingsFilter, IndexStatus, PullRequestReview, QueryAnswer, Repository, SearchHit,
        TriggeredReview, parse_account_info, parse_analytics_findings, parse_code_review_run,
        parse_code_review_runs, parse_comments, parse_merge_request, parse_repositories,
        parse_triggered_review,
    },
    store::SavedCredential,
    v2::{RepoRef, V2Transport},
};
use chrono::Utc;
use secrecy::SecretString;
use serde_json::{Map, Value, json};
use std::time::Duration;

/// Pull request reference passed when fetching chat insights or triggering a review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequestTarget {
    pub repository: String,
    pub remote: String,
    pub default_branch: String,
    pub pr_number: u64,
    pub remote_url: Option<String>,
}

impl PullRequestTarget {
    /// Parses a GitHub pull request or GitLab merge request HTTPS URL into a
    /// [`PullRequestTarget`] (`default_branch` falls back to `"main"`).
    ///
    /// Supports:
    /// - `https://github.com/owner/repo/pull/42`
    /// - `https://ghe.corp.example/owner/repo/pull/42`
    /// - `https://gitlab.com/group/repo/-/merge_requests/42` (including nested subgroups)
    /// - `https://gitlab.corp.example/group/repo/-/merge_requests/42`
    pub fn from_url(raw: &str, default_branch: Option<&str>) -> Result<Self> {
        let parsed = url::Url::parse(raw.trim())
            .map_err(|_| Error::InvalidTarget("expected an https:// pull request URL".into()))?;
        if parsed.scheme() != "https" {
            return Err(Error::InvalidTarget(
                "pull request URL must use https://".into(),
            ));
        }
        let host = parsed
            .host_str()
            .filter(|h| !h.is_empty())
            .ok_or_else(|| Error::InvalidTarget("pull request URL is missing a host".into()))?;
        let segments: Vec<&str> = parsed
            .path_segments()
            .map(|iter| iter.filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();

        let branch = default_branch
            .map(str::trim)
            .filter(|b| !b.is_empty())
            .unwrap_or("main")
            .to_owned();

        // GitLab: /<group>[/<subgroup>...]/<repo>/-/merge_requests/<number>
        if let Some(dash_idx) = segments.iter().position(|&s| s == "-")
            && segments.get(dash_idx + 1) == Some(&"merge_requests")
            && let Some(pr_number) = segments
                .get(dash_idx + 2)
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|&n| n > 0)
            && dash_idx >= 2
        {
            let repository = segments[..dash_idx].join("/");
            let remote_url =
                (!host.eq_ignore_ascii_case("gitlab.com")).then(|| origin_string(&parsed, host));
            return Ok(Self {
                repository,
                remote: "gitlab".to_owned(),
                default_branch: branch,
                pr_number,
                remote_url,
            });
        }

        // GitHub / GitHub Enterprise: /<owner>/<repo>/pull/<number>
        if segments.len() >= 4
            && segments[2] == "pull"
            && let Ok(pr_number) = segments[3].parse::<u64>()
            && pr_number > 0
        {
            let repository = format!("{}/{}", segments[0], segments[1]);
            let remote_url =
                (!host.eq_ignore_ascii_case("github.com")).then(|| origin_string(&parsed, host));
            return Ok(Self {
                repository,
                remote: "github".to_owned(),
                default_branch: branch,
                pr_number,
                remote_url,
            });
        }

        Err(Error::InvalidTarget(
            "expected a GitHub pull request or GitLab merge request URL".into(),
        ))
    }

    fn validate(&self) -> Result<()> {
        if self.repository.trim().is_empty() {
            return Err(Error::InvalidTarget("repository name is required".into()));
        }
        if self.pr_number == 0 {
            return Err(Error::InvalidTarget(
                "pull request number must be greater than zero".into(),
            ));
        }
        if self.default_branch.trim().is_empty() {
            return Err(Error::InvalidTarget("default branch is required".into()));
        }
        let remote = self.remote.trim().to_ascii_lowercase();
        if remote != "github" && remote != "gitlab" {
            return Err(Error::InvalidTarget(format!(
                "unsupported remote '{remote}'; review services support github and gitlab"
            )));
        }
        Ok(())
    }
}

fn origin_string(parsed: &url::Url, host: &str) -> String {
    match parsed.port() {
        Some(port) => format!("{}://{host}:{port}", parsed.scheme()),
        None => format!("{}://{host}", parsed.scheme()),
    }
}

/// Blocking review service API client. Run all calls on a background worker thread.
pub struct Client {
    api_url: String,
    capabilities: Option<Capabilities>,
    custom_server: bool,
    token: SecretString,
    tenant: Option<String>,
    timeout: Duration,
    mcp: McpTransport,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("api_url", &self.api_url)
            .field("tenant", &self.tenant)
            .finish()
    }
}

impl Client {
    /// Creates a client from a [`ServiceConfig`] and a [`SavedCredential`].
    /// A credential bound to another API URL is refused, so a token is
    /// never sent to a server it was not issued for.
    pub fn from_credential(config: &ServiceConfig, credential: &SavedCredential) -> Result<Self> {
        let api_url = config.resolved_api_url()?;
        if credential.api_url().is_some_and(|bound| bound != api_url) {
            return Err(Error::CredentialForOtherServer);
        }
        let tenant = match credential {
            // API keys are bound to a single org; Greptile ignores tenant headers for them.
            SavedCredential::ApiKey { .. } => None,
            SavedCredential::OAuth { .. } => config
                .resolved_tenant()
                .map(str::to_owned)
                .or_else(|| credential.tenant().map(str::to_owned)),
        };
        Self::new(
            api_url,
            config.is_custom_server(),
            credential.bearer().clone(),
            tenant,
            DEFAULT_TIMEOUT,
        )
    }

    /// Creates a client directly against `api_url` with an explicit bearer token.
    pub fn new(
        api_url: String,
        custom_server: bool,
        token: SecretString,
        tenant: Option<String>,
        timeout: Duration,
    ) -> Result<Self> {
        let api_url = crate::config::validate_api_url(&api_url)?;
        let mcp = McpTransport::new(
            &api_url,
            custom_server,
            token.clone(),
            tenant.clone(),
            timeout,
        );
        Ok(Self {
            api_url,
            capabilities: None,
            custom_server,
            token,
            tenant,
            timeout,
            mcp,
        })
    }

    /// What the server offers, from `tools/list` (asked once per client).
    /// A server that does not answer it is assumed to offer everything, so
    /// each call reports its own error; a rejected credential is an error.
    pub fn capabilities(&mut self) -> Result<Capabilities> {
        if let Some(known) = &self.capabilities {
            return Ok(known.clone());
        }
        let found = match self.mcp.list_tools() {
            Ok(tools) => Capabilities::from_tools(&tools),
            Err(
                error @ (Error::Authentication
                | Error::Forbidden
                | Error::TenantRequired
                | Error::InsufficientScope),
            ) => {
                return Err(error);
            }
            Err(error) => {
                tracing::debug!(category = "reviews", %error, "tools/list failed; assuming every tool");
                Capabilities::assumed()
            }
        };
        self.capabilities = Some(found.clone());
        Ok(found)
    }

    /// The tool names the server lists (`tools/list`), unfiltered.
    pub fn list_tools(&mut self) -> Result<Vec<String>> {
        self.mcp.list_tools()
    }

    /// Validates credentials and returns user + accessible organizations (`get_me`).
    pub fn get_me(&mut self) -> Result<AccountInfo> {
        let value = self.mcp.call_tool("get_me", json!({}))?;
        Ok(parse_account_info(&value))
    }

    /// Lists repositories known to Greptile in the active organization.
    pub fn list_repositories(&mut self) -> Result<Vec<Repository>> {
        let value = self.mcp.call_tool("list_repositories", json!({}))?;
        Ok(parse_repositories(&value))
    }

    /// Fetches a pull/merge request's review analysis and Greptile comments.
    pub fn get_merge_request(
        &mut self,
        target: &PullRequestTarget,
        unaddressed_only: bool,
    ) -> Result<(PullRequestReview, Vec<Finding>)> {
        let mut args = Map::new();
        args.insert("name".into(), json!(target.repository));
        args.insert("remote".into(), json!(target.remote));
        args.insert("defaultBranch".into(), json!(target.default_branch));
        args.insert("prNumber".into(), json!(target.pr_number));
        args.insert("greptileGenerated".into(), json!(true));
        if unaddressed_only {
            args.insert("addressed".into(), json!(false));
        }
        if let Some(url) = &target.remote_url {
            args.insert("remoteUrl".into(), json!(url));
        }
        let value = self
            .mcp
            .call_tool("get_merge_request", Value::Object(args))?;
        Ok(parse_merge_request(
            &target.repository,
            target.pr_number,
            &value,
        ))
    }

    /// Triggers a new asynchronous Greptile code review on an existing GitHub
    /// pull request or GitLab merge request (`trigger_code_review`).
    ///
    /// A successful return confirms that Greptile accepted and queued the
    /// review; analysis runs asynchronously. Poll [`Self::list_code_reviews`]
    /// or [`Self::get_merge_request`] to observe completion and findings.
    pub fn trigger_code_review(&mut self, target: &PullRequestTarget) -> Result<TriggeredReview> {
        target.validate()?;
        if !self.capabilities()?.reviews {
            return Err(Error::Unsupported("code reviews"));
        }
        let remote = target.remote.trim().to_ascii_lowercase();
        let mut args = Map::new();
        args.insert("name".into(), json!(target.repository.trim()));
        args.insert("remote".into(), json!(remote));
        args.insert("defaultBranch".into(), json!(target.default_branch.trim()));
        args.insert("prNumber".into(), json!(target.pr_number));
        if let Some(url) = target
            .remote_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.insert("remoteUrl".into(), json!(url));
        }
        let value = self
            .mcp
            .call_tool("trigger_code_review", Value::Object(args))?;
        Ok(parse_triggered_review(
            target.repository.trim(),
            target.pr_number,
            &value,
        ))
    }

    /// Lists Greptile code review runs (`list_code_reviews`), optionally
    /// narrowed to a specific pull/merge request.
    pub fn list_code_reviews(
        &mut self,
        target: Option<&PullRequestTarget>,
        limit: u32,
    ) -> Result<Vec<CodeReviewRun>> {
        let mut args = Map::new();
        args.insert("limit".into(), json!(limit.clamp(1, 50)));
        if let Some(target) = target {
            target.validate()?;
            args.insert("name".into(), json!(target.repository.trim()));
            args.insert(
                "remote".into(),
                json!(target.remote.trim().to_ascii_lowercase()),
            );
            args.insert("defaultBranch".into(), json!(target.default_branch.trim()));
            args.insert("prNumber".into(), json!(target.pr_number));
            if let Some(url) = target
                .remote_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                args.insert("remoteUrl".into(), json!(url));
            }
        }
        let value = self
            .mcp
            .call_tool("list_code_reviews", Value::Object(args))?;
        Ok(parse_code_review_runs(&value))
    }

    /// Fetches status and metadata for one Greptile code review run (`get_code_review`).
    pub fn get_code_review(&mut self, review_id: &str) -> Result<CodeReviewRun> {
        let trimmed = review_id.trim();
        if trimmed.is_empty() {
            return Err(Error::InvalidTarget("review ID is required".into()));
        }
        let value = self
            .mcp
            .call_tool("get_code_review", json!({ "reviewId": trimmed }))?;
        parse_code_review_run(&value).ok_or_else(|| Error::Mcp {
            code: -32603,
            message: "the review service returned an unrecognized code review payload".to_owned(),
        })
    }

    /// Lists comments for a specific pull/merge request.
    pub fn list_merge_request_comments(
        &mut self,
        target: &PullRequestTarget,
        addressed: Option<bool>,
        limit: u32,
    ) -> Result<Vec<Finding>> {
        let mut args = Map::new();
        args.insert("name".into(), json!(target.repository));
        args.insert("remote".into(), json!(target.remote));
        args.insert("defaultBranch".into(), json!(target.default_branch));
        args.insert("prNumber".into(), json!(target.pr_number));
        args.insert("limit".into(), json!(limit.clamp(1, 50)));
        if let Some(addressed) = addressed {
            args.insert("addressed".into(), json!(addressed));
        }
        if let Some(url) = &target.remote_url {
            args.insert("remoteUrl".into(), json!(url));
        }
        let value = self
            .mcp
            .call_tool("list_merge_request_comments", Value::Object(args))?;
        Ok(parse_comments(
            &value,
            Some(&target.repository),
            Some(target.pr_number),
        ))
    }

    /// Searches Greptile review comments across repositories.
    pub fn search_comments(
        &mut self,
        query: &str,
        include_addressed: bool,
        limit: u32,
    ) -> Result<Vec<Finding>> {
        let args = json!({
            "query": query,
            "includeAddressed": include_addressed,
            "limit": limit.clamp(1, 50),
        });
        let tool = self
            .capabilities()?
            .search_comments
            .ok_or(Error::Unsupported("comment search"))?;
        let value = self.mcp.call_tool(tool, args)?;
        Ok(parse_comments(&value, None, None))
    }

    /// Lists Greptile analytics findings, including **Greptile Security**
    /// findings when `filter.security == Some(true)`.
    ///
    /// Enforces Greptile's API invariants: array parameters are omitted instead
    /// of sent empty, and `startTime`/`endTime` are sent only when both are set.
    pub fn list_analytics_findings(
        &mut self,
        filter: &FindingsFilter,
    ) -> Result<AnalyticsFindings> {
        let args = build_analytics_filter_args(filter);
        let value = self.mcp.call_tool("list_analytics_findings", args)?;
        Ok(parse_analytics_findings(
            &value,
            filter.security == Some(true),
        ))
    }

    /// Convenience helper for **Greptile Security** open findings on `repositories`.
    pub fn list_security_findings(&mut self, repositories: &[String]) -> Result<AnalyticsFindings> {
        let filter = FindingsFilter {
            security: Some(true),
            statuses: vec![FindingStatus::Open],
            repository_names: repositories.to_vec(),
            ..FindingsFilter::default()
        };
        self.list_analytics_findings(&filter)
    }

    /// Aggregates code review summaries, open PR findings, and Greptile Security
    /// findings for an ACP chat's active repository and pull requests.
    pub fn fetch_chat_insights(
        &mut self,
        repository: &str,
        pull_requests: &[PullRequestTarget],
        include_security: bool,
    ) -> Result<ChatInsights> {
        let mut reviews = Vec::new();
        let mut rows = Vec::new();
        let capabilities = self.capabilities()?;
        let mut incomplete = !capabilities.findings && !capabilities.security;
        // Analytics are filtered to this repository, even when the chat
        // mentions another repository's pull request with the same number.
        let on_targets = |mut finding: Finding| {
            let repo = finding
                .repository
                .get_or_insert_with(|| repository.to_owned());
            pull_requests
                .iter()
                .any(|pr| {
                    Some(pr.pr_number) == finding.pr_number
                        && repo.eq_ignore_ascii_case(&pr.repository)
                })
                .then_some(finding)
        };
        let pull_requests = if capabilities.findings {
            pull_requests
        } else {
            &[]
        };

        for pr in pull_requests {
            // Every comment, so resolved ones can show folded under the open.
            match self.get_merge_request(pr, false) {
                Ok((review, mut findings)) => {
                    // Fill missing lists independently. The filtered endpoint
                    // can supply resolution omitted by the embedded comments.
                    for (status, expected) in [
                        (FindingStatus::Open, review.unaddressed_count),
                        (FindingStatus::Addressed, review.addressed_count),
                    ] {
                        if expected == 0 || findings.iter().any(|f| f.status == status) {
                            continue;
                        }
                        let addressed = status == FindingStatus::Addressed;
                        match self.list_merge_request_comments(pr, Some(addressed), 50) {
                            Ok(comments) => {
                                incomplete |= comments.len() < expected;
                                crate::findings::combine(&mut findings, comments, Some(status));
                            }
                            Err(error) => {
                                incomplete = true;
                                tracing::debug!(
                                    category = "greptile",
                                    repo = %pr.repository,
                                    pr = pr.pr_number,
                                    %error,
                                    "Greptile comments lookup failed"
                                );
                            }
                        }
                    }
                    reviews.push(review);
                    findings.retain(|f| include_security || !f.is_security());
                    crate::findings::combine(&mut rows, findings, None);
                }
                Err(Error::Authentication | Error::Forbidden | Error::TenantRequired) => {
                    return Err(Error::Authentication);
                }
                Err(Error::InsufficientScope) => return Err(Error::InsufficientScope),
                Err(error) => {
                    // Open analytics cannot establish a missing PR's resolution state.
                    incomplete = true;
                    tracing::debug!(
                        category = "greptile",
                        repo = %pr.repository,
                        pr = pr.pr_number,
                        %error,
                        "Greptile PR lookup skipped"
                    );
                }
            }
        }

        // Also pull repo-wide open review findings via analytics when no PRs are attached
        // or to enrich with severity-ranked findings.
        let repo_list = vec![repository.to_owned()];
        let all_filter = FindingsFilter {
            security: None,
            statuses: vec![FindingStatus::Open],
            repository_names: repo_list.clone(),
            ..FindingsFilter::default()
        };
        let analytics = if capabilities.security {
            self.list_analytics_findings(&all_filter)
        } else {
            Ok(AnalyticsFindings::default())
        };
        match analytics {
            Ok(analytics) => {
                let findings = analytics
                    .findings
                    .into_iter()
                    .filter_map(on_targets)
                    .filter(|f| {
                        f.status == FindingStatus::Open && (include_security || !f.is_security())
                    })
                    .collect();
                crate::findings::combine(&mut rows, findings, None);
            }
            Err(Error::Authentication | Error::Forbidden | Error::TenantRequired) => {
                return Err(Error::Authentication);
            }
            Err(Error::InsufficientScope) => return Err(Error::InsufficientScope),
            Err(error) => {
                incomplete = true;
                tracing::debug!(
                    category = "greptile",
                    repo = %repository,
                    %error,
                    "Greptile analytics findings lookup failed"
                );
            }
        }

        // Dedicated Greptile Security pass (`security: true`) so security
        // vulnerabilities always surface even when general findings are crowded.
        if include_security && capabilities.security {
            match self.list_security_findings(&repo_list) {
                Ok(sec) => {
                    let security = sec
                        .findings
                        .into_iter()
                        .filter_map(on_targets)
                        .filter(|f| f.status == FindingStatus::Open)
                        .collect();
                    crate::findings::combine(&mut rows, security, None);
                }
                Err(Error::Authentication | Error::Forbidden | Error::TenantRequired) => {
                    return Err(Error::Authentication);
                }
                Err(Error::InsufficientScope) => return Err(Error::InsufficientScope),
                Err(error) => {
                    incomplete = true;
                    tracing::debug!(
                        category = "greptile",
                        repo = %repository,
                        %error,
                        "Greptile security findings lookup failed"
                    );
                }
            }
        }

        let mut insights = ChatInsights {
            repository: repository.to_owned(),
            reviews,
            fetched_at: Some(Utc::now()),
            incomplete,
            ..ChatInsights::default()
        };
        insights.set_findings(rows);
        Ok(insights)
    }

    /// Greptile v2 REST: check repository indexing status.
    pub fn repository_status(
        &self,
        repo: &RepoRef,
        git_token: Option<&SecretString>,
    ) -> Result<IndexStatus> {
        self.v2().repository_status(repo, git_token)
    }

    /// Greptile v2 REST: submit a repository for indexing.
    pub fn index_repository(
        &self,
        repo: &RepoRef,
        git_token: Option<&SecretString>,
    ) -> Result<IndexStatus> {
        self.v2().index_repository(repo, git_token)
    }

    /// Greptile v2 REST: semantic code search across indexed repositories.
    pub fn search(
        &self,
        query: &str,
        repositories: &[RepoRef],
        git_token: Option<&SecretString>,
    ) -> Result<Vec<SearchHit>> {
        self.v2().search(query, repositories, git_token)
    }

    /// Greptile v2 REST: natural-language query across indexed repositories.
    pub fn query(
        &self,
        question: &str,
        repositories: &[RepoRef],
        genius: bool,
        git_token: Option<&SecretString>,
    ) -> Result<QueryAnswer> {
        self.v2().query(question, repositories, genius, git_token)
    }

    fn v2(&self) -> V2Transport {
        V2Transport::new(
            &self.api_url,
            self.custom_server,
            self.token.clone(),
            self.timeout,
        )
    }
}

/// Builds JSON arguments for `list_analytics_findings` respecting Greptile's
/// non-empty array and paired-timestamp validation rules.
pub(crate) fn build_analytics_filter_args(filter: &FindingsFilter) -> Value {
    let mut args = Map::new();
    let severities: Vec<&str> = filter
        .severities
        .iter()
        .filter_map(|s| s.api_filter())
        .collect();
    if !severities.is_empty() {
        args.insert("severities".into(), json!(severities));
    }
    if let Some(security) = filter.security {
        args.insert("security".into(), json!(security));
    }
    let statuses: Vec<&str> = filter.statuses.iter().map(|s| s.api_filter()).collect();
    if !statuses.is_empty() {
        args.insert("statuses".into(), json!(statuses));
    }
    let repos: Vec<&str> = filter
        .repository_names
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if !repos.is_empty() {
        args.insert("repositoryNames".into(), json!(repos));
    }
    let authors: Vec<&str> = filter
        .author_logins
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if !authors.is_empty() {
        args.insert("authorLogins".into(), json!(authors));
    }
    if let Some(search) = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        args.insert("search".into(), json!(search));
    }
    if let (Some(start), Some(end)) = (filter.start_time, filter.end_time) {
        args.insert("startTime".into(), json!(start.to_rfc3339()));
        args.insert("endTime".into(), json!(end.to_rfc3339()));
    }
    Value::Object(args)
}
