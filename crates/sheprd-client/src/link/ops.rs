//! The operations hosts run, each defined once for this client and the
//! host's daemon. A host lists the names it knows with [`Capabilities`].

use super::{CallLimits, Operation};
use serde::{Deserialize, Serialize};
use std::time::Duration;

/// A quick answer of a few kilobytes.
const QUICK: CallLimits = CallLimits {
    output: 256 * 1024,
    idle: Duration::from_secs(30),
};

/// The operations this host knows.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Known {
    pub operations: Vec<String>,
}

impl Operation for Capabilities {
    const NAME: &'static str = "capabilities";
    const LIMITS: CallLimits = QUICK;
    type Answer = Known;
}

/// A checkout on the host, found by its repository's common Git folder and
/// its checked-out branch, as checkpoints name it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Checkout {
    pub repo_key: String,
    pub branch: String,
}

/// Snapshotting a large checkout hashes every changed file, which can be
/// quiet for a while, as `sheprd_vcs::checkpoint` allows.
const CHECKPOINT: CallLimits = CallLimits {
    output: 1024 * 1024,
    idle: Duration::from_secs(120),
};

/// One checkpoint, newest first in a listing.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: String,
    /// Unix seconds, on the host's clock.
    pub created: i64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    pub files: u64,
    pub additions: u64,
    pub deletions: u64,
}

/// A checkout's checkpoints, newest first.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CheckpointList {
    pub checkout: Checkout,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckpointListing {
    pub checkpoints: Vec<Checkpoint>,
}

impl Operation for CheckpointList {
    const NAME: &'static str = "checkpoint.list";
    const LIMITS: CallLimits = CHECKPOINT;
    type Answer = CheckpointListing;
}

/// Takes a checkpoint now.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CheckpointTake {
    pub checkout: Checkout,
    pub label: String,
}

/// The checkpoint taken: `None` when nothing changed since the last.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckpointTaken {
    pub id: Option<String>,
}

impl Operation for CheckpointTake {
    const NAME: &'static str = "checkpoint.take";
    const LIMITS: CallLimits = CHECKPOINT;
    type Answer = CheckpointTaken;
}

/// Puts the checkout back to checkpoint `id`, after checkpointing the
/// current state.
#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CheckpointRestore {
    pub checkout: Checkout,
    pub id: String,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CheckpointRestored {}

impl Operation for CheckpointRestore {
    const NAME: &'static str = "checkpoint.restore";
    const LIMITS: CallLimits = CHECKPOINT;
    type Answer = CheckpointRestored;
}
