//! A client's `Link` running operations through this build's own
//! `sheprd-remote-control call`, as it does on an SSH host.

#![cfg(all(feature = "server", any(target_os = "linux", target_os = "macos")))]
#![allow(clippy::unwrap_used)]

use sheprd_client::link::{Error, Link, LinkExt, RefusalKind, ShellLink, Via, ops::Capabilities};
use std::path::PathBuf;

fn link() -> ShellLink {
    ShellLink::local().with_program(PathBuf::from(env!("CARGO_BIN_EXE_sheprd-remote-control")))
}

#[test]
fn a_link_reads_what_this_host_can_do() {
    let known = link().call(&Capabilities {}).unwrap();
    assert!(
        known
            .operations
            .iter()
            .any(|name| name == "checkpoint.list")
    );
    assert_eq!(link().via(), Via::Local);
}

#[test]
fn an_operation_this_build_lacks_is_refused_as_unknown() {
    let reply = link()
        .call_raw(
            "files.read",
            b"{}",
            <Capabilities as sheprd_client::link::Operation>::LIMITS,
        )
        .unwrap();
    let text = String::from_utf8(reply).unwrap();
    assert!(text.contains("unknown_operation"), "{text}");
}

#[test]
fn a_typed_call_reads_the_refusal() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct Unknown {}
    impl sheprd_client::link::Operation for Unknown {
        const NAME: &'static str = "made.up";
        const LIMITS: sheprd_client::link::CallLimits =
            <Capabilities as sheprd_client::link::Operation>::LIMITS;
        type Answer = ();
    }
    match link().call(&Unknown {}) {
        Err(Error::Refused(refusal)) => assert_eq!(refusal.kind, RefusalKind::UnknownOperation),
        other => panic!("{other:?}"),
    }
}
