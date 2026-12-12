#![allow(clippy::disallowed_methods)]

use super::*;
use sheprd_client::link::ops::{Checkout, CheckpointTake, CheckpointTaken};
use std::{path::Path, process::Command};

fn refused<T: DeserializeOwned + std::fmt::Debug>(reply: &[u8]) -> Refusal {
    match decode::<T>(reply) {
        Reply::Refused(refusal) => refusal,
        Reply::Ok(answer) => panic!("answered {answer:?}"),
    }
}

fn answer<T: DeserializeOwned>(reply: &[u8]) -> T {
    match decode::<T>(reply) {
        Reply::Ok(answer) => answer,
        Reply::Refused(refusal) => panic!("refused: {refusal:?}"),
    }
}

#[test]
fn capabilities_lists_every_operation_this_host_runs() {
    let known: Known = answer(&call(Capabilities::NAME, b"{}"));
    assert_eq!(known.operations, NAMES);
    for name in NAMES {
        let reply = call(name, b"not json");
        let refusal = refused::<serde_json::Value>(&reply);
        assert_eq!(
            refusal.kind,
            RefusalKind::BadRequest,
            "{name} is registered"
        );
    }
}

#[test]
fn an_unknown_operation_says_this_host_is_older() {
    let refusal = refused::<()>(&call("files.read", b"{}"));
    assert_eq!(refusal.kind, RefusalKind::UnknownOperation);
    assert!(
        refusal.message.contains("files.read"),
        "{}",
        refusal.message
    );
    let refusal = refused::<()>(&call("x; rm -rf ~", b"{}"));
    assert!(
        !refusal.message.contains("rm"),
        "a bad name is never echoed"
    );
}

#[test]
fn unknown_request_fields_are_refused() {
    let refusal = refused::<()>(&call(Capabilities::NAME, br#"{"shell":"id"}"#));
    assert_eq!(refusal.kind, RefusalKind::BadRequest);
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn request<O: Operation>(op: &O) -> Vec<u8> {
    serde_json::to_vec(op).unwrap()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[test]
fn a_local_checkpoint_explains_why_it_cannot_run() {
    let temp = tempfile::tempdir().unwrap();
    git(temp.path(), &["init", "-q", "-b", "main"]);
    let take = CheckpointTake {
        checkout: Checkout {
            repo_key: git(temp.path(), &["rev-parse", "--absolute-git-dir"]),
            branch: "main".into(),
        },
        label: "saved".into(),
    };
    let refusal = refused::<CheckpointTaken>(&call(CheckpointTake::NAME, &request(&take)));
    assert_eq!(refusal.kind, RefusalKind::Conflict);
    assert!(refusal.message.contains("Linux or macOS"), "{refusal}");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn checkpoints_run_through_the_registry_as_a_desktop_calls_them() {
    use sheprd_client::link::ops::{
        CheckpointList, CheckpointListing, CheckpointRestore, CheckpointRestored,
    };
    let temp = tempfile::tempdir().unwrap();
    let main = temp.path().join("main");
    std::fs::create_dir(&main).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    std::fs::write(main.join("a.txt"), "one\n").unwrap();
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-q", "-m", "base"]);
    let checkout = Checkout {
        repo_key: git(
            &main,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        ),
        branch: "main".into(),
    };
    std::fs::write(main.join("a.txt"), "saved version\n").unwrap();
    let take = CheckpointTake {
        checkout: checkout.clone(),
        label: "saved".into(),
    };
    let taken: CheckpointTaken = answer(&call(CheckpointTake::NAME, &request(&take)));
    let id = taken.id.unwrap();
    std::fs::write(main.join("a.txt"), "changed afterwards\n").unwrap();
    let restore = CheckpointRestore {
        checkout: checkout.clone(),
        id,
    };
    let _: CheckpointRestored = answer(&call(CheckpointRestore::NAME, &request(&restore)));
    assert_eq!(
        std::fs::read_to_string(main.join("a.txt")).unwrap(),
        "saved version\n"
    );
    let list = CheckpointList { checkout };
    let listing: CheckpointListing = answer(&call(CheckpointList::NAME, &request(&list)));
    let labels: Vec<_> = listing
        .checkpoints
        .iter()
        .map(|c| c.label.as_str())
        .collect();
    assert_eq!(labels, ["Before restoring a checkpoint", "saved"]);

    let missing = CheckpointRestore {
        checkout: Checkout {
            repo_key: "relative/path".into(),
            branch: "main".into(),
        },
        id: "0000000000000001".into(),
    };
    let refusal = refused::<CheckpointRestored>(&call(CheckpointRestore::NAME, &request(&missing)));
    assert_eq!(refusal.kind, RefusalKind::BadRequest);
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_write_held_by_another_process_makes_a_checkpoint_wait() {
    let temp = tempfile::tempdir().unwrap();
    let main = temp.path().join("main");
    std::fs::create_dir(&main).unwrap();
    git(&main, &["init", "-q", "-b", "main"]);
    std::fs::write(main.join("a.txt"), "one\n").unwrap();
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-q", "-m", "base"]);
    std::fs::write(main.join("a.txt"), "two\n").unwrap();
    // The daemon's Commit holds the checkout, as another process would.
    let held = sheprd_vcs::git::claim::resolve(main.to_str().unwrap(), "main").unwrap();
    let held = sheprd_vcs::git::claim::claim(&held).unwrap();
    let take = CheckpointTake {
        checkout: Checkout {
            repo_key: git(
                &main,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            ),
            branch: "main".into(),
        },
        label: "x".into(),
    };
    let refusal = refused::<CheckpointTaken>(&call(CheckpointTake::NAME, &request(&take)));
    assert_eq!(refusal.kind, RefusalKind::Busy);
    drop(held);
    let taken: CheckpointTaken = answer(&call(CheckpointTake::NAME, &request(&take)));
    assert!(taken.id.is_some());
}
