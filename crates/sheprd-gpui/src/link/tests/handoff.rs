//! A shared session's link that would start the app goes to a fresh app
//! instead, so its secret leaves with the process that carried it.

use super::super::handoff::{Started, hand_over, wanted};
use super::*;
use std::{cell::Cell, time::Duration};

struct Fake(Cell<usize>);

impl Started for &Fake {
    fn running(&mut self) -> bool {
        self.0.get() > 0
    }
}

fn unavailable() -> crate::Error {
    crate::Error::Control(crate::control::Error::Unavailable {
        path: "/nowhere".into(),
        source: std::io::Error::from(std::io::ErrorKind::NotFound),
    })
}

fn share() -> Link {
    Link::parse("sheprd://share?link=https%3A%2F%2Fx.example%2Fshare%2F%23c2VjcmV0").unwrap()
}

#[test]
fn only_shared_sessions_hand_over() {
    assert!(wanted(&share()));
    assert!(!wanted(&Link::parse("sheprd://device?id=abc").unwrap()));
}

#[test]
fn the_link_goes_to_the_fresh_app_once_it_listens() {
    let tries = Cell::new(0);
    let app = Fake(Cell::new(1));
    let exit = hand_over(
        &share(),
        || Ok(&app),
        |_| {
            tries.set(tries.get() + 1);
            if tries.get() < 3 {
                Err(unavailable())
            } else {
                Ok(String::new())
            }
        },
        Duration::from_secs(5),
    );
    assert_eq!(exit, Some(std::process::ExitCode::SUCCESS));
    assert_eq!(tries.get(), 3);
}

#[test]
fn an_app_that_stops_or_never_starts_leaves_the_link_here() {
    let gone = Fake(Cell::new(0));
    assert_eq!(
        hand_over(
            &share(),
            || Ok(&gone),
            |_| Err(unavailable()),
            Duration::from_secs(5)
        ),
        None
    );
    let failed: std::io::Result<&Fake> = Err(std::io::Error::other("no exe"));
    assert_eq!(
        hand_over(
            &share(),
            || failed,
            |_| Ok(String::new()),
            Duration::from_secs(5)
        ),
        None
    );
}
