//! OS-level filesystem sandboxing, strict environment allowlisting, cross-platform
//! process-tree teardown (Unix process groups + Windows Job Objects), and
//! deadline-bounded pipe writes for bot ACP/CLI turns.

use super::{Error, Result};
use std::{
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    process::{ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

const MAX_STAGED_AUTH_BYTES: u64 = 256 * 1024;

/// Safe non-secret environment variables propagated into isolated bot turns.
const SAFE_ENV_VARS: &[&str] = &[
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "SYSTEMROOT",
    "COMSPEC",
    "WINDIR",
];

/// Non-secret user toolchain and package directories where CLI agents are
/// commonly installed (npm/pnpm/bun/volta/nvm/fnm/uv/pipx/cargo/mise/asdf).
/// Explicitly excludes credential and user-data directories (`.config`, `.ssh`,
/// `.gnupg`, `.aws`, `.local/state`, `.local/share/opencode`, `.claude`,
/// `.codex`, `.gemini`, `Documents`, `Desktop`, etc.).
const SAFE_HOME_TOOLCHAIN_DIRS: &[&str] = &[
    ".local/bin",
    ".local/lib",
    ".local/pipx",
    ".local/share/uv",
    ".local/share/mise",
    ".local/share/fnm",
    ".local/share/pnpm",
    ".local/share/claude/versions",
    ".npm-global",
    ".npm/_npx",
    ".bun/bin",
    ".bun/install",
    ".volta/bin",
    ".volta/tools",
    ".asdf/shims",
    ".asdf/installs",
    ".nvm/versions",
    ".cargo/bin",
    ".opencode/bin",
    ".pyenv/shims",
    ".pyenv/versions",
    "Library/Application Support/fnm",
    "Library/pnpm",
];

/// Home-relative prefixes that must never be exposed via script-argument or
/// toolchain read-only allowlists.
const SENSITIVE_HOME_PREFIXES: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".aws",
    ".kube",
    ".docker",
    ".config/sheprd",
    ".herdr",
    ".local/state",
    ".local/share/opencode",
    ".claude",
    ".codex",
    ".gemini",
    ".copilot",
    ".kimi",
    ".kimi-code",
    ".muse",
    ".pi",
    ".netrc",
    ".npmrc",
    ".git-credentials",
    "Library/Keychains",
];

/// System paths that must never be exposed via script-argument allowlists.
const SENSITIVE_SYSTEM_PREFIXES: &[&str] = &[
    "/etc/passwd",
    "/etc/shadow",
    "/etc/master.passwd",
    "/etc/ssh",
    "/private/etc/passwd",
    "/private/etc/master.passwd",
    "/private/etc/ssh",
    "/Library/Keychains",
];

/// Fresh isolated per-turn directories (working directory, fake HOME, fake TMPDIR).
pub(super) struct TurnSandbox {
    _root: tempfile::TempDir,
    pub(super) cwd: PathBuf,
    pub(super) home: PathBuf,
    pub(super) tmp: PathBuf,
    pub(super) root_canon: PathBuf,
}

impl TurnSandbox {
    pub(super) fn create() -> Result<Self> {
        let root = tempfile::Builder::new()
            .prefix("sheprd-bot-acp-")
            .tempdir()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(root.path(), fs::Permissions::from_mode(0o700))?;
        }
        let root_canon = fs::canonicalize(root.path()).unwrap_or_else(|_| root.path().to_owned());
        let cwd = root_canon.join("work");
        let home = root_canon.join("home");
        let tmp = root_canon.join("tmp");
        for dir in [&cwd, &home, &tmp] {
            fs::create_dir_all(dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
            }
        }
        Ok(Self {
            _root: root,
            cwd,
            home,
            tmp,
            root_canon,
        })
    }

    /// Copies a single non-empty host credential file into `rel_dst` inside
    /// this turn's ephemeral `HOME` (wiped automatically on drop).
    pub(super) fn stage_auth_file(&self, src: &Path, rel_dst: &Path) -> Result<bool> {
        let Ok(meta) = fs::metadata(src) else {
            return Ok(false);
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_STAGED_AUTH_BYTES {
            return Ok(false);
        }
        let dst = self.home.join(rel_dst);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
            }
        }
        let bytes = fs::read(src)?;
        fs::write(&dst, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dst, fs::Permissions::from_mode(0o600))?;
        }
        Ok(true)
    }
}

/// Whether this host can enforce an OS-level filesystem sandbox around an ACP
/// or CLI agent turn that does not disable built-in tools.
#[cfg(all(test, unix))]
pub(super) fn os_sandbox_available(path: Option<&OsStr>) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = path;
        Path::new(SANDBOX_EXEC).is_file()
    }
    #[cfg(target_os = "linux")]
    {
        let Some(bwrap) = sheprd_client::agent_manage::find_program("bwrap", path) else {
            return false;
        };
        sheprd_client::new_command(bwrap)
            .args(["--ro-bind", "/", "/", "--", "/bin/true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = path;
        false
    }
}

/// Network isolation applied inside the OS sandbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NetworkPolicy {
    /// Child may only connect to `127.0.0.1:<port>` (the host-side AuthProxy).
    /// Blocks cloud metadata (`169.254.169.254`), other loopback services
    /// (e.g. Ollama `127.0.0.1:11434`), LAN, internet, UDP/DNS, and Unix sockets.
    LoopbackPortOnly(#[cfg_attr(not(target_os = "macos"), allow(dead_code))] u16),
    /// Child has no network access at all (used in Unix sandbox tests).
    #[cfg(all(test, unix))]
    DenyAll,
    /// Outbound network allowed (used for owner-only staged OAuth turns,
    /// tool-disabled CLIs using OAuth, and owner-configured custom ACP commands).
    Unrestricted,
}

/// Read-only paths derived from the configured executable, safe user toolchain
/// directories, and (for custom ACP commands only) owner-configured script args.
#[derive(Default)]
pub(super) struct ExtraRoPaths {
    pub(super) files: Vec<PathBuf>,
    pub(super) dirs: Vec<PathBuf>,
}

/// Builds a sandboxed `Command` with a cleared, allowlisted environment.
///
/// - `safe_env` must contain ONLY non-secret entries (such as [`super::proxy::AuthProxy`]
///   one-turn dummy tokens + loopback URLs, or paths inside `sandbox.home`).
/// - `allow_script_args` should be `true` ONLY for owner-configured custom ACP
///   commands so script arguments like `/opt/company-bot/agent.py` can be read.
/// - `strict_network` fails closed with [`Error::Sandbox`] if the host OS
///   sandbox cannot enforce `network` (for example, guest turns on tool-capable
///   ACP agents on Linux where `bwrap --unshare-net` cannot bridge host loopback).
/// - When `tools_disabled` is `false`, an OS-level filesystem sandbox is
///   mandatory; if unavailable on the host, this fails closed with [`Error::Sandbox`].
#[allow(clippy::too_many_arguments)]
pub(super) fn build_command(
    program: &OsStr,
    args: &[OsString],
    sandbox: &TurnSandbox,
    extra_rw: &[&Path],
    path: &OsStr,
    safe_env: &[(String, String)],
    tools_disabled: bool,
    allow_script_args: bool,
    network: NetworkPolicy,
    strict_network: bool,
    stdout_piped: bool,
) -> Result<Command> {
    let real_home = sheprd_client::local_path::home_dir();
    let mut rw_dirs = vec![sandbox.root_canon.clone()];
    for dir in extra_rw {
        rw_dirs.push(fs::canonicalize(dir).unwrap_or_else(|_| (*dir).to_owned()));
    }
    let extra_ro = collect_extra_ro_paths(
        program,
        args,
        real_home.as_deref(),
        &rw_dirs,
        allow_script_args,
    );

    let mut cmd = wrap_os_sandbox(
        program,
        args,
        &sandbox.cwd,
        &rw_dirs,
        &extra_ro,
        real_home.as_deref(),
        path,
        tools_disabled,
        network,
        strict_network,
    )?;

    apply_clean_env(&mut cmd, sandbox, path, safe_env);
    cmd.current_dir(&sandbox.cwd)
        .stdin(Stdio::piped())
        .stdout(if stdout_piped {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::null());
    Ok(cmd)
}

#[cfg(all(test, unix))]
pub(super) fn build_unsandboxed_test_command(
    program: &OsStr,
    args: &[OsString],
    sandbox: &TurnSandbox,
    path: &OsStr,
) -> Command {
    let mut cmd = sheprd_client::new_command(program);
    cmd.args(args);
    apply_clean_env(&mut cmd, sandbox, path, &[]);
    cmd.current_dir(&sandbox.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd
}

pub(super) fn collect_extra_ro_paths(
    program: &OsStr,
    args: &[OsString],
    real_home: Option<&Path>,
    rw_dirs: &[PathBuf],
    allow_script_args: bool,
) -> ExtraRoPaths {
    let mut out = ExtraRoPaths::default();
    let home_canon = real_home.map(|h| fs::canonicalize(h).unwrap_or_else(|_| h.to_owned()));

    if let Some(home) = real_home {
        for rel in SAFE_HOME_TOOLCHAIN_DIRS {
            let candidate = home.join(rel);
            if candidate.is_dir()
                && !is_sensitive_path(&candidate, real_home, home_canon.as_deref())
            {
                push_unique(&mut out.dirs, candidate.clone());
                if let Ok(canon) = fs::canonicalize(&candidate)
                    && !is_sensitive_path(&canon, real_home, home_canon.as_deref())
                {
                    push_unique(&mut out.dirs, canon);
                }
            }
        }
    }

    let mut record_file = |path: &Path| {
        if !path.is_absolute() || is_sensitive_path(path, real_home, home_canon.as_deref()) {
            return;
        }
        let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        if is_sensitive_path(&canon, real_home, home_canon.as_deref()) {
            return;
        }
        if rw_dirs.iter().any(|rw| canon.starts_with(rw)) {
            return;
        }
        push_unique(&mut out.files, path.to_owned());
        push_unique(&mut out.files, canon.clone());
        if let Some(app_dir) = dedicated_app_dir(&canon)
            && !is_sensitive_path(&app_dir, real_home, home_canon.as_deref())
        {
            push_unique(&mut out.dirs, app_dir);
        }
    };

    record_file(Path::new(program));
    if allow_script_args {
        for arg in args {
            let text = arg.to_string_lossy();
            if text.starts_with('-') {
                continue;
            }
            let p = Path::new(arg);
            if p.is_absolute() && p.is_file() {
                record_file(p);
            }
        }
    }

    out
}

/// Returns a dedicated third-party application directory (`/opt/<app>` or
/// `/Applications/<App>.app`) containing `file`, so custom ACP scripts like
/// `/opt/company-bot/agent.py` can import sibling modules without ever opening
/// `/tmp`, `/var/folders`, `$HOME`, `/Users`, `/etc`, or `/opt` itself.
fn dedicated_app_dir(file: &Path) -> Option<PathBuf> {
    let mut comps = file.components();
    if !matches!(comps.next(), Some(Component::RootDir)) {
        return None;
    }
    let first = comps.next()?.as_os_str().to_str()?;
    let second = comps.next()?.as_os_str();
    // Require at least one component below `/opt/<app>` or `/Applications/<App>.app`.
    comps.next()?;
    match first {
        "opt" => Some(Path::new("/opt").join(second)),
        "Applications" => {
            let name = second.to_str()?;
            name.ends_with(".app")
                .then(|| Path::new("/Applications").join(second))
        }
        _ => None,
    }
}

pub(super) fn is_sensitive_path(
    path: &Path,
    real_home: Option<&Path>,
    home_canon: Option<&Path>,
) -> bool {
    if SENSITIVE_SYSTEM_PREFIXES
        .iter()
        .any(|prefix| path.starts_with(prefix))
    {
        return true;
    }
    for home in [real_home, home_canon].into_iter().flatten() {
        if SENSITIVE_HOME_PREFIXES
            .iter()
            .any(|rel| path.starts_with(home.join(rel)))
        {
            return true;
        }
    }
    false
}

fn push_unique(list: &mut Vec<PathBuf>, item: PathBuf) {
    if !list.iter().any(|existing| existing == &item) {
        list.push(item);
    }
}

fn apply_clean_env(
    cmd: &mut Command,
    sandbox: &TurnSandbox,
    path: &OsStr,
    safe_env: &[(String, String)],
) {
    cmd.env_clear();
    cmd.env("PATH", path)
        .env("HOME", &sandbox.home)
        .env("TMPDIR", &sandbox.tmp)
        .env("TEMP", &sandbox.tmp)
        .env("TMP", &sandbox.tmp)
        .env("NO_COLOR", "1")
        .env("CLICOLOR", "0")
        .env("TERM", "dumb");
    for name in SAFE_ENV_VARS {
        if let Some(val) = std::env::var_os(name) {
            cmd.env(name, val);
        }
    }
    for (k, v) in safe_env {
        cmd.env(k, v);
    }
}

#[cfg(target_os = "macos")]
#[allow(clippy::too_many_arguments)]
fn wrap_os_sandbox(
    program: &OsStr,
    args: &[OsString],
    _cwd: &Path,
    rw_dirs: &[PathBuf],
    extra_ro: &ExtraRoPaths,
    real_home: Option<&Path>,
    _path: &OsStr,
    tools_disabled: bool,
    network: NetworkPolicy,
    strict_network: bool,
) -> Result<Command> {
    if !Path::new(SANDBOX_EXEC).is_file() {
        if tools_disabled && !strict_network {
            let mut cmd = sheprd_client::new_command(program);
            cmd.args(args);
            return Ok(cmd);
        }
        return Err(Error::Sandbox);
    }
    let profile = macos_sbpl_profile(rw_dirs, extra_ro, real_home, network);
    let mut cmd = sheprd_client::new_command(SANDBOX_EXEC);
    cmd.arg("-p").arg(profile).arg(program).args(args);
    Ok(cmd)
}

#[cfg(target_os = "macos")]
fn sbpl_escape(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
}

/// Emits `(allow file-read-metadata (literal ...))` for ancestor directories
/// under `/Users` or `real_home` so `stat`/`lstat`/`realpath` can traverse to
/// an allowed read-only path without ever allowing directory listings or reads
/// of `$HOME` or `/Users`.
#[cfg(target_os = "macos")]
fn allow_ancestor_metadata(p: &mut String, path: &Path, seen: &mut Vec<PathBuf>) {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        if dir == Path::new("/") {
            break;
        }
        if dir.starts_with("/Users") && !seen.iter().any(|s| s == dir) {
            seen.push(dir.to_owned());
            let esc = sbpl_escape(dir);
            p.push_str(&format!("(allow file-read-metadata (literal \"{esc}\"))\n"));
        }
        cur = dir.parent();
    }
}

#[cfg(target_os = "macos")]
fn macos_sbpl_profile(
    rw_dirs: &[PathBuf],
    extra_ro: &ExtraRoPaths,
    real_home: Option<&Path>,
    network: NetworkPolicy,
) -> String {
    // Default-deny all file reads and writes across the entire filesystem,
    // allowing only minimal system runtime/certificate paths, the fresh empty
    // per-turn temp directories, safe user toolchain directories, and the exact
    // configured executable/script files. For proxied turns, also deny all
    // network traffic except outbound connections to the exact AuthProxy port.
    let mut p = String::from(
        "(version 1)\n\
         (allow default)\n\
         (deny file-write*)\n\
         (deny file-read-data)\n\
         (deny file-read-metadata (subpath \"/Users\"))\n\
         (allow file-write* (literal \"/dev/null\"))\n\
         (allow file-read-data\n\
           (literal \"/\")\n\
           (subpath \"/System\")\n\
           (subpath \"/usr\")\n\
           (subpath \"/bin\")\n\
           (subpath \"/sbin\")\n\
           (subpath \"/dev\")\n\
           (subpath \"/Library/Apple\")\n\
           (subpath \"/Library/Developer/CommandLineTools\")\n\
           (subpath \"/Library/Frameworks\")\n\
           (subpath \"/Library/Preferences/Logging\")\n\
           (subpath \"/private/var/db/dyld\")\n\
           (subpath \"/private/var/db/timezone\")\n\
           (subpath \"/private/etc/ssl\")\n\
           (literal \"/private/etc/resolv.conf\")\n\
           (literal \"/private/etc/hosts\")\n\
           (literal \"/private/etc/localtime\")\n\
           (subpath \"/opt/homebrew\")\n\
           (subpath \"/usr/local\"))\n",
    );
    match network {
        NetworkPolicy::LoopbackPortOnly(port) => {
            p.push_str(&format!(
                "(deny network*)\n\
                 (allow network-outbound (remote ip \"localhost:{port}\"))\n"
            ));
        }
        #[cfg(test)]
        NetworkPolicy::DenyAll => {
            p.push_str("(deny network*)\n");
        }
        NetworkPolicy::Unrestricted => {}
    }
    if let Some(home) = real_home {
        let canon = fs::canonicalize(home).unwrap_or_else(|_| home.to_owned());
        p.push_str(&format!(
            "(deny file-read-metadata (subpath \"{}\"))\n",
            sbpl_escape(&canon)
        ));
    }
    for dir in rw_dirs {
        let esc = sbpl_escape(dir);
        p.push_str(&format!(
            "(allow file-read-data (subpath \"{esc}\"))\n\
             (allow file-read-metadata (subpath \"{esc}\"))\n\
             (allow file-write* (subpath \"{esc}\"))\n"
        ));
    }
    let mut seen_meta = Vec::new();
    for dir in &extra_ro.dirs {
        allow_ancestor_metadata(&mut p, dir, &mut seen_meta);
        let esc = sbpl_escape(dir);
        p.push_str(&format!(
            "(allow file-read-data (subpath \"{esc}\"))\n\
             (allow file-read-metadata (subpath \"{esc}\"))\n"
        ));
    }
    for file in &extra_ro.files {
        allow_ancestor_metadata(&mut p, file, &mut seen_meta);
        let esc = sbpl_escape(file);
        p.push_str(&format!(
            "(allow file-read-data (literal \"{esc}\"))\n\
             (allow file-read-metadata (literal \"{esc}\"))\n"
        ));
    }
    p
}

#[cfg(target_os = "linux")]
#[allow(clippy::too_many_arguments)]
fn wrap_os_sandbox(
    program: &OsStr,
    args: &[OsString],
    cwd: &Path,
    rw_dirs: &[PathBuf],
    extra_ro: &ExtraRoPaths,
    real_home: Option<&Path>,
    path: &OsStr,
    tools_disabled: bool,
    network: NetworkPolicy,
    strict_network: bool,
) -> Result<Command> {
    if strict_network && matches!(network, NetworkPolicy::LoopbackPortOnly(_)) {
        // `bwrap --unshare-net` isolates the child's network namespace from the
        // host's loopback `AuthProxy`, so Linux cannot enforce loopback-port-only
        // network isolation around a tool-capable guest agent without leaving
        // host metadata/loopback services reachable. Fail closed.
        return Err(Error::Sandbox);
    }
    let Some(bwrap) = sheprd_client::agent_manage::find_program("bwrap", Some(path)) else {
        if tools_disabled && !strict_network {
            let mut cmd = sheprd_client::new_command(program);
            cmd.args(args);
            return Ok(cmd);
        }
        return Err(Error::Sandbox);
    };
    let mut cmd = sheprd_client::new_command(bwrap);
    cmd.args([
        "--unshare-pid",
        "--die-with-parent",
        "--new-session",
        "--proc",
        "/proc",
        "--dev",
        "/dev",
        "--ro-bind",
        "/usr",
        "/usr",
    ]);
    #[cfg(test)]
    let deny_all = matches!(network, NetworkPolicy::DenyAll);
    #[cfg(not(test))]
    let deny_all = false;
    if deny_all {
        cmd.arg("--unshare-net");
    }
    for ro in [
        "/bin",
        "/sbin",
        "/lib",
        "/lib64",
        "/opt",
        "/etc/ssl",
        "/etc/ca-certificates",
        "/etc/hosts",
        "/etc/nsswitch.conf",
        "/etc/ld.so.cache",
        "/etc/ld.so.conf",
        "/etc/ld.so.conf.d",
        "/etc/localtime",
    ] {
        cmd.args(["--ro-bind-try", ro, ro]);
    }
    if !deny_all {
        cmd.args(["--ro-bind-try", "/etc/resolv.conf", "/etc/resolv.conf"]);
    }
    cmd.args(["--tmpfs", "/tmp"]);
    if let Some(home) = real_home {
        let canon = fs::canonicalize(home).unwrap_or_else(|_| home.to_owned());
        cmd.arg("--tmpfs").arg(&canon);
    }
    for dir in rw_dirs {
        cmd.arg("--bind").arg(dir).arg(dir);
    }
    let under_system = |p: &Path| {
        ["/usr", "/bin", "/sbin", "/lib", "/lib64", "/opt"]
            .iter()
            .any(|prefix| p.starts_with(prefix))
    };
    let under_rw = |p: &Path| rw_dirs.iter().any(|rw| p.starts_with(rw));
    for dir in &extra_ro.dirs {
        if !under_system(dir) && !under_rw(dir) {
            cmd.arg("--ro-bind-try").arg(dir).arg(dir);
        }
    }
    for file in &extra_ro.files {
        let under_ro_dir = extra_ro.dirs.iter().any(|d| file.starts_with(d));
        if !under_system(file) && !under_rw(file) && !under_ro_dir {
            cmd.arg("--ro-bind-try").arg(file).arg(file);
        }
    }
    cmd.arg("--chdir")
        .arg(cwd)
        .arg("--")
        .arg(program)
        .args(args);
    Ok(cmd)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
#[allow(clippy::too_many_arguments)]
fn wrap_os_sandbox(
    program: &OsStr,
    args: &[OsString],
    _cwd: &Path,
    _rw_dirs: &[PathBuf],
    _extra_ro: &ExtraRoPaths,
    _real_home: Option<&Path>,
    _path: &OsStr,
    tools_disabled: bool,
    _network: NetworkPolicy,
    strict_network: bool,
) -> Result<Command> {
    if !tools_disabled || strict_network {
        return Err(Error::Sandbox);
    }
    let mut cmd = sheprd_client::new_command(program);
    cmd.args(args);
    Ok(cmd)
}

/// Process-tree guard that terminates the child and every descendant on drop
/// or timeout: process group on Unix, Windows Job Object on Windows.
pub(super) struct ChildGuard {
    #[cfg(unix)]
    child: Option<std::process::Child>,
    #[cfg(windows)]
    child: Option<Box<dyn process_wrap::std::ChildWrapper>>,
    #[cfg(not(any(unix, windows)))]
    child: Option<std::process::Child>,
}

impl ChildGuard {
    #[cfg(unix)]
    pub(super) fn spawn(mut cmd: Command) -> Result<Self> {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
        let child = cmd.spawn().map_err(|_| Error::Model)?;
        Ok(Self { child: Some(child) })
    }

    #[cfg(windows)]
    pub(super) fn spawn(cmd: Command) -> Result<Self> {
        use process_wrap::std::{CommandWrap, CreationFlags, JobObject};
        let mut wrap = CommandWrap::from(cmd);
        wrap.wrap(CreationFlags(
            windows::Win32::System::Threading::CREATE_NO_WINDOW,
        ))
        .wrap(JobObject);
        let child = wrap.spawn().map_err(|_| Error::Model)?;
        Ok(Self { child: Some(child) })
    }

    #[cfg(not(any(unix, windows)))]
    pub(super) fn spawn(mut cmd: Command) -> Result<Self> {
        let child = cmd.spawn().map_err(|_| Error::Model)?;
        Ok(Self { child: Some(child) })
    }

    pub(super) fn take_stdin(&mut self) -> Option<ChildStdin> {
        #[cfg(windows)]
        {
            self.child.as_mut()?.stdin().take()
        }
        #[cfg(not(windows))]
        {
            self.child.as_mut()?.stdin.take()
        }
    }

    pub(super) fn take_stdout(&mut self) -> Option<ChildStdout> {
        #[cfg(windows)]
        {
            self.child.as_mut()?.stdout().take()
        }
        #[cfg(not(windows))]
        {
            self.child.as_mut()?.stdout.take()
        }
    }

    pub(super) fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        let Some(child) = self.child.as_mut() else {
            return Err(std::io::Error::other("child already reaped"));
        };
        #[cfg(windows)]
        {
            // Poll the underlying process handle directly; process-wrap's
            // JobObjectChild::try_wait consumes completion-port packets.
            child.inner_mut().try_wait()
        }
        #[cfg(not(windows))]
        {
            child.try_wait()
        }
    }

    pub(super) fn kill_now(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        #[cfg(unix)]
        {
            if let Ok(raw) = i32::try_from(child.id())
                && let Some(pid) = rustix::process::Pid::from_raw(raw)
            {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        #[cfg(windows)]
        {
            let _ = child.start_kill();
            let _ = child.inner_mut().wait();
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.kill_now();
    }
}

/// Writes `bytes` to `stdin` and closes it, aborting and killing `child` if
/// the pipe stalls past `deadline`.
pub(super) fn write_all_and_close(
    mut stdin: ChildStdin,
    bytes: Vec<u8>,
    deadline: Instant,
    child: &mut ChildGuard,
) -> Result<()> {
    let (tx, rx) = mpsc::sync_channel::<std::io::Result<()>>(1);
    thread::spawn(move || {
        let res = stdin.write_all(&bytes).and_then(|()| stdin.flush());
        drop(stdin);
        let _ = tx.send(res);
    });
    let remaining = deadline.saturating_duration_since(Instant::now());
    match rx.recv_timeout(remaining) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) | Err(RecvTimeoutError::Timeout) => {
            child.kill_now();
            Err(Error::Model)
        }
    }
}

type WriteRequest = (Vec<u8>, mpsc::SyncSender<std::io::Result<()>>);

/// Asynchronous line writer for ACP JSON-RPC messages whose writes obey the
/// turn's shared wall-clock deadline instead of blocking indefinitely when an
/// agent stops reading stdin.
pub(super) struct DeadlineWriter {
    tx: Option<mpsc::SyncSender<WriteRequest>>,
}

impl DeadlineWriter {
    pub(super) fn new(mut stdin: ChildStdin) -> Self {
        let (tx, rx) = mpsc::sync_channel::<WriteRequest>(1);
        thread::spawn(move || {
            while let Ok((bytes, ack)) = rx.recv() {
                let res = stdin.write_all(&bytes).and_then(|()| stdin.flush());
                let failed = res.is_err();
                let _ = ack.send(res);
                if failed {
                    break;
                }
            }
            drop(stdin);
        });
        Self { tx: Some(tx) }
    }

    pub(super) fn write_line(
        &self,
        mut bytes: Vec<u8>,
        deadline: Instant,
        child: &mut ChildGuard,
    ) -> Result<()> {
        bytes.push(b'\n');
        let Some(tx) = &self.tx else {
            return Err(Error::Model);
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            child.kill_now();
            return Err(Error::Model);
        }
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if tx.send((bytes, ack_tx)).is_err() {
            child.kill_now();
            return Err(Error::Model);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        match ack_rx.recv_timeout(remaining) {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) | Err(RecvTimeoutError::Timeout) => {
                child.kill_now();
                Err(Error::Model)
            }
        }
    }

    pub(super) fn close(&mut self) {
        self.tx = None;
    }
}

pub(super) fn wait_until(child: &mut ChildGuard, deadline: Instant) -> Result<ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    child.kill_now();
                    return Err(Error::Model);
                }
                thread::sleep(Duration::from_millis(25));
            }
            Err(_) => {
                child.kill_now();
                return Err(Error::Model);
            }
        }
    }
}
