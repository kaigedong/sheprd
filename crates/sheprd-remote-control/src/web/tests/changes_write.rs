//! Commit and Push from a phone: the host's own Git, in a workspace this
//! daemon lists, on a real repository.

#![allow(clippy::disallowed_methods)]

use super::*;
use crate::hub::Workspace;
use crate::native::changes::write::{Done, MAX_MESSAGE};
use std::{path::Path, process::Command};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A checkout on `topic` with one commit, whose `origin` is a bare
/// repository beside it.
fn repository(root: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let origin = root.join("origin.git");
    let checkout = root.join("app");
    std::fs::create_dir_all(&origin).unwrap();
    std::fs::create_dir_all(&checkout).unwrap();
    git(&origin, &["init", "-q", "--bare"]);
    git(&checkout, &["init", "-q", "-b", "topic"]);
    git(&checkout, &["config", "user.name", "Test"]);
    git(&checkout, &["config", "user.email", "test@example.invalid"]);
    git(&checkout, &["config", "commit.gpgsign", "false"]);
    git(
        &checkout,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    std::fs::write(checkout.join("a.txt"), "one\n").unwrap();
    git(&checkout, &["add", "-A"]);
    git(&checkout, &["commit", "-q", "-m", "first"]);
    (checkout, origin)
}

fn listing(dir: &Path, cwd: &Path, branch: Option<&str>) -> Shared {
    state_with(
        dir,
        Hub::offline(Layout {
            connected: true,
            boot: "b".into(),
            working: 0,
            workspaces: vec![Workspace {
                id: "w1".into(),
                label: "App".into(),
                cwd: cwd.to_str().unwrap().into(),
                branch: branch.map(Into::into),
                worktree: None,
                session: None,
                chats: Vec::new(),
                terminals: Vec::new(),
            }],
        }),
    )
}

fn write(token: Option<&str>, path: &str, body: serde_json::Value) -> HttpRequest<Body> {
    let mut request = HttpRequest::post(path)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, ORIGIN);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    request.body(Body::from(body.to_string())).unwrap()
}

const COMMIT: &str = "/api/v2/workspaces/w1/changes/commit";
const PUSH: &str = "/api/v2/workspaces/w1/changes/push";

#[tokio::test]
async fn writes_need_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    let state = listing(dir.path(), &checkout, Some("topic"));
    for (path, body) in [(COMMIT, json!({ "message": "x" })), (PUSH, json!({}))] {
        let (status, ..) = send(&state, write(None, path, body)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn a_phone_commits_everything_in_its_workspace_then_pushes_it() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, origin) = repository(dir.path());
    let state = listing(dir.path(), &checkout, Some("topic"));
    let (_, token) = signed_in(&state, 3);
    std::fs::write(checkout.join("a.txt"), "two\n").unwrap();
    std::fs::write(checkout.join("new.txt"), "new\n").unwrap();

    let (status, _, body) = send(
        &state,
        write(Some(&token), COMMIT, json!({ "message": "From the phone" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let done: Done = serde_json::from_str(&body).unwrap();
    assert!(done.message.contains("From the phone"), "{}", done.message);
    assert_eq!(
        git(&checkout, &["log", "-1", "--pretty=%s"]),
        "From the phone"
    );
    assert_eq!(git(&checkout, &["status", "--porcelain"]), "");

    let (status, _, body) = send(&state, write(Some(&token), PUSH, json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        git(&origin, &["log", "-1", "--pretty=%s", "topic"]),
        "From the phone"
    );
}

#[tokio::test]
async fn a_clean_checkout_has_nothing_to_commit() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    let state = listing(dir.path(), &checkout, Some("topic"));
    let (_, token) = signed_in(&state, 3);
    let (status, _, body) = send(
        &state,
        write(Some(&token), COMMIT, json!({ "message": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert!(body.contains("Nothing to commit"), "{body}");
}

#[tokio::test]
async fn a_commit_message_must_say_something_and_stay_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    let state = listing(dir.path(), &checkout, Some("topic"));
    let (_, token) = signed_in(&state, 3);
    std::fs::write(checkout.join("a.txt"), "two\n").unwrap();
    for message in ["   ".to_owned(), "x".repeat(MAX_MESSAGE + 1)] {
        let (status, ..) = send(
            &state,
            write(Some(&token), COMMIT, json!({ "message": message })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, ..) = send(
        &state,
        write(
            Some(&token),
            COMMIT,
            json!({ "message": "x", "amend": true }),
        ),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown fields are refused"
    );
    assert_eq!(git(&checkout, &["log", "-1", "--pretty=%s"]), "first");
}

#[tokio::test]
async fn only_a_listed_workspace_on_a_branch_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    let state = listing(dir.path(), &checkout, None);
    let (_, token) = signed_in(&state, 3);
    std::fs::write(checkout.join("a.txt"), "two\n").unwrap();
    let (status, ..) = send(
        &state,
        write(
            Some(&token),
            "/api/v2/workspaces/nope/changes/commit",
            json!({ "message": "x" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, body) = send(
        &state,
        write(Some(&token), COMMIT, json!({ "message": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body.contains("not on a branch"), "{body}");
    assert_eq!(git(&checkout, &["log", "-1", "--pretty=%s"]), "first");
}

#[tokio::test]
async fn a_folder_outside_git_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let state = listing(dir.path(), &plain, Some("topic"));
    let (_, token) = signed_in(&state, 3);
    let (status, ..) = send(
        &state,
        write(Some(&token), COMMIT, json!({ "message": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn the_demo_runs_no_git() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    let state = listing(dir.path(), &checkout, Some("topic"));
    let state = Arc::new(State {
        demo: true,
        ..Arc::try_unwrap(state).ok().unwrap()
    });
    let (_, token) = signed_in(&state, 3);
    std::fs::write(checkout.join("a.txt"), "two\n").unwrap();
    let (status, ..) = send(
        &state,
        write(Some(&token), COMMIT, json!({ "message": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(git(&checkout, &["log", "-1", "--pretty=%s"]), "first");
}

const CHECKPOINTS: &str = "/api/v2/workspaces/w1/checkpoints";

fn authed_get(token: &str, path: &str) -> HttpRequest<Body> {
    HttpRequest::get(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[tokio::test]
async fn checkpoints_report_when_local_scripts_are_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    let state = listing(dir.path(), &checkout, Some("topic"));
    let (_, token) = signed_in(&state, 3);
    let restore = format!("{CHECKPOINTS}/0000000000000001/restore");
    for request in [
        authed_get(&token, CHECKPOINTS),
        write(Some(&token), CHECKPOINTS, json!({})),
        write(Some(&token), &restore, json!({})),
    ] {
        let (status, _, body) = send(&state, request).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert!(body.contains("local checkpoints require"), "{body}");
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::test]
async fn a_phone_takes_lists_and_restores_checkpoints_as_the_desktop_does() {
    use sheprd_client::link::ops::{CheckpointListing as Listing, CheckpointTaken as Taken};
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    let state = listing(dir.path(), &checkout, Some("topic"));
    let (_, token) = signed_in(&state, 3);

    let (status, _, body) = send(&state, authed_get(&token, CHECKPOINTS)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let listing: Listing = serde_json::from_str(&body).unwrap();
    assert!(listing.checkpoints.is_empty());
    let missing = format!("{CHECKPOINTS}/0000000000000001/restore");
    let (status, ..) = send(&state, write(Some(&token), &missing, json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    std::fs::write(checkout.join("a.txt"), "saved version\n").unwrap();
    let (status, _, body) = send(
        &state,
        write(
            Some(&token),
            CHECKPOINTS,
            json!({ "label": "Before the trip" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let taken: Taken = serde_json::from_str(&body).unwrap();
    let id = taken.id.expect("something changed");

    std::fs::write(checkout.join("a.txt"), "lost on the way, longer\n").unwrap();
    let restore = format!("{CHECKPOINTS}/{id}/restore");
    let (status, _, body) = send(&state, write(Some(&token), &restore, json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        std::fs::read_to_string(checkout.join("a.txt")).unwrap(),
        "saved version\n"
    );

    let (_, _, body) = send(&state, authed_get(&token, CHECKPOINTS)).await;
    let listing: Listing = serde_json::from_str(&body).unwrap();
    let labels: Vec<_> = listing
        .checkpoints
        .iter()
        .map(|c| c.label.as_str())
        .collect();
    assert_eq!(labels, ["Before restoring a checkpoint", "Before the trip"]);
}

#[tokio::test]
async fn checkpoint_ids_and_labels_are_checked() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    let state = listing(dir.path(), &checkout, Some("topic"));
    let (_, token) = signed_in(&state, 3);
    let restore = format!("{CHECKPOINTS}/..%2Fheads%2Ftopic/restore");
    let (status, ..) = send(&state, write(Some(&token), &restore, json!({}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for label in ["two\nlines".to_owned(), "x".repeat(201)] {
        let (status, ..) = send(
            &state,
            write(Some(&token), CHECKPOINTS, json!({ "label": label })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, ..) = send(&state, get(CHECKPOINTS)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_change_running_anywhere_in_the_checkout_makes_the_next_wait() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    std::fs::create_dir_all(checkout.join("sub")).unwrap();
    // Listed at a folder inside the checkout, while another process holds
    // the checkout from its top level.
    let state = listing(dir.path(), &checkout.join("sub"), Some("topic"));
    let (_, token) = signed_in(&state, 3);
    std::fs::write(checkout.join("a.txt"), "two\n").unwrap();
    // A valid id must reach the claim before even looking up the checkpoint.
    let restore = format!("{CHECKPOINTS}/0000000000000001/restore");
    let held = sheprd_vcs::git::claim::resolve(checkout.to_str().unwrap(), "topic").unwrap();
    let held = sheprd_vcs::git::claim::claim(&held).unwrap();
    for (path, body) in [
        (COMMIT, json!({ "message": "x" })),
        (CHECKPOINTS, json!({ "label": "x" })),
        (restore.as_str(), json!({})),
    ] {
        let (status, ..) = send(&state, write(Some(&token), path, body)).await;
        assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{path}");
    }
    drop(held);
    let (status, _, body) = send(
        &state,
        write(Some(&token), COMMIT, json!({ "message": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn a_workspace_that_left_its_listed_branch_is_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let (checkout, _) = repository(dir.path());
    let state = listing(dir.path(), &checkout, Some("topic"));
    let (_, token) = signed_in(&state, 3);
    std::fs::write(checkout.join("a.txt"), "saved\n").unwrap();
    let id = if cfg!(any(target_os = "linux", target_os = "macos")) {
        let (status, _, body) = send(
            &state,
            write(Some(&token), CHECKPOINTS, json!({ "label": "saved" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_str::<sheprd_client::link::ops::CheckpointTaken>(&body)
            .unwrap()
            .id
            .unwrap()
    } else {
        // The branch check still runs before trying to run a local script.
        "0000000000000001".to_owned()
    };
    // The folder moves to another branch; the listing has not caught up,
    // and `topic` is now checked out in a linked worktree elsewhere.
    git(&checkout, &["stash", "-q", "-u"]);
    git(&checkout, &["switch", "-q", "-c", "other"]);
    let elsewhere = dir.path().join("elsewhere");
    git(
        &checkout,
        &[
            "worktree",
            "add",
            "-q",
            elsewhere.to_str().unwrap(),
            "topic",
        ],
    );
    std::fs::write(elsewhere.join("a.txt"), "theirs\n").unwrap();
    let restore = format!("{CHECKPOINTS}/{id}/restore");
    for (path, body) in [
        (restore.as_str(), json!({})),
        (COMMIT, json!({ "message": "x" })),
        (PUSH, json!({})),
    ] {
        let (status, _, body) = send(&state, write(Some(&token), path, body)).await;
        assert_eq!(status, StatusCode::CONFLICT, "{path}: {body}");
        assert!(body.contains("no longer on topic"), "{body}");
    }
    assert_eq!(
        std::fs::read_to_string(elsewhere.join("a.txt")).unwrap(),
        "theirs\n",
        "the other worktree is untouched"
    );
}

#[tokio::test]
async fn a_branch_gets_its_first_commit() {
    let dir = tempfile::tempdir().unwrap();
    let checkout = dir.path().join("fresh");
    std::fs::create_dir_all(&checkout).unwrap();
    git(&checkout, &["init", "-q", "-b", "topic"]);
    git(&checkout, &["config", "user.name", "Test"]);
    git(&checkout, &["config", "user.email", "test@example.invalid"]);
    git(&checkout, &["config", "commit.gpgsign", "false"]);
    std::fs::write(checkout.join("a.txt"), "one\n").unwrap();
    let state = listing(dir.path(), &checkout, Some("topic"));
    let (_, token) = signed_in(&state, 3);
    let (status, _, body) = send(
        &state,
        write(Some(&token), COMMIT, json!({ "message": "first" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(git(&checkout, &["log", "--format=%s"]).trim(), "first");
}
