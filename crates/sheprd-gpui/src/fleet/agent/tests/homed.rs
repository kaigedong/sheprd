//! The install script's systemd-homed guard, run for real under `sh`:
//! the signals decide whether linger is left off or enabled, the marker
//! the agent's status reports follows the same decision, and a homed
//! account hears why on stderr. These tests cover the script's systemd
//! path, so the direct runs are Linux-only: on Darwin the script
//! installs a launchd agent instead. The guard's commands are stubbed,
//! and the script's user is a name no machine has a linger record or a
//! homed record for, so the guard's real-file checks stay inert whatever
//! the test machine's own accounts look like — CI runners keep linger
//! enabled, for one. The linger step, which reads the real
//! `/var/lib/systemd/linger`, runs under a user namespace with a private
//! one, and skips where the machine would not allow that.

use super::*;

/// A fake home with the script's commands stubbed on `PATH`, and what one
/// run of the script left behind. The `dir` keeps the home alive for the
/// assertions.
#[cfg(target_os = "linux")]
struct Installed {
    /// The fake home the script ran in.
    home: std::path::PathBuf,
    /// What `loginctl` was asked to do, one call per line.
    log: String,
    /// What the script printed on stderr.
    stderr: String,
    /// Keeps the fake home alive.
    _dir: tempfile::TempDir,
}

/// Runs the service script under `sh` in a fresh home: `loginctl` logs
/// what it is asked to do, `systemctl` stays silent, `userdbctl` answers
/// homed (`Some(true)`), not homed (`Some(false)`), or is not installed
/// at all (`None`), and the agent answers `listening` at once, so the
/// script's wait loop ends without sleeping. `envs` are added to the
/// cleared environment; `stale_marker` leaves a homed marker from an
/// earlier run behind, which a not-homed account must not keep.
#[cfg(target_os = "linux")]
fn install(
    script: &str,
    homed: Option<bool>,
    envs: &[(&str, &str)],
    stale_marker: bool,
) -> Installed {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(home.join(".local/bin")).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    let executable = |path: &Path, body: &str| {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    // The agent answers "listening" at once: the script's wait loop ends
    // without sleeping, and its final status read has something to print.
    executable(
        &home.join(".local/bin").join(PROGRAM),
        "echo '{\"state\": \"listening\"}'",
    );
    let log = dir.path().join("loginctl.log");
    executable(&bin.join("systemctl"), "exit 0");
    executable(
        &bin.join("loginctl"),
        &format!("echo \"$@\" >> \"{}\"", log.display()),
    );
    // The script's user is the account being shared, and it asks `id` who
    // that is: give it a name no machine has a linger record or a homed
    // record for, so the guard's real-file checks stay inert whatever the
    // test machine's own accounts look like — CI runners keep linger
    // enabled, for one. The script only ever asks `id -un`.
    executable(&bin.join("id"), "echo sheprd-homed-test");
    if let Some(homed) = homed {
        executable(
            &bin.join("userdbctl"),
            &format!("exit {}", if homed { 0 } else { 1 }),
        );
    }
    if stale_marker {
        let state = home.join(".local/state").join(PROGRAM);
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(state.join(HOMED), "").unwrap();
    }
    let mut command = std::process::Command::new("sh");
    command
        .args(["-c", script])
        .env_clear()
        .env("HOME", &home)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .stdin(std::process::Stdio::null());
    for (key, value) in envs {
        command.env(key, value);
    }
    #[allow(clippy::disallowed_methods)] // A local `sh`, in a test.
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "the script failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Installed {
        log: std::fs::read_to_string(&log).unwrap_or_default(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        home,
        _dir: dir,
    }
}

/// The marker the agent's status reports as `homed`, under the state
/// directory every SSH command of the account uses.
fn marker(home: &Path) -> std::path::PathBuf {
    home.join(".local/state").join(PROGRAM).join(HOMED)
}

#[test]
#[cfg(target_os = "linux")]
fn a_homed_account_is_not_lingered_and_is_told_why() {
    let script = service_script(&[public("https://fra1.relay.sheprd.org")]);
    // userdbctl asks homed itself whose record the account provides: a
    // yes means a systemd-homed home, which stays encrypted until its
    // owner logs in, so linger is left off whatever else happens
    // (systemd/systemd#34151).
    let installed = install(&script, Some(true), &[], false);
    assert!(
        !installed.log.contains("enable-linger"),
        "a homed account must not be lingered: {}",
        installed.log
    );
    assert!(
        marker(&installed.home).exists(),
        "the script records the homed account for the agent's status"
    );
    assert!(
        installed.stderr.contains("systemd/systemd#34151"),
        "the warning names the systemd issue: {}",
        installed.stderr
    );
}

#[test]
#[cfg(target_os = "linux")]
fn the_session_marker_alone_spares_a_homed_account() {
    // Where userdbctl is not installed, pam_systemd_home's session
    // marker answers on its own.
    let script = service_script(&[public("https://fra1.relay.sheprd.org")]);
    let installed = install(&script, None, &[("SYSTEMD_HOME", "1")], false);
    assert!(
        !installed.log.contains("enable-linger"),
        "a homed account must not be lingered: {}",
        installed.log
    );
    assert!(
        marker(&installed.home).exists(),
        "the script records the homed account for the agent's status"
    );
    assert!(
        installed.stderr.contains("systemd/systemd#34151"),
        "the warning names the systemd issue: {}",
        installed.stderr
    );
}

#[test]
#[cfg(target_os = "linux")]
fn an_account_that_is_not_homed_is_lingered_and_leaves_no_marker() {
    // No signal says homed: the account keeps its linger, and a marker an
    // earlier run left does not survive — the agent's status must not
    // claim a home that is not systemd-homed.
    let script = service_script(&[public("https://fra1.relay.sheprd.org")]);
    let installed = install(&script, Some(false), &[], true);
    assert!(
        installed.log.contains("enable-linger"),
        "a not-homed account keeps its linger: {}",
        installed.log
    );
    assert!(
        !marker(&installed.home).exists(),
        "a not-homed account leaves no homed marker behind"
    );
    assert!(
        !installed.stderr.contains("systemd-homed"),
        "no homed warning for a not-homed account: {}",
        installed.stderr
    );
}

/// Runs the service script inside a user namespace with a private
/// `/var/lib/systemd`, where the guard's linger check reads a file this
/// test controls: with `loginctl_removes`, the `loginctl` stub removes
/// the linger file on `disable-linger` (a disable that took); without it,
/// the stub leaves it (a disable that failed). The script runs as the
/// mapped root, so the guard's user is `root`. Returns the exit code, the
/// script's stderr, and the sandbox, or `None` when this machine would
/// not let the test create a user namespace or has no `/var/lib/systemd`
/// to mount a private one over; the test then says so and skips.
fn install_in_namespace(
    loginctl_removes: bool,
) -> Option<(Option<i32>, String, tempfile::TempDir)> {
    use std::os::unix::fs::PermissionsExt as _;
    if !Path::new("/var/lib/systemd").is_dir() {
        eprintln!("homed: skipping: no /var/lib/systemd to mount a private one over");
        return None;
    }
    let probe = std::process::Command::new("unshare")
        .args(["--map-root-user", "--mount", "--", "true"])
        .env("PATH", "/usr/bin:/bin")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok()?;
    if !probe.success() {
        eprintln!("homed: skipping: no unprivileged user namespaces here");
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(home.join(".local/bin")).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    let executable = |path: &Path, body: &str| {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    // The agent answers "listening" at once: the script's wait loop ends
    // without sleeping, and its final status read has something to print.
    executable(
        &home.join(".local/bin").join(PROGRAM),
        "echo '{\"state\": \"listening\"}'",
    );
    executable(&bin.join("systemctl"), "exit 0");
    executable(&bin.join("userdbctl"), "exit 0");
    let log = dir.path().join("loginctl.log");
    let disable = if loginctl_removes {
        "if [ \"$1\" = disable-linger ]; then rm -f /var/lib/systemd/linger/root; fi\n"
    } else {
        ""
    };
    executable(
        &bin.join("loginctl"),
        &format!("{disable}echo \"$@\" >> \"{}\"", log.display()),
    );
    let script = dir.path().join("install.sh");
    std::fs::write(
        &script,
        service_script(&[public("https://fra1.relay.sheprd.org")]),
    )
    .unwrap();
    // The sandbox: a private /var/lib/systemd with a linger already
    // enabled for the mapped root, then the script with the stubs on
    // `PATH` and nothing else in its environment.
    let inner = format!(
        "mount -t tmpfs tmpfs /var/lib/systemd \
         && mkdir -p /var/lib/systemd/linger \
         && touch /var/lib/systemd/linger/root \
         && exec env -i HOME={} PATH={}:/usr/bin:/bin sh {}",
        home.display(),
        bin.display(),
        script.display(),
    );
    #[allow(clippy::disallowed_methods)] // A local `unshare`, in a test.
    let output = std::process::Command::new("unshare")
        .args(["--map-root-user", "--mount", "--", "sh", "-c", &inner])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    Some((
        output.status.code(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
        dir,
    ))
}

#[test]
fn a_linger_that_cannot_be_turned_off_fails_the_share() {
    // A homed account with a linger already enabled: the disable must
    // take, or the share fails with the reason rather than claiming the
    // agent stops at logout while a lingering manager still boots it
    // without its home.
    let (code, stderr, _dir) = match install_in_namespace(false) {
        Some(ran) => ran,
        None => return, // The machine would not run it; the test said so.
    };
    assert_eq!(code, Some(7), "the share fails: {stderr}");
    assert!(
        stderr.contains("could not be turned off"),
        "the failure says why: {stderr}"
    );
    assert!(
        stderr.contains("systemd/systemd#34151"),
        "the failure names the systemd issue: {stderr}"
    );
}

#[test]
fn a_linger_that_is_turned_off_lets_the_share_continue() {
    // The disable took: the share finishes, the account is recorded as
    // homed, and no linger is turned on for it.
    let (code, stderr, dir) = match install_in_namespace(true) {
        Some(ran) => ran,
        None => return, // The machine would not run it; the test said so.
    };
    assert_eq!(code, Some(0), "the share continues: {stderr}");
    assert!(
        marker(&dir.path().join("home")).exists(),
        "the account is recorded as homed"
    );
    let log = std::fs::read_to_string(dir.path().join("loginctl.log")).unwrap_or_default();
    assert!(
        !log.contains("enable-linger"),
        "no linger is turned on for a homed account: {log}"
    );
}
