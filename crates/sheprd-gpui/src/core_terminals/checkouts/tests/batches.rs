use super::*;
use sheprd_vcs::git::Identity;

#[test]
fn a_failed_batch_does_not_skip_later_worktrees() {
    let mut folders = vec![Answer {
        cwd: "/main".into(),
        identity: Lookup::Ready(Some(Identity {
            key: "/main/.git".into(),
            label: "main".into(),
            branch: None,
            root: "/main".into(),
            linked: false,
        })),
        upstream: None,
    }];
    folders.extend((0..BATCH_SIZE + 2).map(|i| Answer {
        cwd: format!("/trees/{i}"),
        identity: Lookup::Unavailable,
        upstream: None,
    }));
    let mut calls = 0;
    let found = resolve_with(&folders, None, |input| {
        calls += 1;
        if calls == 1 {
            return None;
        }
        let last = BATCH_SIZE + 1;
        assert_eq!(
            input,
            format!("/main/.git\n\n/trees/{BATCH_SIZE}\n\n\n/trees/{last}\n\n\n").as_bytes()
        );
        Some("\n/main/.git\n".into())
    });
    assert_eq!(calls, 2);
    assert_eq!(found.len(), 1);
    assert!(found.contains_key(&format!("/trees/{}", BATCH_SIZE + 1)));
    for reply in ["/main/.git\n", "\n/main/.git", "/other/.git\n\n"] {
        assert!(resolve_with(&folders[..3], None, |_| Some(reply.into())).is_empty());
    }
}
