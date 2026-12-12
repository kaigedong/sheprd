#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::usage::{
    model::{Account, Kind, Report, Section},
    registry,
};
use sheprd_chat_protocol::{Choice, ConfigOption, OptionKind};
use std::time::Duration;

fn select(category: OptionCategory, current: &str) -> ConfigOption {
    ConfigOption {
        category,
        description: None,
        id: current.into(),
        kind: OptionKind::Select {
            choices: vec![Choice {
                description: None,
                group: None,
                id: current.into(),
                name: current.into(),
            }],
            current: current.into(),
        },
        name: current.into(),
    }
}

fn chat(status: Status, model: &str, effort: &str) -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.status = status;
    transcript.options = vec![
        select(OptionCategory::Model, model),
        select(OptionCategory::ThoughtLevel, effort),
    ];
    transcript
}

#[test]
fn turn_ends_and_setting_changes_are_boundaries() {
    // Other tests' chats raise the shared flag too, so this reads what
    // each look returns.
    let mut boundary = Boundary::default();
    let crossed = boundary.observe(&chat(Status::Working, "opus", "high"));
    assert!(!crossed, "the first look only remembers");
    let crossed = boundary.observe(&chat(Status::Working, "opus", "high"));
    assert!(!crossed, "streaming is no boundary");
    let crossed = boundary.observe(&chat(Status::Idle, "opus", "high"));
    assert!(crossed, "a turn ended");
    let crossed = boundary.observe(&chat(Status::Idle, "opus", "high"));
    assert!(!crossed);
    let crossed = boundary.observe(&chat(Status::Idle, "opus", "low"));
    assert!(crossed, "the thinking level changed");
    let crossed = boundary.observe(&chat(Status::Idle, "sonnet", "low"));
    assert!(crossed, "the model changed");
    let crossed = boundary.observe(&chat(Status::Idle, "sonnet", "low"));
    assert!(!crossed);
}

#[test]
fn each_window_and_further_limit_becomes_a_row() {
    let claude = registry::find("claude").unwrap();
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
    let resets = at + Duration::from_secs(3_600);
    let report = Report::new(
        claude,
        Account {
            email: Some(sheprd_usage::Text::service("me@example.com")),
            plan: None,
        },
        vec![
            Window::new(Kind::Session, 42.5, Some(resets), None),
            Window::new(Kind::Weekly, 10., None, None),
        ],
    )
    .with_sections([Section::Limit(Window::new(
        Kind::Named(sheprd_usage::Text::service("Opus")),
        7.,
        None,
        Some(Duration::from_secs(60)),
    ))]);
    let fresh = [
        Fresh {
            host: Host::Ssh("box".into()),
            report: report.clone(),
            at,
        },
        Fresh {
            host: Host::Demo,
            report,
            at,
        },
    ];
    let rows = rows(&fresh);
    assert_eq!(rows.len(), 3, "demo answers are left out: {rows:?}");
    let session = &rows[0];
    assert_eq!(session.at, 1_000_000);
    assert_eq!(session.host, "ssh:box");
    assert_eq!(session.provider, "claude");
    assert_eq!(session.account.as_deref(), Some("me@example.com"));
    assert_eq!(session.window, "session");
    assert_eq!(session.used, 42.5);
    assert_eq!(session.resets_at, Some(4_600_000));
    assert_eq!(session.length_s, Some(5 * 3600));
    assert_eq!(rows[1].window, "weekly");
    assert_eq!(rows[2].window, "Opus");
    assert_eq!(rows[2].length_s, Some(60));
}

#[test]
fn limits_sharing_a_message_become_separate_rows() {
    let minimax = registry::find("minimax").unwrap();
    let named = |service: &str| {
        Window::new(
            Kind::Named(
                sheprd_usage::Text::message("usage-minimax-daily")
                    .arg("service", sheprd_usage::Text::service(service)),
            ),
            10.,
            None,
            None,
        )
    };
    let report = Report::new(
        minimax,
        Account::default(),
        vec![named("video"), named("speech")],
    );
    let rows = rows(&[Fresh {
        host: Host::Local,
        report,
        at: SystemTime::UNIX_EPOCH,
    }]);
    let windows: Vec<&str> = rows.iter().map(|row| row.window.as_str()).collect();
    assert_eq!(windows.len(), 2);
    assert_ne!(windows[0], windows[1], "{windows:?}");
    assert!(
        windows
            .iter()
            .all(|window| window.starts_with("usage-minimax-daily(service="))
    );
}
