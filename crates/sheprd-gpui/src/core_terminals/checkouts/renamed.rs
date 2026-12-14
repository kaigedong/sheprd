//! A moved main checkout can leave both the daemon's key and a linked
//! checkout's absolute gitdir pointer behind. Only consider repositories
//! already open on this host. Never edit the user's Git metadata.

use super::{Answer, ClientShellSnapshot, DEADLINE, FolderCheckout, Lookup};
use sheprd_client::{ConnectTarget, ScriptLimits};
use sheprd_remote::teleport::Host;
use sheprd_session::Worktree;
use std::{collections::HashMap, sync::atomic::AtomicBool};

const BATCH_SIZE: usize = 64;
const MAX_PATH: usize = 4096;

struct Check<'a> {
    cwd: &'a str,
    previous: Option<&'a sheprd_client::protocol::ClientShellWorktree>,
    current: Option<&'a str>,
}

fn valid(path: &str) -> bool {
    path.starts_with('/') && path.len() <= MAX_PATH && !path.chars().any(char::is_control)
}

pub(super) fn resolve(
    target: &ConnectTarget,
    folders: &[Answer],
    snapshot: Option<&ClientShellSnapshot>,
) -> HashMap<String, FolderCheckout> {
    let Ok(host) = Host::new(target) else {
        return HashMap::new();
    };
    resolve_with(folders, snapshot, |input| {
        let mut output = Vec::new();
        let limits = ScriptLimits {
            idle: DEADLINE,
            output: (BATCH_SIZE * (MAX_PATH + 1)) as u64,
        };
        host.stream(VERIFY, input, &mut output, limits, &AtomicBool::new(false))
            .ok()?;
        String::from_utf8(output).ok()
    })
}

fn resolve_with(
    folders: &[Answer],
    snapshot: Option<&ClientShellSnapshot>,
    mut run: impl FnMut(&[u8]) -> Option<String>,
) -> HashMap<String, FolderCheckout> {
    let mut recovered = HashMap::new();
    let reported: HashMap<_, _> = snapshot
        .into_iter()
        .flat_map(|s| &s.workspaces)
        .filter_map(|w| Some((w.new_workspace_cwd.as_str(), w.worktree.as_ref()?)))
        .collect();
    let mut keys: Vec<_> = reported
        .values()
        .map(|tree| tree.key.as_str())
        .chain(folders.iter().filter_map(|answer| match &answer.identity {
            Lookup::Ready(Some(tree)) => Some(tree.key.as_str()),
            _ => None,
        }))
        .filter(|key| key.ends_with("/.git") && valid(key))
        .collect();
    keys.sort_unstable();
    keys.dedup();
    // Never accept a partial list: a second registration would be ambiguous.
    if keys.is_empty()
        || keys.len() > 256
        || keys.iter().map(|key| key.len()).sum::<usize>() > 65536
    {
        return recovered;
    }
    let checks: Vec<_> = folders
        .iter()
        .filter_map(|answer| {
            let cwd = answer.cwd.as_str();
            let previous = reported.get(cwd).copied();
            if !valid(cwd) || previous.is_some_and(|old| !valid(&old.key)) {
                return None;
            }
            let current = match (&answer.identity, previous) {
                (Lookup::Unavailable, old) if old.is_none_or(|tree| tree.is_linked_worktree) => {
                    None
                }
                (Lookup::Ready(Some(tree)), Some(old))
                    if old.is_linked_worktree == tree.linked
                        && tree.key != old.key
                        && old.key.ends_with("/.git")
                        && keys.contains(&tree.key.as_str()) =>
                {
                    Some(tree.key.as_str())
                }
                _ => return None,
            };
            Some(Check {
                cwd,
                previous,
                current,
            })
        })
        .collect();
    // Send paths as data on stdin, never as script text or a growing argv.
    // Each batch has its own idle timeout so slow SSH cannot starve the tail.
    for batch in checks.chunks(BATCH_SIZE) {
        let mut input = keys.join("\n");
        input.push_str("\n\n");
        for check in batch {
            for field in [
                check.cwd,
                check.previous.map_or("", |old| old.key.as_str()),
                check.current.unwrap_or_default(),
            ] {
                input.push_str(field);
                input.push('\n');
            }
        }
        let Some(output) = run(input.as_bytes()) else {
            continue;
        };
        // A blank line is a miss. Reject partial replies rather than applying
        // a later result to a different workspace.
        if !output.ends_with('\n') || output.lines().count() != batch.len() {
            continue;
        }
        for (check, key) in batch.iter().zip(output.lines()) {
            if !keys.contains(&key) || check.current.is_some_and(|expected| expected != key) {
                continue;
            }
            let Some(root) = key.strip_suffix("/.git") else {
                continue;
            };
            recovered.insert(
                check.cwd.to_owned(),
                FolderCheckout {
                    replaces: check.previous.map(|tree| tree.key.clone()),
                    tree: Worktree {
                        key: key.to_owned(),
                        label: root.rsplit('/').next().unwrap_or_default().to_owned(),
                        linked: check.previous.is_none_or(|tree| tree.is_linked_worktree),
                    },
                },
            );
        }
    }
    recovered
}

// A shell that simply changed directory must keep its daemon identity.
// For a broken pointer, require the same worktree id AND its exact reverse
// registration. Read only bounded, ordinary files, even in an untrusted repo.
const VERIFY: &str = r#"
missing() {
    dir=${1%/.git}
    [ -n "$dir" ] && [ -x "${dir%/*}" ] && [ ! -e "$dir" ] && [ ! -L "$dir" ]
}
small() {
    [ -f "$1" ] && [ ! -L "$1" ] || return 1
    [ "$(head -c 4097 "$1" | wc -c)" -le 4096 ] && head -c 4096 "$1"
}
verify() (
    if [ -n "$current" ]; then
        missing "$reported" && printf %s "$current"
        exit
    fi
    cd "$cwd" || exit 1
    root=$(pwd -P) || exit 1
    [ "$root" != / ] || exit 1
    while [ "$root" != / ]; do
        marker=$root/.git
        if [ -e "$marker" ] || [ -L "$marker" ]; then break; fi
        root=${root%/*}
        [ -n "$root" ] || exit 1
    done
    pointer=$(small "$marker") || exit 1
    case "$pointer" in "gitdir: "/*/.git/worktrees/*) ;; *) exit 1 ;; esac
    id=${pointer##*/}
    case "$id" in ''|.|..) exit 1 ;; esac
    old=${pointer#gitdir: }
    old=${old%/worktrees/*}
    [ "$pointer" = "gitdir: $old/worktrees/$id" ] && missing "$old" || exit 1
    [ -z "$reported" ] || [ "$reported" = "$old" ] || exit 1
    found=
    for key do
        admin=$key/worktrees/$id
        [ -f "$key/HEAD" ] && [ -f "$admin/HEAD" ] || continue
        [ "$(small "$admin/commondir")" = ../.. ] || continue
        [ "$(small "$admin/gitdir")" = "$marker" ] || continue
        [ -z "$found" ] || exit 1
        found=$key
    done
    printf %s "$found"
)
set --
while IFS= read -r key && [ -n "$key" ]; do
    set -- "$@" "$key"
done
while IFS= read -r cwd && IFS= read -r reported && IFS= read -r current; do
    verify "$@" || :
    printf '\n'
done
"#;

#[cfg(test)]
#[path = "tests/batches.rs"]
mod tests;
