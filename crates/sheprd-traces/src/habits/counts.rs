//! What only the app sees of a person's use, one entry per local day:
//! clicks, keystrokes, how many ran a command, how far the pointer moved,
//! and which commands ran. Only counts are kept, never which keys. The app
//! adds what it counted about once a minute ([`add`]); the file keeps at
//! most [`MAX_DAYS`] days and [`MAX_COMMANDS`] commands a day, so it never
//! grows without end. Nothing in the agents' logs holds these, so they
//! start on the day the app first counted them ([`Totals::since`]).

use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

pub const FILE: &str = "counts.json";
/// The most days the file keeps; older ones are dropped first.
pub const MAX_DAYS: usize = 800;
/// The most distinct commands a day keeps; the least used go first.
pub const MAX_COMMANDS: usize = 64;
/// The most commands [`Totals`] lists.
pub const TOP_COMMANDS: usize = 10;
/// Logical points per meter of pointer travel, taking a typical desktop
/// screen's 100 points an inch.
pub const POINTS_PER_METER: f64 = 100.0 / 0.0254;

/// One day's counts, or what the app counted since it last saved.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Day {
    pub clicks: u64,
    pub keys: u64,
    /// Keystrokes that ran a command through a key binding.
    pub shortcuts: u64,
    /// How far the pointer moved, in logical points.
    pub pointer: f64,
    /// Times each command ran, by its action name.
    pub commands: BTreeMap<String, u64>,
}

impl Day {
    pub fn is_empty(&self) -> bool {
        self.clicks == 0
            && self.keys == 0
            && self.shortcuts == 0
            && self.pointer <= 0.0
            && self.commands.is_empty()
    }

    pub fn add(&mut self, other: &Self) {
        self.clicks = self.clicks.saturating_add(other.clicks);
        self.keys = self.keys.saturating_add(other.keys);
        self.shortcuts = self.shortcuts.saturating_add(other.shortcuts);
        if other.pointer.is_finite() && other.pointer > 0.0 {
            self.pointer += other.pointer;
        }
        for (name, count) in &other.commands {
            let entry = self.commands.entry(name.clone()).or_default();
            *entry = entry.saturating_add(*count);
        }
        if self.commands.len() > MAX_COMMANDS {
            let mut ranked: Vec<_> = std::mem::take(&mut self.commands).into_iter().collect();
            ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            ranked.truncate(MAX_COMMANDS);
            self.commands = ranked.into_iter().collect();
        }
    }
}

/// Every day counted, by local date (`YYYY-MM-DD`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Counts {
    #[serde(default)]
    pub days: BTreeMap<String, Day>,
}

/// A span's counts, for the summary.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Totals {
    /// The first day the app ever counted, or `None` before it has.
    pub since: Option<String>,
    pub clicks: u64,
    pub keys: u64,
    pub shortcuts: u64,
    pub pointer_meters: f64,
    /// The most used commands, most first.
    pub commands: Vec<Command>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Command {
    pub name: String,
    pub count: u64,
}

impl Counts {
    /// The file in the app's state directory.
    pub fn path() -> Option<PathBuf> {
        Some(
            sheprd_client::local_path::state_dir()?
                .join("habits")
                .join(FILE),
        )
    }

    /// The saved counts; none when the file does not exist yet.
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(Error::Io {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        serde_json::from_slice(&bytes).map_err(Error::State)
    }

    /// Adds `delta` to `day` in the file at `path`. A file that no longer
    /// parses is set aside as `counts.json.bad` rather than lost to the
    /// next write. Two apps adding at once may lose one's minute.
    pub fn add(path: &Path, day: &str, delta: &Day) -> Result<()> {
        if delta.is_empty() {
            return Ok(());
        }
        let mut counts = match Self::load(path) {
            Ok(counts) => counts,
            Err(Error::State(_)) => {
                let aside = path.with_extension("json.bad");
                fs::rename(path, &aside).map_err(|source| Error::Io {
                    path: aside,
                    source,
                })?;
                Self::default()
            }
            Err(error) => return Err(error),
        };
        counts.days.entry(day.to_owned()).or_default().add(delta);
        while counts.days.len() > MAX_DAYS {
            counts.days.pop_first();
        }
        let bytes = serde_json::to_vec(&counts).map_err(Error::State)?;
        let temporary = path.with_extension("json.tmp");
        let io = |path: &Path| {
            let path = path.to_owned();
            move |source| Error::Io { path, source }
        };
        match fs::remove_file(&temporary) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(io(&temporary)(source)),
        }
        sheprd_client::private_file::prepare(&temporary)?;
        fs::write(&temporary, bytes).map_err(io(&temporary))?;
        fs::rename(&temporary, path).map_err(io(path))
    }

    /// Counts of the days from `first` through `last`, both local dates.
    pub fn totals(&self, first: &str, last: &str) -> Totals {
        let mut sum = Day::default();
        for (_, day) in self.days.range::<str, _>((
            std::ops::Bound::Included(first),
            std::ops::Bound::Included(last),
        )) {
            sum.add(day);
        }
        let mut commands: Vec<Command> = sum
            .commands
            .into_iter()
            .map(|(name, count)| Command { name, count })
            .collect();
        commands.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
        commands.truncate(TOP_COMMANDS);
        Totals {
            since: self.days.keys().next().cloned(),
            clicks: sum.clicks,
            keys: sum.keys,
            shortcuts: sum.shortcuts,
            pointer_meters: sum.pointer / POINTS_PER_METER,
            commands,
        }
    }
}
