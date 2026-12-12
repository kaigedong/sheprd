use super::{ops::Capabilities, *};
use std::{
    io::Write as _,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

/// A stand-in `sheprd-remote-control` that answers with `body`, run with
/// its arguments and standard input saved beside it.
fn fake(dir: &Path, body: &str) -> PathBuf {
    let path = dir.join("sheprd-remote-control");
    let mut file = std::fs::File::create(&path).unwrap();
    writeln!(
        file,
        "#!/bin/sh\nprintf '%s ' \"$@\" > {dir}/args\ncat > {dir}/input\n{body}",
        dir = dir.display()
    )
    .unwrap();
    drop(file);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn a_call_runs_the_hosts_remote_control_with_the_request_on_stdin() {
    let dir = tempfile::tempdir().unwrap();
    let program = fake(
        dir.path(),
        r#"printf '%s' '{"ok":{"operations":["capabilities"]}}'"#,
    );
    let link = ShellLink::local().with_program(program);
    let known = link.call(&Capabilities {}).unwrap();
    assert_eq!(known.operations, ["capabilities"]);
    assert_eq!(
        std::fs::read_to_string(dir.path().join("args")).unwrap(),
        "call capabilities "
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("input")).unwrap(),
        "{}"
    );
    assert_eq!(link.via(), Via::Local);
}

#[test]
fn a_refusal_keeps_its_kind_and_words() {
    let dir = tempfile::tempdir().unwrap();
    let program = fake(
        dir.path(),
        r#"printf '%s' '{"refused":{"kind":"unknown_operation","message":"this host does not know capabilities"}}'"#,
    );
    let error = ShellLink::local()
        .with_program(program)
        .call(&Capabilities {})
        .unwrap_err();
    assert!(error.unsupported(), "{error:?}");
    assert_eq!(error.to_string(), "this host does not know capabilities");
}

#[test]
fn a_host_without_remote_control_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let link = ShellLink::local().with_program(dir.path().join("missing"));
    assert!(matches!(
        link.call(&Capabilities {}),
        Err(Error::NoRemoteControl)
    ));
}

#[test]
fn an_answer_that_is_not_a_reply_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let program = fake(dir.path(), "echo hello");
    assert!(matches!(
        ShellLink::local()
            .with_program(program)
            .call(&Capabilities {}),
        Err(Error::Decode(_))
    ));
}

#[test]
fn only_plain_names_reach_the_host() {
    for name in ["checkpoint.list", "capabilities", "a-b_c.d2"] {
        assert!(valid_name(name), "{name}");
    }
    for name in ["", ".x", "-x", "x y", "X", "x;rm", "x/y", &"x".repeat(65)] {
        assert!(!valid_name(name), "{name}");
    }
    let dir = tempfile::tempdir().unwrap();
    let program = fake(dir.path(), "exit 0");
    let link = ShellLink::local().with_program(program);
    assert!(matches!(
        link.call_raw("x;y", b"{}", Capabilities::LIMITS),
        Err(Error::Name)
    ));
    assert!(!dir.path().join("args").exists(), "nothing ran");
}

#[test]
fn a_link_is_a_trait_object() {
    let link: std::sync::Arc<dyn Link> = std::sync::Arc::new(ShellLink::local());
    assert_eq!(link.via(), Via::Local);
}

#[test]
fn a_remote_control_older_than_call_is_unsupported_not_failed() {
    let dir = tempfile::tempdir().unwrap();
    // An older build refuses its command line with usage and status 2.
    let program = fake(dir.path(), "echo 'usage' >&2; exit 2");
    let error = ShellLink::local()
        .with_program(program)
        .call(&Capabilities {})
        .unwrap_err();
    assert!(matches!(error, Error::TooOld), "{error:?}");
    assert!(error.unsupported());
}

#[test]
fn a_call_that_failed_on_the_host_is_never_unsupported() {
    let dir = tempfile::tempdir().unwrap();
    for body in [
        "exit 1",
        "printf partial; exit 2",
        "exit 3",
        "printf partial; exit 127",
    ] {
        let program = fake(dir.path(), body);
        let error = ShellLink::local()
            .with_program(program)
            .call(&Capabilities {})
            .unwrap_err();
        assert!(!error.unsupported(), "{body}: {error:?}");
    }
    let missing = ShellLink::local().with_program(dir.path().join("missing"));
    assert!(missing.call(&Capabilities {}).unwrap_err().unsupported());
}
