//! Bounded presentation data from Sheprd's existing PR lookup cache.
use serde::{Deserialize, Serialize};
pub use sheprd_github::pull_request::{State, Tone};

/// The most characters of a pull request title kept.
pub const MAX_TITLE: usize = 512;

pub const MAX_PULL_REQUESTS: usize = 128;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PullRequests {
    pub boot_id: String,
    /// Desktop return already reviewed, in Unix seconds, for the phone's PR recap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recap_seen: Option<u64>,
    pub entries: Vec<WorkspacePullRequest>,
    /// Workspaces whose commits no pull request carries yet. An older app
    /// sends none.
    #[serde(default)]
    pub unopened: Vec<UnopenedBranch>,
    /// Workspaces whose checkout has uncommitted changes, untracked files
    /// included, as the desktop's pencil marks them. An older app sends none.
    #[serde(default)]
    pub uncommitted: Vec<UncommittedCheckout>,
    /// Workspaces whose finished lookup found no pull request, so a reader
    /// tells them from those not looked up yet, which `entries` also leaves
    /// out. An older app or daemon sends none.
    #[serde(default)]
    pub absent: Vec<AbsentPullRequest>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkspacePullRequest {
    pub workspace_id: String,
    pub cwd: String,
    pub branch: String,
    pub number: u64,
    pub url: String,
    pub tone: Tone,
    /// Its title. An older app or daemon sends none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Open, closed, or merged. An older app or daemon sends none, read
    /// as unknown, and its tone alone tells how it stands.
    #[serde(default, skip_serializing_if = "is_unknown")]
    pub state: State,
    /// Where it merges and how much it changes. An older app or daemon
    /// sends none, and readers then show neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Details>,
    /// The commit its head is at, lowercase hex, which merged-worktree
    /// cleanup checks the checkout against. An older app or daemon sends
    /// none, and its merged checkouts are then never cleaned up.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub head_oid: String,
}

/// A pull request's base branch and size.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Details {
    pub base: String,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
}

impl Details {
    /// `pr`'s, when it names its base.
    pub fn of(pr: &sheprd_github::pull_request::PullRequest) -> Option<Self> {
        let details = Self {
            base: pr.base_ref_name.clone(),
            additions: pr.additions,
            deletions: pr.deletions,
            changed_files: pr.changed_files,
        };
        details.valid().then_some(details)
    }

    pub fn valid(&self) -> bool {
        !self.base.is_empty() && self.base.len() <= 512 && !self.base.chars().any(char::is_control)
    }
}

/// `oid` when a report may carry it, else none.
pub fn reported_oid(oid: &str) -> String {
    if valid_oid(oid) {
        oid.to_owned()
    } else {
        String::new()
    }
}

/// Whether `oid` is empty or a full SHA-1 or SHA-256 commit name.
fn valid_oid(oid: &str) -> bool {
    oid.is_empty()
        || (matches!(oid.len(), 40 | 64)
            && oid
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
}

fn is_unknown(state: &State) -> bool {
    *state == State::Unknown
}

/// A workspace's branch with commits past its default branch and, by a
/// finished lookup, no pull request carrying them.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UnopenedBranch {
    pub workspace_id: String,
    pub cwd: String,
    pub branch: String,
    pub commits: u64,
}

/// A workspace's checkout whose finished lookup found no pull request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AbsentPullRequest {
    pub workspace_id: String,
    pub cwd: String,
    pub branch: String,
}

/// A workspace's checkout with uncommitted changes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UncommittedCheckout {
    pub workspace_id: String,
    pub cwd: String,
    pub branch: String,
}

impl PullRequests {
    pub fn valid(&self) -> bool {
        !self.boot_id.is_empty()
            && self.boot_id.len() <= 128
            && bounded(&self.entries, WorkspacePullRequest::valid, |entry| {
                &entry.workspace_id
            })
            && bounded(&self.unopened, UnopenedBranch::valid, |entry| {
                &entry.workspace_id
            })
            && bounded(&self.uncommitted, UncommittedCheckout::valid, |entry| {
                &entry.workspace_id
            })
            && bounded(&self.absent, AbsentPullRequest::valid, |entry| {
                &entry.workspace_id
            })
    }
}

/// Whether `items` are at most [`MAX_PULL_REQUESTS`], each `valid`, and name
/// each workspace once.
fn bounded<T>(items: &[T], valid: impl Fn(&T) -> bool, id: impl Fn(&T) -> &String) -> bool {
    items.len() <= MAX_PULL_REQUESTS
        && items.iter().all(valid)
        && items
            .iter()
            .map(id)
            .collect::<std::collections::HashSet<_>>()
            .len()
            == items.len()
}

/// The bounds every kind of entry puts on the workspace it names.
fn valid_place(workspace_id: &str, cwd: &str, branch: &str) -> bool {
    !workspace_id.is_empty()
        && workspace_id.len() <= 128
        && !cwd.is_empty()
        && cwd.len() <= 4096
        && !branch.is_empty()
        && branch.len() <= 512
}

impl UnopenedBranch {
    pub fn valid(&self) -> bool {
        self.commits > 0 && valid_place(&self.workspace_id, &self.cwd, &self.branch)
    }
}

impl AbsentPullRequest {
    pub fn valid(&self) -> bool {
        valid_place(&self.workspace_id, &self.cwd, &self.branch)
    }
}

impl UncommittedCheckout {
    pub fn valid(&self) -> bool {
        valid_place(&self.workspace_id, &self.cwd, &self.branch)
    }
}

impl WorkspacePullRequest {
    pub fn valid(&self) -> bool {
        self.number > 0
            && valid_place(&self.workspace_id, &self.cwd, &self.branch)
            && self.title.chars().count() <= MAX_TITLE
            && !self.title.chars().any(char::is_control)
            && self.details.as_ref().is_none_or(Details::valid)
            && valid_oid(&self.head_oid)
            && self.url.len() <= 2048
            && url::Url::parse(&self.url).is_ok_and(|url| {
                url.scheme() == "https"
                    && url.host_str().is_some()
                    && url.username().is_empty()
                    && url.password().is_none()
            })
    }
}
