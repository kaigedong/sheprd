//! What the helper's exits and answers mean, and running it: the link on
//! its standard input only, its answer bounded, and a stalled one ended.

use super::*;
use fetch::{Error, Output, interpret};

fn output(code: i32, stdout: &[u8], stderr: &str) -> Output {
    Output {
        code: Some(code),
        stdout: stdout.to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

fn answer(version: u32) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "version": version,
        "relay": "https://Relay.Example.org/r/1",
        "mode": "live",
        "transcript": transcript(),
    }))
    .unwrap()
}

#[test]
fn a_good_answer_is_the_session_and_its_relay() {
    let fetched = interpret(output(0, &answer(1), ""), &link()).unwrap();
    assert_eq!(fetched.relay, "relay.example.org");
    assert_eq!(fetched.transcript, transcript());
}

#[test]
fn exit_codes_name_each_failure() {
    let link = link();
    let failed = |code, stdout: &[u8], stderr| interpret(output(code, stdout, stderr), &link);
    assert!(matches!(
        failed(2, b"", "bad link"),
        Err(Error::InvalidLink)
    ));
    assert!(matches!(failed(3, b"", ""), Err(Error::Gone)));
    assert!(matches!(failed(4, b"", ""), Err(Error::Expired)));
    assert!(matches!(failed(5, b"", ""), Err(Error::Offline)));
    assert!(matches!(failed(6, b"", ""), Err(Error::Version)));
    assert!(matches!(failed(0, &answer(2), ""), Err(Error::Version)));
    assert!(matches!(
        failed(0, b"{not json", ""),
        Err(Error::Malformed(_))
    ));
    // An older helper refuses the verb with its usage.
    assert!(matches!(
        failed(
            2,
            b"",
            "herdr-remote: unknown option share-open\n\nUsage: sheprd-remote-control serve --state-dir DIR"
        ),
        Err(Error::Outdated)
    ));
    let too_large = vec![b' '; fetch::MAX_ANSWER + 1];
    assert!(matches!(failed(0, &too_large, ""), Err(Error::TooLarge)));
}

#[test]
fn another_failure_says_the_helpers_first_line_without_the_secret() {
    let reason =
        format!("\n  herdr-remote: share-open: could not reach {PAGE}\x1b[31m\nsecond line");
    let Err(Error::Failed(text)) = interpret(output(1, b"", &reason), &link()) else {
        panic!("a failure");
    };
    assert!(!text.contains("c2VjcmV0LXNoYXJl"), "{text}");
    assert!(!text.contains('\x1b'), "{text}");
    assert!(text.starts_with("could not reach https://x.sheprd-relay.dev/share/#…"));
    assert!(!text.contains("second line"));
    let signal = Output {
        code: None,
        ..Output::default()
    };
    assert!(matches!(interpret(signal, &link()), Err(Error::Failed(_))));
}

#[cfg(unix)]
mod process {
    use super::*;
    use std::{process::Command, time::Duration};

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn the_link_goes_on_standard_input_only() {
        let echoed = fetch::run(
            sh(r#"printf 'args:%s;' "$#"; cat"#),
            PAGE.as_bytes(),
            Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(echoed.code, Some(0));
        assert_eq!(echoed.stdout, format!("args:0;{PAGE}").into_bytes());
    }

    #[test]
    fn an_answer_is_read_up_to_its_bound() {
        let big = fetch::run(
            sh("head -c 7000000 /dev/zero"),
            b"",
            Duration::from_secs(20),
        )
        .unwrap();
        assert_eq!(big.stdout.len(), fetch::MAX_ANSWER + 1);
    }

    #[test]
    fn a_stalled_helper_is_ended() {
        let stalled = fetch::run(sh("sleep 30"), b"", Duration::from_millis(200));
        assert!(matches!(stalled, Err(Error::TimedOut)));
    }

    #[test]
    fn a_missing_helper_is_named() {
        let missing = fetch::run(
            Command::new("/nonexistent/sheprd-remote-control"),
            b"",
            Duration::from_secs(1),
        );
        assert!(matches!(missing, Err(Error::Missing)));
    }
}
