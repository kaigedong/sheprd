//! A sign-in started here opens its page and copies its code once each is
//! known, ignores the state its click replaced, and never acts on a page
//! off the agent's own sites.

use super::{ANSWER_WITHIN, Started, Step, device_code, step, trusted};
use std::time::Instant;

fn now() -> Instant {
    Instant::now()
}
use sheprd_chat_protocol::{AuthPrompt, AuthState};

const PAGE: &str = "https://auth.openai.com/codex/device";

fn codex(state: AuthState) -> AuthPrompt {
    AuthPrompt {
        agent: "codex".into(),
        agent_name: "Codex".into(),
        methods: Vec::new(),
        state,
    }
}

fn progress(url: Option<&str>, code: Option<&str>) -> AuthPrompt {
    codex(AuthState::InProgress {
        method_id: "device_auth".into(),
        url: url.map(Into::into),
        user_code: code.map(Into::into),
        instructions: String::new(),
        expects_code: false,
        code_label: None,
    })
}

fn failed() -> AuthPrompt {
    codex(AuthState::Failed {
        message: "timed out".into(),
    })
}

#[test]
fn a_retry_waits_past_the_failure_it_replaced() {
    let mut started = Started::new("device_auth", Some(&failed()), now());
    let stale = step(&mut started, Some(&failed()), now());
    assert_eq!(
        stale,
        Step {
            keep: true,
            ..Step::default()
        }
    );
    let answered = step(
        &mut started,
        Some(&progress(Some(PAGE), Some("AB-12"))),
        now(),
    );
    assert_eq!(answered.open.as_deref(), Some(PAGE));
    assert_eq!(answered.copy.as_deref(), Some("AB-12"));
}

#[test]
fn a_code_after_the_page_is_still_copied_once() {
    let mut started = Started::new("device_auth", None, now());
    let page = step(&mut started, Some(&progress(Some(PAGE), None)), now());
    assert_eq!(page.open.as_deref(), Some(PAGE));
    assert_eq!(page.copy, None);
    assert!(page.keep);
    let code = step(
        &mut started,
        Some(&progress(Some(PAGE), Some("AB-12"))),
        now(),
    );
    assert_eq!(code.open, None, "the page opens once");
    assert_eq!(code.copy.as_deref(), Some("AB-12"));
    let again = step(
        &mut started,
        Some(&progress(Some(PAGE), Some("AB-12"))),
        now(),
    );
    assert_eq!((again.open, again.copy), (None, None));
}

#[test]
fn a_page_off_the_agents_sites_neither_opens_nor_copies() {
    for url in [
        "vscode://open?file=/etc/passwd",
        "file:///etc/passwd",
        "http://auth.openai.com/device",
        "https://openai.com.evil.example/device",
        "https://user@auth.openai.com/device",
    ] {
        let mut started = Started::new("device_auth", None, now());
        let step = step(
            &mut started,
            Some(&progress(Some(url), Some("AB-12"))),
            now(),
        );
        assert_eq!((step.open, step.copy), (None, None), "{url}");
        assert!(!trusted("codex", url), "{url}");
    }
    assert!(!trusted("not-an-agent", PAGE));
}

#[test]
fn a_sign_in_that_moves_on_is_let_go() {
    let mut started = Started::new("device_auth", None, now());
    assert!(!step(&mut started, None, now()).keep);
    let mut started = Started::new("device_auth", None, now());
    assert!(!step(&mut started, Some(&failed()), now()).keep);
    let mut started = Started::new("api_key", None, now());
    assert!(!step(&mut started, Some(&progress(Some(PAGE), None)), now()).keep);
}

#[test]
fn a_retry_that_fails_as_before_is_let_go() {
    // The retry answers with progress, then fails with the same message: the
    // failure is news now, so a later start elsewhere opens nothing here.
    let mut started = Started::new("device_auth", Some(&failed()), now());
    assert!(step(&mut started, Some(&progress(None, None)), now()).keep);
    assert!(!step(&mut started, Some(&failed()), now()).keep);
    // A start whose failure never visibly changed the card is let go too.
    let at = now();
    let mut started = Started::new("device_auth", Some(&failed()), at);
    assert!(step(&mut started, Some(&failed()), at).keep);
    let late = at + ANSWER_WITHIN;
    assert!(!step(&mut started, Some(&failed()), late).keep);
}

#[test]
fn only_a_device_code_shape_is_shown_or_copied() {
    assert_eq!(device_code("K7QM-4XTR"), Some("K7QM-4XTR"));
    for code in [
        "",
        "AB-12\n\nattacker text",
        "AB 12",
        "AB-12\u{202e}",
        &"A".repeat(41),
    ] {
        assert_eq!(device_code(code), None, "{code:?}");
        let mut started = Started::new("device_auth", None, now());
        let step = step(&mut started, Some(&progress(Some(PAGE), Some(code))), now());
        assert_eq!(step.open.as_deref(), Some(PAGE), "{code:?}");
        assert_eq!(step.copy, None, "{code:?}");
    }
}
