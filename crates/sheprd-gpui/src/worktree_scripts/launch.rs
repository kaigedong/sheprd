//! How a trusted script reaches a visible pane.
//!
//! The endpoint API has no method that starts a command in a pane, so the
//! script runs in a new tab's shell: `tab.create` gives that shell the script
//! and its paths as environment variables, and one fixed line is typed to run
//! it. The typed line holds no repository content, so nothing from the file
//! is ever parsed by the user's interactive shell, whatever shell that is.

use super::{Error, ScriptKind};
use serde_json::{Value, json};

/// The variable the typed line runs. Internal plumbing, not a stable API.
pub(crate) const SCRIPT_ENV: &str = "HERDR_WORKTREE_SCRIPT";
/// The repository's main checkout, as Conductor's `CONDUCTOR_ROOT_PATH`.
pub(crate) const ROOT_ENV: &str = "HERDR_ROOT_PATH";
/// The checkout the script runs in, also its working directory.
pub(crate) const WORKTREE_ENV: &str = "HERDR_WORKTREE_PATH";

/// The line typed into the new tab's shell.
///
/// Single-quoted with no quote or backslash inside, so POSIX shells, fish,
/// and nushell all pass it to `sh` unchanged. `-e` stops at the first failing
/// command. An archive removes its checkout through the pane's own `herdr`
/// (Herdr sets `HERDR_BIN_PATH` and `HERDR_WORKSPACE_ID` in every pane) only
/// after the script succeeds; a failure leaves the tab open on its output and
/// the checkout in place.
pub(crate) fn command_line(kind: ScriptKind, force: bool) -> &'static str {
    match (kind, force) {
        (ScriptKind::Setup | ScriptKind::Run, _) => r#"sh -ec 'eval "$HERDR_WORKTREE_SCRIPT"'"#,
        (ScriptKind::Archive, false) => {
            r#"sh -ec 'eval "$HERDR_WORKTREE_SCRIPT"; exec "${HERDR_BIN_PATH:-herdr}" worktree remove --workspace "$HERDR_WORKSPACE_ID"'"# // i18n: data
        }
        (ScriptKind::Archive, true) => {
            r#"sh -ec 'eval "$HERDR_WORKTREE_SCRIPT"; exec "${HERDR_BIN_PATH:-herdr}" worktree remove --workspace "$HERDR_WORKSPACE_ID" --force'"# // i18n: data
        }
    }
}

/// Where a script runs: the checkout, and the repository's main checkout
/// when the daemon named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Checkout {
    pub(crate) path: String,
    pub(crate) root: Option<String>,
}

/// The variables a script's shell is given: the script and its paths.
pub(crate) fn env(checkout: &Checkout, script: &str) -> Vec<(String, String)> {
    let mut env = vec![
        (SCRIPT_ENV.to_owned(), script.to_owned()),
        (WORKTREE_ENV.to_owned(), checkout.path.clone()),
    ];
    if let Some(root) = &checkout.root {
        env.push((ROOT_ENV.to_owned(), root.clone()));
    }
    env
}

/// The program a script's herdr-core tab runs, which has no shell to type
/// into first. Setup and run leave the user's shell open on the output,
/// as Herdr 1's tab does; an archive ends with its script, so the app sees
/// whether it succeeded before it removes the checkout itself.
pub(crate) fn core_argv(kind: ScriptKind) -> Vec<String> {
    if kind == ScriptKind::Archive {
        return script_argv();
    }
    let line = r#"sh -ec 'eval "$HERDR_WORKTREE_SCRIPT"'; exec "${SHELL:-/bin/sh}""#;
    ["/bin/sh", "-c", line].map(str::to_owned).to_vec()
}

/// A followed script exits with its own status instead of opening a shell.
pub(super) fn script_argv() -> Vec<String> {
    ["/bin/sh", "-ec", r#"eval "$HERDR_WORKTREE_SCRIPT""#]
        .map(str::to_owned)
        .to_vec()
}

/// The `tab.create` a script runs in, labelled after its kind, brought to
/// the front when `focus`.
pub(crate) fn tab_params(
    workspace: &str,
    checkout: &Checkout,
    kind: ScriptKind,
    script: &str,
    focus: bool,
) -> Value {
    let env: serde_json::Map<String, Value> = env(checkout, script)
        .into_iter()
        .map(|(key, value)| (key, value.into()))
        .collect();
    json!({
        "workspace_id": workspace,
        "cwd": checkout.path,
        "label": kind.name(),
        "focus": focus,
        "env": env,
    })
}

/// The checkout of `workspace`, and its repository's main checkout, from a
/// `worktree.list` response.
pub(crate) fn locate(response: &Value, workspace: &str) -> crate::Result<Checkout> {
    let result = response_result(response)?;
    let entries = (result["type"] == "worktree_list")
        .then(|| result["worktrees"].as_array())
        .flatten()
        .ok_or(Error::Checkout)?;
    let mut own = entries
        .iter()
        .filter(|entry| entry["open_workspace_id"] == workspace);
    let path = match (own.next(), own.next()) {
        (Some(entry), None) => entry["path"].as_str().filter(|path| !path.is_empty()),
        _ => None,
    }
    .ok_or(Error::Checkout)?;
    Ok(Checkout {
        path: path.to_owned(),
        root: main_checkout(result),
    })
}

/// The repository's main checkout in a `worktree.list` result: its one
/// entry that is neither linked nor bare.
pub(crate) fn main_checkout(result: &Value) -> Option<String> {
    let mut main = result["worktrees"]
        .as_array()?
        .iter()
        .filter(|entry| entry["is_linked_worktree"] == false && entry["is_bare"] == false);
    match (main.next(), main.next()) {
        (Some(entry), None) => entry["path"]
            .as_str()
            .filter(|path| !path.is_empty())
            .map(str::to_owned),
        _ => None,
    }
}

/// The tab and pane a `tab.create` response made.
pub(crate) fn created_tab(response: &Value) -> crate::Result<(String, String)> {
    let result = response_result(response)?;
    let id = |value: &Value| {
        value
            .as_str()
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    (result["type"] == "tab_created")
        .then(|| {
            Some((
                id(&result["tab"]["tab_id"])?,
                id(&result["root_pane"]["pane_id"])?,
            ))
        })
        .flatten()
        .ok_or(Error::Response.into())
}

/// The `terminal_id` of the root pane a `tab.create` response made, when the
/// daemon included it. Herdr allocates a fresh `terminal_id` after every
/// restart, so verifying it prevents delivering a line to a replacement daemon.
pub(crate) fn created_tab_terminal(response: &Value) -> Option<String> {
    let result = response_result(response).ok()?;
    (result["type"] == "tab_created")
        .then(|| {
            result["root_pane"]["terminal_id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .map(str::to_owned)
        })
        .flatten()
}

fn response_result(response: &Value) -> crate::Result<&Value> {
    match response.get("error").filter(|error| !error.is_null()) {
        Some(error) => Err(crate::daemon::Error::Response(error.clone()).into()),
        None => Ok(&response["result"]),
    }
}

#[cfg(test)]
mod tests;
