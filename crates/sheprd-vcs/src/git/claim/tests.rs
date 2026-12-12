use super::*;
use std::process::Command;

fn git_in(dir: &Path, args: &[&str]) {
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
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn repository() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let main = temp.path().join("main");
    std::fs::create_dir_all(main.join("sub")).unwrap();
    git_in(&main, &["init", "-q", "-b", "topic"]);
    git_in(&main, &["commit", "-q", "--allow-empty", "-m", "first"]);
    (temp, main)
}

#[test]
fn any_folder_of_a_checkout_resolves_to_it() {
    let (_temp, main) = repository();
    let top = resolve(main.to_str().unwrap(), "topic").unwrap();
    let sub = resolve(main.join("sub").to_str().unwrap(), "topic").unwrap();
    assert_eq!(top, sub);
    assert!(top.git_dir.ends_with(".git"), "{top:?}");
}

#[test]
fn a_folder_on_another_branch_than_listed_is_refused() {
    let (_temp, main) = repository();
    assert!(matches!(
        resolve(main.to_str().unwrap(), "elsewhere"),
        Err(crate::Error::Git(Error::OtherBranch { .. }))
    ));
    let plain = tempfile::tempdir().unwrap();
    assert!(matches!(
        resolve(plain.path().to_str().unwrap(), "topic"),
        Err(crate::Error::Git(Error::NotCheckout))
    ));
}

#[test]
fn one_change_at_a_time_from_any_folder_of_the_checkout() {
    let (_temp, main) = repository();
    let top = resolve(main.to_str().unwrap(), "topic").unwrap();
    let sub = resolve(main.join("sub").to_str().unwrap(), "topic").unwrap();
    let held = claim(&top).unwrap();
    // Model a child between fork and exec that still has the descriptor.
    #[cfg(unix)]
    let _inherited = held.file.try_clone().unwrap();
    assert!(matches!(claim(&sub), Err(crate::Error::Git(Error::Busy))));
    drop(held);
    claim(&sub).unwrap();
}

#[test]
fn linked_worktrees_are_claimed_apart() {
    let (temp, main) = repository();
    let other = temp.path().join("other");
    git_in(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            other.to_str().unwrap(),
            "-b",
            "other",
        ],
    );
    let main = resolve(main.to_str().unwrap(), "topic").unwrap();
    let other = resolve(other.to_str().unwrap(), "other").unwrap();
    assert_eq!(main.common_dir, other.common_dir);
    let _held = claim(&main).unwrap();
    claim(&other).unwrap();
}

#[test]
fn a_branch_finds_the_worktree_that_has_it() {
    let (temp, main) = repository();
    let other = temp.path().join("other");
    git_in(
        &main,
        &[
            "worktree",
            "add",
            "-q",
            other.to_str().unwrap(),
            "-b",
            "other",
        ],
    );
    let resolved = resolve(other.to_str().unwrap(), "other").unwrap();
    let found = find(&resolved.common_dir, "other").unwrap();
    assert_eq!(found, resolved);
    assert_eq!(
        find(&resolved.common_dir, "topic").unwrap().toplevel,
        resolve(main.to_str().unwrap(), "topic").unwrap().toplevel
    );
    assert!(matches!(
        find(&resolved.common_dir, "nowhere"),
        Err(crate::Error::Git(Error::OtherBranch { .. }))
    ));
}

#[test]
fn a_branch_before_its_first_commit_resolves() {
    let temp = tempfile::tempdir().unwrap();
    git_in(temp.path(), &["init", "-q", "-b", "fresh"]);
    let resolved = resolve(temp.path().to_str().unwrap(), "fresh").unwrap();
    assert_eq!(resolved.branch, "fresh");
    assert!(matches!(
        resolve(temp.path().to_str().unwrap(), "other"),
        Err(crate::Error::Git(Error::OtherBranch { .. }))
    ));
}

#[test]
fn a_detached_checkout_is_on_no_listed_branch() {
    let (_temp, main) = repository();
    git_in(&main, &["checkout", "-q", "--detach"]);
    assert!(matches!(
        resolve(main.to_str().unwrap(), "topic"),
        Err(crate::Error::Git(Error::OtherBranch { .. }))
    ));
}

#[test]
fn a_desktop_write_waits_for_the_change_running_then_goes() {
    let (_temp, main) = repository();
    let top = resolve(main.to_str().unwrap(), "topic").unwrap();
    let held = claim(&top).unwrap();
    let folder = main.join("sub").to_str().unwrap().to_owned();
    assert!(matches!(
        wait(&folder, Instant::now() + Duration::from_millis(200)),
        Err(crate::Error::Git(Error::Busy))
    ));
    let waiting =
        std::thread::spawn(move || wait(&folder, Instant::now() + Duration::from_secs(10)));
    std::thread::sleep(Duration::from_millis(150));
    drop(held);
    let _claim = waiting.join().unwrap().unwrap();
    assert!(matches!(claim(&top), Err(crate::Error::Git(Error::Busy))));
}
