//! A demo's profile: the folder that is its home, settings, and state, the
//! environment the demo app runs in, and starting, finding, and stopping
//! the app that runs in one.

use super::Error;
use sheprd_control_protocol::{
    protocol::{Call, Caller, Request, Response, app::AppOp},
    socket,
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Set only in the demo app: its profile folder.
pub(super) const VARIABLE: &str = "SHEPRD_DEMO_PROFILE";
/// Where profiles go instead of the state directory, for tests.
pub(super) const HOME_VARIABLE: &str = "SHEPRD_DEMO_HOME";
/// The longest Unix socket path the system takes, less its terminator.
const MAX_SOCKET_PATH: usize = 103;
/// What follows the demo home in its longest socket path: a profile's name
/// and a chat's socket (`<profile>/state/herdr/acp/<32 digits>.sock`).
const LONGEST_SOCKET: usize = "/18f3a2b4c5d-1a2b3/state/herdr/acp/".len() + 32 + ".sock".len();
/// Variables the demo app keeps from the launcher's environment: the
/// language and log level, and what a Linux desktop needs to show a window
/// and notifications. No token, socket, or path of the person's.
pub(super) const KEPT: [&str; 10] = [
    "LANG",
    "LC_ALL",
    "RUST_LOG",
    "DISPLAY",
    "XAUTHORITY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XDG_SESSION_TYPE",
    "XDG_CURRENT_DESKTOP",
    "DBUS_SESSION_BUS_ADDRESS",
];
/// A profile no app answers for is removed once it is this old, so one
/// whose app is still starting is left alone.
const STALE: Duration = Duration::from_secs(120);

/// One demo's folder and everything in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    root: PathBuf,
}

impl Profile {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn journal(&self) -> PathBuf {
        self.root.join("journal.jsonl")
    }

    pub(super) fn projects(&self) -> PathBuf {
        self.root.join("projects")
    }

    fn config_home(&self) -> PathBuf {
        self.root.join("config")
    }

    pub(super) fn core_socket(&self) -> PathBuf {
        self.root.join("core.sock")
    }

    /// The demo app's state folder, as `local_path::state_dir` finds it
    /// from the `XDG_STATE_HOME` [`Self::environment`] sets.
    fn state_dir(&self) -> PathBuf {
        self.root.join("state").join("herdr").join("gpui")
    }

    /// The demo app's whole environment, besides [`KEPT`].
    pub(super) fn environment(&self) -> Vec<(&'static str, OsString)> {
        let path = |name: &str| self.root.join(name).into_os_string();
        let absent = path("herdr-absent.sock");
        vec![
            (VARIABLE, self.root.clone().into_os_string()),
            ("HOME", path("home")),
            ("XDG_CONFIG_HOME", self.config_home().into_os_string()),
            ("XDG_STATE_HOME", path("state")),
            ("XDG_DATA_HOME", path("data")),
            ("XDG_CACHE_HOME", path("cache")),
            ("TMPDIR", path("tmp")),
            ("HC_SOCKET", self.core_socket().into_os_string()),
            ("HC_SESSION", "demo".into()),
            ("HERDR_SOCKET_PATH", absent.clone()),
            ("HERDR_CLIENT_SOCKET_PATH", absent),
            (
                "HERDR_CONFIG_PATH",
                self.config_home()
                    .join("herdr")
                    .join("config.toml")
                    .into_os_string(),
            ),
            ("PATH", "/usr/bin:/bin".into()),
            ("SHELL", "/bin/sh".into()),
        ]
    }

    /// The preset the demo was started with; the team when none is saved.
    pub(crate) fn preset(&self) -> sheprd_demo::Preset {
        self.options().preset
    }

    /// Full launch options saved in `options.json`, falling back to `preset`.
    pub(crate) fn options(&self) -> sheprd_demo::LaunchOptions {
        if let Ok(text) = std::fs::read_to_string(self.root.join("options.json"))
            && let Ok(options) = serde_json::from_str::<sheprd_demo::LaunchOptions>(&text)
        {
            return options;
        }
        let preset = std::fs::read_to_string(self.root.join("preset"))
            .ok()
            .and_then(|name| sheprd_demo::Preset::parse(name.trim()))
            .unwrap_or_default();
        sheprd_demo::LaunchOptions {
            preset,
            ..sheprd_demo::LaunchOptions::default()
        }
    }

    /// Sends a `demo` control request (`tick`, `set`, `stats`) to the running
    /// demo app in this profile over its own control socket. Blocking.
    pub(crate) fn call_demo(
        &self,
        op: sheprd_control_protocol::protocol::demo::DemoOp,
    ) -> Result<sheprd_control_protocol::protocol::demo::Reply, Error> {
        let path = socket::address(&self.state_dir()).map_err(Error::Quit)?;
        let request = Request::Demo(Call {
            caller: Caller::default(),
            op,
        });
        match socket::call(&path, &request).map_err(Error::Quit)? {
            Response::Demo { reply } => Ok(reply),
            _ => Err(Error::NotRunning),
        }
    }

    /// Makes the folders and the settings a demo opens with: herdr-core for
    /// every terminal.
    pub(super) fn create(&self) -> Result<(), Error> {
        for name in ["home", "state", "data", "cache", "tmp", "projects"] {
            std::fs::create_dir_all(self.root.join(name))?;
        }
        let config = self
            .config_home()
            .join(sheprd_client::local_path::CONFIG_DIR_NAME);
        std::fs::create_dir_all(&config)?;
        std::fs::write(
            config.join("config-gpui.toml"),
            "terminal_backend = \"herdr-core\"\n",
        )?;
        Ok(())
    }

    /// Whether a demo app answers in this profile. Blocking: a local
    /// connect, answered or refused at once.
    pub(crate) fn running(&self) -> bool {
        socket::address(&self.state_dir())
            .is_ok_and(|path| sheprd_client::Stream::connect(&path).is_ok())
    }

    /// Waits up to `timeout` for the demo app in this profile to stop answering
    /// on its control socket (for example after `AppOp::Quit`, which replies
    /// before its brief shutdown delay). Blocking.
    pub(crate) fn wait_until_stopped(&self, timeout: Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        while self.running() {
            if std::time::Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        true
    }

    /// Asks the demo app in this profile to quit, as `sheprd app quit`
    /// would ask it from inside. Blocking.
    pub(crate) fn quit(&self) -> Result<(), Error> {
        let path = socket::address(&self.state_dir()).map_err(Error::Quit)?;
        let request = Request::App(Call {
            caller: Caller::default(),
            op: AppOp::Quit,
        });
        match socket::call(&path, &request).map_err(Error::Quit)? {
            Response::Done { .. } => Ok(()),
            _ => Err(Error::NotRunning),
        }
    }

    /// The demo app's process ID, as it wrote it on starting.
    pub(crate) fn pid(&self) -> Option<u32> {
        std::fs::read_to_string(self.root.join("pid"))
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    /// How many entries the journal holds so far.
    pub(crate) fn journal_entries(&self) -> usize {
        std::fs::read(self.journal()).map_or(0, |bytes| {
            bytes.iter().filter(|byte| **byte == b'\n').count()
        })
    }
}

/// `preferred` when every demo socket fits under it, else a folder in
/// `/tmp` of this user's alone, as SSH keeps its control sockets.
#[cfg(unix)]
pub(super) fn home_in(preferred: PathBuf) -> Result<PathBuf, Error> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    if preferred.as_os_str().len() + LONGEST_SOCKET <= MAX_SOCKET_PATH {
        return Ok(preferred);
    }
    let uid = rustix::process::getuid().as_raw();
    let dir = PathBuf::from(format!("/tmp/sheprd-demo-{uid}"));
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    // Anyone may make a name in `/tmp` first: a link or another user's
    // folder is refused rather than used.
    let metadata = std::fs::symlink_metadata(&dir)?;
    if !metadata.is_dir() || metadata.uid() != uid {
        return Err(Error::Profile(dir));
    }
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

#[cfg(not(unix))]
pub(super) fn home_in(preferred: PathBuf) -> Result<PathBuf, Error> {
    Ok(preferred)
}

const REGISTRY_FILE: &str = "profiles.list";

/// Resolves an explicit `--profile` argument to an absolute path:
/// - absolute paths are kept as-is
/// - a plain single-component name (e.g. `my-demo`) is placed under `home`
/// - a relative path with separators (e.g. `./demo` or `sub/demo`) is resolved
///   against the current working directory.
pub(crate) fn resolve_explicit_profile(home: &Path, dir: PathBuf) -> Result<PathBuf, Error> {
    let resolved = if dir.is_absolute() {
        dir
    } else if dir.components().count() == 1
        && matches!(
            dir.components().next(),
            Some(std::path::Component::Normal(_))
        )
    {
        if home.is_absolute() {
            home.join(dir)
        } else {
            std::env::current_dir()?.join(home).join(dir)
        }
    } else {
        std::env::current_dir()?.join(dir)
    };
    Ok(normalize_path(&resolved))
}

fn normalize_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn registered_profiles(home: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(home.join(REGISTRY_FILE)) else {
        return Vec::new();
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .collect()
}

fn register_profile(home: &Path, root: &Path) -> Result<(), Error> {
    if root.parent() == Some(home) {
        return Ok(());
    }
    std::fs::create_dir_all(home)?;
    let mut paths = registered_profiles(home);
    if !paths.iter().any(|p| p == root) {
        paths.push(root.to_owned());
        write_registry(home, &paths)?;
    }
    Ok(())
}

fn write_registry(home: &Path, paths: &[PathBuf]) -> Result<(), Error> {
    let mut body = String::new();
    for path in paths {
        body.push_str(&path.to_string_lossy());
        body.push('\n');
    }
    std::fs::write(home.join(REGISTRY_FILE), body)?;
    Ok(())
}

/// Every profile under `home` plus any registered explicit `--profile`
/// directories, newest first.
pub(crate) fn profiles(home: &Path) -> Vec<Profile> {
    let mut seen = std::collections::HashSet::new();
    let mut found: Vec<(SystemTime, Profile)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(home) {
        for entry in entries.filter_map(Result::ok) {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            let profile = Profile::new(path.clone());
            if profile.projects().is_dir() && seen.insert(path) {
                let made = entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                found.push((made, profile));
            }
        }
    }
    for path in registered_profiles(home) {
        let profile = Profile::new(path.clone());
        if profile.projects().is_dir() && seen.insert(path.clone()) {
            let made = std::fs::metadata(&path)
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            found.push((made, profile));
        }
    }
    found.sort_by_key(|(made, _)| std::cmp::Reverse(*made));
    found.into_iter().map(|(_, profile)| profile).collect()
}

/// Removes the profiles under `home` no app answers for and that are older
/// than [`STALE`]. Only folders directly under `home` are deleted; stale
/// missing entries are pruned from the explicit profile registry.
fn clean(home: &Path) {
    let now = SystemTime::now();
    for profile in profiles(home) {
        if profile.root().parent() != Some(home) {
            continue;
        }
        let old = std::fs::metadata(profile.root())
            .and_then(|meta| meta.modified())
            .is_ok_and(|made| now.duration_since(made).is_ok_and(|age| age > STALE));
        if old
            && !profile.running()
            && let Err(error) = std::fs::remove_dir_all(profile.root())
        {
            tracing::warn!(%error, profile = %profile.root().display(), "Could not remove an old demo profile");
        }
    }
    let existing = registered_profiles(home);
    if !existing.is_empty() {
        let kept: Vec<PathBuf> = existing
            .iter()
            .filter(|path| Profile::new((*path).clone()).projects().is_dir())
            .cloned()
            .collect();
        if kept.len() != existing.len() {
            let _ = write_registry(home, &kept);
        }
    }
}

/// Makes a new profile under `home` and starts the demo app in it, after
/// clearing away old profiles no demo runs in. Blocking: run it off the UI
/// thread.
#[cfg(unix)]
pub(crate) fn launch(
    home: &Path,
    preset: sheprd_demo::Preset,
    phone: Option<super::phone::Reach>,
) -> Result<Profile, Error> {
    let options = sheprd_demo::LaunchOptions {
        preset,
        ..sheprd_demo::LaunchOptions::default()
    };
    launch_with(home, &options, phone, None)
}

/// Launches the demo app with full [`sheprd_demo::LaunchOptions`] and an
/// optional explicit `--profile` directory (reused instead of creating a new
/// timestamped folder under `home`). Blocking: run off the UI thread.
#[cfg(unix)]
pub(crate) fn launch_with(
    home: &Path,
    options: &sheprd_demo::LaunchOptions,
    phone: Option<super::phone::Reach>,
    explicit_profile: Option<PathBuf>,
) -> Result<Profile, Error> {
    let profile = match explicit_profile {
        Some(dir) => {
            let resolved = resolve_explicit_profile(home, dir)?;
            let profile = Profile::new(resolved);
            if profile.running() {
                return Err(Error::AlreadyRunning(profile.root().to_owned()));
            }
            profile
        }
        None => {
            clean(home);
            let stamp = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |since| since.as_millis());
            Profile::new(home.join(format!("{stamp:x}-{:x}", std::process::id())))
        }
    };
    profile.create()?;
    register_profile(home, profile.root())?;
    std::fs::write(profile.root.join("preset"), options.preset.name())?;
    let json = serde_json::to_string_pretty(options).map_err(std::io::Error::other)?;
    std::fs::write(profile.root.join("options.json"), json)?;
    match phone {
        Some(reach) => profile.set_phone(reach)?,
        None => profile.clear_phone()?,
    }
    let mut command = sheprd_client::new_command(std::env::current_exe()?);
    // No arguments: its profile's environment makes it the demo app.
    command.env_clear();
    for name in KEPT {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    // What the demo app prints, such as why it could not start, stays in
    // its profile.
    let output = std::fs::File::create(profile.root.join("app.log"))?;
    command
        .envs(profile.environment())
        .stdin(std::process::Stdio::null())
        .stdout(output.try_clone()?)
        .stderr(output);
    let mut child = command.spawn()?;
    // Started only once it answers: an app that exits first failed, and
    // says why in its log.
    let deadline = std::time::Instant::now() + START_WAIT;
    while !profile.running() {
        if let Some(status) = child.try_wait()? {
            profile.stop_phone();
            return Err(Error::Exited {
                status: status.to_string(),
                log: profile.root.join("app.log"),
            });
        }
        if std::time::Instant::now() >= deadline {
            // Its phone daemon is stopped on the app's quit, which a kill
            // skips: it is asked to stop first.
            profile.stop_phone();
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::StartTimeout(profile.root.join("app.log")));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // Reaped when it quits, so a long-lived app that started it keeps no
    // zombie; a launcher that exits first leaves it to the system.
    std::thread::Builder::new()
        .name("demo-app".into())
        .spawn(move || drop(child.wait()))?;
    Ok(profile)
}

/// How long a demo app has to answer on its control socket.
#[cfg(unix)]
const START_WAIT: Duration = Duration::from_secs(30);

#[cfg(not(unix))]
pub(crate) fn launch(
    _home: &Path,
    _preset: sheprd_demo::Preset,
    _phone: Option<super::phone::Reach>,
) -> Result<Profile, Error> {
    Err(Error::Unsupported)
}

#[cfg(not(unix))]
pub(crate) fn launch_with(
    _home: &Path,
    _options: &sheprd_demo::LaunchOptions,
    _phone: Option<super::phone::Reach>,
    _explicit_profile: Option<PathBuf>,
) -> Result<Profile, Error> {
    Err(Error::Unsupported)
}
