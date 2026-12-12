use super::{
    options::{Certificate, Invocation, ParseError, parse},
    *,
};
use std::{ffi::OsString, net::IpAddr, path::PathBuf};

mod bonjour;
mod call_verb;
mod control_socket;
mod desktop;
mod enroll;
mod fleet;
#[cfg(unix)]
mod fleet_joins;
mod github;
mod idle;
mod name;
mod presence_verb;
mod pull_requests_verb;
mod push_relay;
mod push_relay_revoke;
mod push_status;
mod push_status_verb;
mod relay_enroll;
mod relay_info_verb;
mod relay_options;
mod share_open_verb;
mod shutdown;
#[cfg(unix)]
mod signing;
mod test_push;
mod watchdog;

fn args(list: &[&str]) -> Vec<OsString> {
    std::iter::once("herdr-remote-control")
        .chain(list.iter().copied())
        .map(OsString::from)
        .collect()
}

fn serve(list: &[&str]) -> Options {
    match parse(args(list)).unwrap() {
        Invocation::Serve(options) => *options,
        other => panic!("expected serve, got {other:?}"),
    }
}

#[test]
fn serve_takes_its_defaults() {
    let options = serve(&["serve", "--state-dir", "/tmp/remote"]);
    assert_eq!(options.state_dir, PathBuf::from("/tmp/remote"));
    assert_eq!(options.port, 7443);
    assert!(options.bind.is_unspecified());
    assert_eq!(options.certificate, Certificate::Own);
    assert_eq!(options.privacy, Privacy::Excerpt);
    assert_eq!(
        options.device_idle,
        Some(Duration::from_secs(30 * 24 * 60 * 60))
    );
}

#[test]
fn target_nofile_raises_low_soft_limits_without_lowering_higher_ones() {
    assert_eq!(target_nofile(Some(256), None, 10_240), Some(10_240));
    assert_eq!(target_nofile(Some(256), Some(4_096), 10_240), Some(4_096));
    assert_eq!(target_nofile(Some(10_240), None, 10_240), None);
    assert_eq!(target_nofile(Some(65_536), None, 10_240), None);
    assert_eq!(target_nofile(None, None, 10_240), None);
    assert_eq!(target_nofile(Some(4_096), Some(4_096), 10_240), None);
}

#[test]
fn every_option_is_read() {
    let options = serve(&[
        "serve",
        "--state-dir",
        "/s",
        "--port",
        "8443",
        "--bind",
        "192.168.1.20",
        "--cert",
        "/c.pem",
        "--key",
        "/k.pem",
        "--privacy",
        "excerpt",
        "--device-idle-days",
        "7",
    ]);
    assert_eq!(options.port, 8443);
    assert_eq!(options.bind, "192.168.1.20".parse::<IpAddr>().unwrap());
    assert_eq!(
        options.certificate,
        Certificate::Files {
            cert: "/c.pem".into(),
            key: "/k.pem".into()
        }
    );
    assert_eq!(options.privacy, Privacy::Excerpt);
    assert_eq!(
        options.device_idle,
        Some(Duration::from_secs(7 * 24 * 60 * 60))
    );
}

#[test]
fn live_activities_are_detailed_unless_asked() {
    use crate::app::config::ActivityDetail;

    let options = serve(&["serve", "--state-dir", "/s"]);
    assert_eq!(options.live_activities, ActivityDetail::Detailed);
    let args = ["serve", "--state-dir", "/s", "--live-activities", "generic"];
    assert_eq!(serve(&args).live_activities, ActivityDetail::Generic);
}

#[test]
fn zero_idle_days_keeps_devices_until_revoked() {
    let options = serve(&["serve", "--state-dir", "/s", "--device-idle-days", "0"]);
    assert_eq!(options.device_idle, None);
}

#[test]
fn bad_command_lines_are_refused_before_anything_starts() {
    assert_eq!(parse(args(&["serve"])).unwrap_err(), ParseError::NoStateDir);
    assert_eq!(
        parse(args(&["serve", "--state-dir", "/s", "--cert", "/c"])).unwrap_err(),
        ParseError::CertificatePair
    );
    assert_eq!(
        parse(args(&["serve", "--state-dir", "/s", "--port", "0"])).unwrap_err(),
        ParseError::Value { option: "--port" }
    );
    assert_eq!(
        parse(args(&["serve", "--state-dir", "/s", "--bind", "nowhere"])).unwrap_err(),
        ParseError::Value { option: "--bind" }
    );
    assert_eq!(
        parse(args(&["serve", "--state-dir"])).unwrap_err(),
        ParseError::Missing("--state-dir")
    );
    assert_eq!(
        parse(args(&[
            "serve",
            "--state-dir",
            "/s",
            "--device-idle-days",
            "3651"
        ]))
        .unwrap_err(),
        ParseError::Value {
            option: "--device-idle-days"
        }
    );
    assert!(matches!(
        parse(args(&["serve", "--frob"])),
        Err(ParseError::Unknown(_))
    ));
    assert_eq!(parse(args(&[])).unwrap(), Invocation::Help);
    assert_eq!(parse(args(&["--version"])).unwrap(), Invocation::Version);
}

#[test]
fn fingerprints_read_as_colon_separated_hex() {
    assert_eq!(colon_hex(&[0x5f, 0x2a, 0x01]), "5F:2A:01");
}

#[test]
fn serve_takes_the_daemon_and_chat_locations_herdr_ui_resolved() {
    let options = serve(&["serve", "--state-dir", "/s"]);
    assert_eq!((options.herdr_socket, options.chat_dir), (None, None));
    let options = serve(&[
        "serve",
        "--state-dir",
        "/s",
        "--herdr-socket",
        "/h/herdr-client.sock",
        "--chat-dir",
        "/h/acp",
        "--wsl-catalog",
        "/h/wsl.json",
    ]);
    assert_eq!(
        options.herdr_socket,
        Some(PathBuf::from("/h/herdr-client.sock"))
    );
    assert_eq!(options.chat_dir, Some(PathBuf::from("/h/acp")));
    assert_eq!(options.wsl_catalog, Some(PathBuf::from("/h/wsl.json")));
    assert_eq!(
        parse(args(&["serve", "--state-dir", "/s", "--chat-dir"])),
        Err(ParseError::Missing("--chat-dir"))
    );
}

mod core_endpoint;
