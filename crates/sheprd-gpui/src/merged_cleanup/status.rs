//! Read the checked-out branch, its commit and any changes in one final
//! Git query. Separate reads can miss a commit made between HEAD and status.

pub(super) const ARGS: &[&str] = &[
    "-c",
    "core.fsmonitor=false",
    "--no-optional-locks",
    "status",
    "--porcelain=v2",
    "--branch",
    "--no-ahead-behind",
    "--untracked-files=normal",
    "--ignore-submodules=none",
];

/// Only headers are present on a clean checkout. A missing or changed
/// branch (including detached HEAD) invalidates the earlier identity check.
pub(super) fn read<'a>(output: &'a str, branch: &str) -> Option<(&'a str, bool)> {
    let mut head = None;
    let mut current = None;
    let mut dirty = false;
    for line in output.lines() {
        if let Some(oid) = line.strip_prefix("# branch.oid ") {
            head = Some(oid);
        } else if let Some(name) = line.strip_prefix("# branch.head ") {
            current = Some(name);
        } else if !line.starts_with("# ") {
            dirty = true;
        }
    }
    let head = head?;
    (current == Some(branch) && branch != "(detached)" && !head.is_empty() && head != "(initial)")
        .then_some((head, dirty))
}

#[cfg(test)]
mod tests;
