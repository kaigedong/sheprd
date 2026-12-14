#![allow(clippy::unwrap_used)]

use super::*;
use std::path::Path;

mod phone;
mod profiles;

#[test]
fn the_demo_environment_names_only_the_profile() {
    let profile = Profile::new(PathBuf::from("/state/demo/1"));
    for (name, value) in profile.environment() {
        let value = Path::new(&value);
        let inside = value.starts_with("/state/demo/1");
        let fixed = matches!(name, "HC_SESSION" | "PATH" | "SHELL");
        assert!(
            inside || fixed,
            "{name}={} leaves the profile",
            value.display()
        );
    }
    let names: Vec<_> = profile
        .environment()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    for token in [
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
    ] {
        assert!(!names.contains(&token) && !profile::KEPT.contains(&token));
    }
    for display in ["DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY"] {
        assert!(profile::KEPT.contains(&display));
    }
}

#[test]
fn without_the_flag_nothing_happens() {
    let mut args = vec![OsString::from("--classic")];
    assert!(enter(&mut args).is_none());
    assert_eq!(args, [OsString::from("--classic")]);
}

#[test]
fn a_plain_launch_outside_a_demo_profile_is_not_the_demo() {
    // The demo app is started without arguments; only its profile's
    // environment makes a bare launch the demo.
    assert!(std::env::var_os(profile::VARIABLE).is_none());
    let mut args = Vec::new();
    assert!(enter(&mut args).is_none());
}

#[test]
fn a_profile_whose_socket_is_elsewhere_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let profile = Profile::new(dir.path().to_owned());
    profile.create().unwrap();
    // This test process's HC_SOCKET is not the profile's.
    assert!(matches!(start(profile), Err(Error::Profile(_))));
    assert!(!active());
    assert_eq!(ui::height(), 0.);
    assert!(ui::banner().is_none());
}

#[test]
fn sample_demo_mod_loads_and_renders_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    seed::seed_sample_mod(dir.path()).unwrap();
    let mod_dir = dir
        .path()
        .join(sheprd_client::local_path::CONFIG_DIR_NAME)
        .join("gpui-mods")
        .join("demo-pulse");
    let sources = sheprd_mods::Sources::read(&mod_dir).unwrap();
    assert_eq!(sources.manifest.name, "demo-pulse");
    assert!(sources.manifest.activity.is_some());
    let now = std::time::SystemTime::UNIX_EPOCH;
    let mut loaded = sheprd_mods::Mod::load(&sources, sheprd_mods::Limits::default(), now).unwrap();
    let rendered = loaded.view(&sheprd_mods::State::default(), now).unwrap();
    assert!(rendered.is_some());
    let effects = loaded.update(&"ping".into(), now).unwrap();
    assert!(effects.is_empty());
}

#[test]
fn demo_automations_serve_status_and_mutations() {
    let raw = automations::run(&["status", "--json"]);
    let status: sheprd_automation::report::Status = serde_json::from_slice(&raw).unwrap();
    assert!(status.daemon.running);
    assert!(status.scripts.len() >= 3);
    assert!(!status.runs.is_empty());

    let detail_raw = automations::run(&["runs", "show", "41", "--json"]);
    let detail: sheprd_automation::report::RunDetail = serde_json::from_slice(&detail_raw).unwrap();
    assert_eq!(detail.run.id, 41);
    assert!(!detail.steps.is_empty());

    let done_raw = automations::run(&["run-now", "nightly-triage", "--json"]);
    let done: sheprd_automation::report::Done = serde_json::from_slice(&done_raw).unwrap();
    assert!(done.ok);
    assert!(done.run.is_some());

    let sample = &sheprd_automation::samples::ALL[0];
    let install_raw = automations::run(&[
        "install-sample",
        sample.id,
        "--repo",
        "/demo/acme-api",
        "--json",
    ]);
    let installed_done: sheprd_automation::report::Done =
        serde_json::from_slice(&install_raw).unwrap();
    assert!(installed_done.ok);
    let after_raw = automations::run(&["status", "--json"]);
    let after: sheprd_automation::report::Status = serde_json::from_slice(&after_raw).unwrap();
    let expected_path = format!("/demo/acme-api/.herdr/automations/{}", sample.filename);
    let found = after
        .scripts
        .iter()
        .find(|s| s.path == expected_path)
        .unwrap();
    assert_eq!(
        found.state,
        sheprd_automation::report::ScriptState::AwaitingApproval
    );
}

#[test]
fn explicit_profiles_resolve_relative_paths_and_appear_in_profiles_list() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("demo-home");
    std::fs::create_dir_all(&home).unwrap();

    // Plain single-component name lands inside `home` as an absolute path.
    let named = resolve_explicit_profile(&home, PathBuf::from("my-demo")).unwrap();
    assert!(named.is_absolute());
    assert_eq!(named, home.join("my-demo"));

    // Relative path with separators resolves against cwd to an absolute path.
    let relative = resolve_explicit_profile(&home, PathBuf::from("./relative-demo")).unwrap();
    assert!(relative.is_absolute());

    // An external absolute profile registered in `home` is discovered by `profiles()`.
    let external_root = dir.path().join("external-profile");
    let external = Profile::new(external_root.clone());
    external.create().unwrap();
    std::fs::write(
        home.join("profiles.list"),
        format!("{}\n", external_root.display()),
    )
    .unwrap();
    let listed = profiles(&home);
    assert!(
        listed.iter().any(|p| p.root() == external_root),
        "external profile must be discovered by demo::profiles()"
    );
}
