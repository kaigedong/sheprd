//! Checkpoint failures: refusals the checkpoint scripts report through their
//! exit status, and the worker that runs them.

use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("That checkpoint was taken on another branch. Check that branch out to restore it.")]
    Branch,
    #[error("A merge, rebase, cherry-pick, or revert is in progress. Finish or abort it first.")]
    Busy,
    #[error("No checkout of this branch was found on its host.")]
    Checkout,
    #[error("Another Git change is running in this checkout. Try again when it finishes.")]
    Claimed,
    #[error("That checkpoint no longer exists.")]
    Missing,
    #[error("Checkpoint output was not understood.")]
    Output,
    #[error("Checkpoint Git commands failed")]
    Script(#[source] sheprd_client::Error),
    #[error("Could not start the checkpoint worker")]
    Thread(#[source] io::Error),
    #[error("This checkout has no commit yet, so it has no checkpoints.")]
    Unborn,
    #[error(
        "This host has neither Perl nor flock, so a restore cannot keep other Git changes out."
    )]
    Unclaimable,
    #[error("The checkpoint worker stopped.")]
    Worker,
    // keep-sorted end
}
