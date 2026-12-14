//! Native review service client (HTTPS only, no CLI subprocesses). Speaks
//! the review protocol Greptile's API defined, so Greptile, Sheprd's own
//! self-hosted reviewer, and any server built with the review service skill
//! work alike:
//! - Credential storage via `sheprd-credentials` (API keys, OAuth 2.0 PKCE, and
//!   `GREPTILE_API_KEY` env precedence)
//! - Streamable HTTP MCP client (`POST /mcp`) for account discovery, repository
//!   listings, pull request review analysis, inline review comments, and
//!   **Greptile Security** analytics findings
//! - Capability discovery from `tools/list` and a conformance checker for
//!   servers built against the protocol
//! - Greptile v2 REST client (`/v2/repositories`, `/v2/search`, `/v2/query`)
//!
//! Every network and keyring call blocks; callers must run them off the UI thread.

pub mod capabilities;
pub mod check;
pub mod client;
pub mod config;
pub mod error;
mod findings;
mod mcp;
pub mod model;
pub mod oauth;
pub mod store;
pub mod v2;

#[cfg(test)]
mod tests;

pub use capabilities::Capabilities;
pub use client::{Client, PullRequestTarget};
pub use config::{
    API_KEYS_URL, DEFAULT_API_URL, GREPTILE_ID, LegacyGreptileConfig, MAX_SERVICES, ReviewsConfig,
    ServiceConfig, ServiceKind, validate_api_url, validate_service_id,
};
pub use error::{Error, Result};
pub use model::{
    AccountInfo, AnalyticsFindings, ChatInsights, CodeReviewRun, Finding, FindingKind,
    FindingStatus, FindingsFilter, FindingsSummary, IndexStatus, Organization, PullRequestReview,
    QueryAnswer, Repository, SearchHit, Severity, TriggeredReview,
};
pub use store::{
    ENV_API_KEY, ResolvedCredential, SavedCredential, Source, read_saved, resolve, resolve_fresh,
    resolve_with_env, save, select_store, validate_token,
};
pub use v2::RepoRef;
