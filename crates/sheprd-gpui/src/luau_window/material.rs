//! Optional Material Icon Theme pack for the native Details pane, exposed as
//! `app.material`.
//!
//! Runs on Moonframe's provider thread as a native Rust provider so it never
//! spawns `python3` (which fails with exit code 9009 on Windows when Python is
//! absent or points at the Microsoft Store alias, and would also fail on
//! Windows's `select.select(sys.stdin)`). When no pack is installed, or when
//! Moonframe's image cache directory cannot be matched, this publishes `null`
//! and `sheprd-file-icon.luau` falls back to its built-in colored vector icons.

use moonframe::{Data, Handle, Native, moonframe_core::MAX_IMAGE_BYTES};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env,
    ffi::OsString,
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
};

/// Upper bound on `material-icons.json` read into memory.
const MAX_THEME_BYTES: u64 = 2 * 1024 * 1024;
/// Upper bounds keeping published snapshots well inside Moonframe's
/// `MAX_ENTRIES = 10_000` limit.
const MAX_ICONS: usize = 4096;
const MAX_FOLDER_NAMES: usize = 2048;
const MAX_FOLDER_STYLES: usize = 1024;

#[derive(Clone, Default)]
pub(super) struct Material {
    override_dirs: Option<(PathBuf, PathBuf)>,
    last: Option<Value>,
}

impl Material {
    #[cfg(test)]
    fn with_dirs(pack: PathBuf, cache: PathBuf) -> Self {
        Self {
            override_dirs: Some((pack, cache)),
            last: None,
        }
    }

    fn poll(&mut self) -> Option<Value> {
        let mut value = match self.resolve_dirs() {
            Some((pack, cache)) => snapshot(&pack, &cache),
            None => Value::Null,
        };
        super::budget::fit(&mut value);
        if self.last.as_ref() == Some(&value) {
            return None;
        }
        self.last = Some(value.clone());
        Some(value)
    }

    fn refresh(&mut self, host: &Handle) {
        if let Some(value) = self.poll() {
            host.publish_json(&value);
        }
    }

    fn resolve_dirs(&self) -> Option<(PathBuf, PathBuf)> {
        if let Some((pack, cache)) = &self.override_dirs {
            return Some((pack.clone(), cache.clone()));
        }
        resolve_dirs_with(|name| env::var_os(name))
    }
}

impl Native for Material {
    fn start(&mut self, host: &Handle) -> Result<(), String> {
        self.refresh(host);
        Ok(())
    }

    fn tick(&mut self, host: &Handle) {
        self.refresh(host);
    }

    fn receive(&mut self, _: &Handle, _: &str, _: Data) {}
}

/// Resolves `(pack_dir, cache_dir)` when both an installed pack and a
/// Moonframe-allowed image cache directory are available.
///
/// Moonframe only permits `ui.image` to load files from the app's layers or
/// `moonframe_packages::paths::images()`, which is
/// `<XDG_CACHE_HOME or HOME/.cache>/<NAME>/images`. When neither variable is
/// set (for example on Windows without `HOME`), Moonframe uses an internal
/// per-run temporary directory that providers cannot match, so this returns
/// `None` rather than publishing paths `ui.image` would reject.
fn resolve_dirs_with(var: impl Fn(&str) -> Option<OsString>) -> Option<(PathBuf, PathBuf)> {
    let cache = moonframe_cache_dir(&var)?;
    let pack = find_pack_dir(&var)?;
    Some((pack, cache))
}

fn non_empty(var: &impl Fn(&str) -> Option<OsString>, name: &str) -> Option<PathBuf> {
    var(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn moonframe_cache_dir(var: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    non_empty(var, "XDG_CACHE_HOME")
        .filter(|dir| dir.is_absolute())
        .or_else(|| non_empty(var, "HOME").map(|home| home.join(".cache")))
        .map(|dir| dir.join(super::NAME).join("images").join("material"))
}

fn find_pack_dir(var: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(explicit) = non_empty(var, "MATERIAL_ICON_THEME_DIR") {
        candidates.push(explicit);
    }
    if let Some(xdg) = non_empty(var, "XDG_CONFIG_HOME").filter(|dir| dir.is_absolute()) {
        candidates.push(xdg.join(super::NAME).join("material"));
    }
    if let Some(home) = non_empty(var, "HOME") {
        candidates.push(home.join(".config").join(super::NAME).join("material"));
    }
    #[cfg(windows)]
    {
        if let Some(appdata) = non_empty(var, "APPDATA") {
            candidates.push(appdata.join(super::NAME).join("material"));
        }
        if let Some(profile) = non_empty(var, "USERPROFILE") {
            candidates.push(profile.join(".config").join(super::NAME).join("material"));
        }
    }
    candidates
        .into_iter()
        .find(|path| path.join("material-icons.json").is_file() || path.join("png").is_dir())
}

fn snapshot(pack: &Path, cache: &Path) -> Value {
    let icons = sync_pngs(pack, cache);
    let folders = folder_theme(pack, cache);
    if icons.is_empty() && folders.is_none() {
        return Value::Null;
    }
    let icons_map: Map<String, Value> = icons
        .into_iter()
        .map(|name| (name, Value::Bool(true)))
        .collect();
    json!({
        "dir": cache.to_string_lossy(),
        "icons": icons_map,
        "folders": folders,
    })
}

fn cache_icon(icon: &Path, cache: &Path) -> bool {
    let Some(file_name) = icon.file_name() else {
        return false;
    };
    let Ok(src_meta) = fs::metadata(icon) else {
        return false;
    };
    if !src_meta.is_file() || src_meta.len() > MAX_IMAGE_BYTES {
        return false;
    }
    if fs::create_dir_all(cache).is_err() {
        return false;
    }
    let dest = cache.join(file_name);
    let unchanged = fs::metadata(&dest)
        .is_ok_and(|dest_meta| dest_meta.is_file() && dest_meta.len() == src_meta.len());
    unchanged || fs::copy(icon, &dest).is_ok()
}

fn sync_pngs(pack: &Path, cache: &Path) -> BTreeSet<String> {
    let Ok(entries) = fs::read_dir(pack.join("png")) else {
        return BTreeSet::new();
    };
    let mut paths: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            name.ends_with(".png").then(|| (name, entry.path()))
        })
        .collect();
    paths.sort_by(|a, b| a.0.cmp(&b.0));

    let mut icons = BTreeSet::new();
    for (name, path) in paths.into_iter().take(MAX_ICONS) {
        if cache_icon(&path, cache) {
            icons.insert(name);
        }
    }
    icons
}

fn is_safe_stem(stem: &str) -> bool {
    if stem.is_empty() || stem.contains(['/', '\\']) {
        return false;
    }
    let mut components = Path::new(stem).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

fn read_theme_json(path: &Path) -> Option<Map<String, Value>> {
    let file = File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_THEME_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_THEME_BYTES {
        return None;
    }
    match serde_json::from_slice::<Value>(&bytes).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

fn folder_theme(pack: &Path, cache: &Path) -> Option<Value> {
    let theme = read_theme_json(&pack.join("material-icons.json"))?;
    let mut resolved_assets: HashMap<String, Option<String>> = HashMap::new();

    let mut asset = |stem: Option<&str>| -> Option<String> {
        let stem = stem?;
        if let Some(cached) = resolved_assets.get(stem) {
            return cached.clone();
        }
        let found = if is_safe_stem(stem) {
            [("png", ".png"), ("icons", ".svg")]
                .into_iter()
                .find_map(|(dir, ext)| {
                    let file_name = format!("{stem}{ext}");
                    let icon = pack.join(dir).join(&file_name);
                    (icon.is_file() && cache_icon(&icon, cache)).then_some(file_name)
                })
        } else {
            None
        };
        resolved_assets.insert(stem.to_owned(), found.clone());
        found
    };

    let mut pair = |closed: Option<&str>, opened: Option<&str>| -> [Option<String>; 2] {
        [asset(closed), asset(opened)]
    };

    let empty = Map::new();
    let closed_map = theme
        .get("folderNames")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let opened_map = theme
        .get("folderNamesExpanded")
        .and_then(Value::as_object)
        .unwrap_or(&empty);

    let all_names: BTreeSet<&str> = closed_map
        .keys()
        .chain(opened_map.keys())
        .map(String::as_str)
        .collect();

    let mut names: BTreeMap<String, usize> = BTreeMap::new();
    let mut styles: Vec<[Option<String>; 2]> = Vec::new();
    let mut indices: HashMap<[Option<String>; 2], usize> = HashMap::new();

    for name in all_names {
        if names.len() >= MAX_FOLDER_NAMES {
            break;
        }
        let closed = closed_map.get(name).and_then(Value::as_str);
        let opened = opened_map.get(name).and_then(Value::as_str);
        let style = pair(closed, opened);
        if style[0].is_none() && style[1].is_none() {
            continue;
        }
        let index = if let Some(&existing) = indices.get(&style) {
            existing
        } else if styles.len() < MAX_FOLDER_STYLES {
            styles.push(style.clone());
            // Luau arrays are 1-indexed.
            let next = styles.len();
            indices.insert(style, next);
            next
        } else {
            continue;
        };
        names.insert(name.to_lowercase(), index);
    }

    let default_pair = pair(
        theme.get("folder").and_then(Value::as_str),
        theme.get("folderExpanded").and_then(Value::as_str),
    );
    let root_pair = pair(
        theme.get("rootFolder").and_then(Value::as_str),
        theme.get("rootFolderExpanded").and_then(Value::as_str),
    );

    Some(json!({
        "names": names,
        "styles": styles,
        "default": default_pair,
        "root": root_pair,
    }))
}

#[cfg(test)]
mod tests;
