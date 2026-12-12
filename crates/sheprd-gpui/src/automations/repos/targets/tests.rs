use super::*;

#[test]
fn worktrees_fold_into_their_repository() {
    let mut targets = Targets::default();
    let local = Machine::Local;
    targets.checkout(&local, "Local", "/code/app", "/code/app");
    targets.checkout(&local, "Local", "/wt/app/lucky-harbor", "/code/app");
    targets.checkout(&local, "Local", "/wt/app/pr-12/", "/code/app");
    targets.checkout(&local, "Local", "/code/butler", "/code/butler");
    targets.repo(&local, "Local", "/wt/app/pr-12");
    targets.repo(&local, "Local", "/code/Alpha");
    let list = targets.finish();

    let names: Vec<&str> = list.iter().map(RepoTarget::name).collect();
    assert_eq!(names, ["Alpha", "app", "butler"]);
    assert!(list[1].holds("/wt/app/pr-12"));
    assert!(list[1].holds("/code/app/"));
    assert!(!list[2].holds("/wt/app/pr-12"));
}

#[test]
fn remote_paths_are_judged_by_any_hosts_rules() {
    for path in [
        "/home/user/app",
        "C:\\code\\app",
        "d:/code/app",
        "\\\\server\\share\\app",
    ] {
        assert!(absolute(path), "{path}");
    }
    for path in ["app", "code/app", "C:app", ""] {
        assert!(!absolute(path), "{path}");
    }
    let target = |repo: &str| RepoTarget {
        machine: Machine::Local,
        host_label: "pc".to_owned(),
        repo: repo.to_owned(),
        checkouts: Vec::new(),
    };
    assert_eq!(target("C:\\code\\app").name(), "app");
    assert_eq!(target("/home/user/app").name(), "app");
}
