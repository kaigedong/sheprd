//! User-defined Moonframe window layouts stored under `<config>/sheprd/layouts/*.json`.
//!
//! Runs on Moonframe's provider thread as `provider:sheprd_layouts` (`app.sheprd_layouts`).
//! Users can create layouts either from the top-right Layout Switcher (`+ New`) or by
//! dropping JSON files into `~/.config/sheprd/layouts/` (and optional custom Luau mods
//! into `~/.config/sheprd/mods/<name>/main.luau`).
use moonframe::{Data, Handle, Native};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    env,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const MAX_LAYOUTS: usize = 64;
const MAX_LAYOUT_BYTES: u64 = 32 * 1024;
const MAX_MODS: usize = 64;
const MAX_NAME_LEN: usize = 48;
const MAX_DESC_LEN: usize = 120;
const MIN_WIDTH: u16 = 160;
const MAX_WIDTH: u16 = 720;
const MIN_HEIGHT: u16 = 100;
const MAX_HEIGHT: u16 = 480;
const MIN_TREE_SIZE: u16 = 100;
const MAX_TREE_SIZE: u16 = 1200;
const MAX_TREE_DEPTH: usize = 8;
const MAX_TREE_LEAVES: usize = 12;

/// Built-in composable panel/deck mods that user layouts may place into slots or tree leaves.
const BUILTIN_MODS: &[&str] = &[
    "body",
    "worktrees_col",
    "classic_stack",
    "three_pane",
    "settled_agents",
    "worktrees",
    "agents",
    "project_dock",
    "host_dock",
    "host_matrix",
    "war_room",
    "spaces_peek",
    "issue_ledger",
    "swarm_radar",
    "details",
    "pipeline",
    "fleet_table",
    "chrono_river",
    "agent_arena",
];

/// Bundled shell/chrome mods and reserved identifiers that user mods must never shadow.
const RESERVED_MOD_NAMES: &[&str] = &[
    "actions",
    "activity",
    "build",
    "devices",
    "full_header",
    "header",
    "host",
    "move_cue",
    "new_worktree",
    "panel",
    "shell",
    "sidebar",
    "status",
    "turns",
];

fn is_reserved_mod_name(name: &str) -> bool {
    BUILTIN_MODS.contains(&name) || RESERVED_MOD_NAMES.contains(&name)
}

/// Verified vector icon names supported by Moonframe's icon bundle.
const VALID_ICONS: &[&str] = &[
    "sparkles",
    "layers",
    "panel-left",
    "columns-2",
    "folder",
    "rows-2",
    "layout-grid",
    "list",
    "activity",
    "circle-check",
    "git-branch",
    "circle",
    "pencil",
];

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct SlotSpec {
    #[serde(rename = "mod")]
    pub(super) module: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) width: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) height: Option<u16>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct TreeNodeSpec {
    pub(super) id: String,
    pub(super) kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) size: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) a: Option<Box<TreeNodeSpec>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) b: Option<Box<TreeNodeSpec>>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct LayoutFile {
    pub(super) name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) description: String,
    #[serde(default = "default_icon")]
    pub(super) icon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) tree: Option<TreeNodeSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) left: Option<SlotSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) top: Option<SlotSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) right: Option<SlotSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) bottom: Option<SlotSpec>,
    #[serde(default = "default_true")]
    pub(super) show_activity_bar: bool,
    #[serde(default = "default_true")]
    pub(super) show_status_bar: bool,
}

fn default_icon() -> String {
    "sparkles".into()
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug)]
pub(super) struct Layouts {
    root: PathBuf,
    created_seq: u64,
    last_created: Option<String>,
    last_error: Option<String>,
    last: Option<Value>,
}

impl Default for Layouts {
    fn default() -> Self {
        Self::in_dir(default_root())
    }
}

impl Layouts {
    pub(super) fn in_dir(root: PathBuf) -> Self {
        Self {
            root,
            created_seq: 0,
            last_created: None,
            last_error: None,
            last: None,
        }
    }

    fn layouts_dir(&self) -> PathBuf {
        self.root.join("layouts")
    }

    fn mods_dir(&self) -> PathBuf {
        self.root.join("mods")
    }

    pub(super) fn snapshot(&self) -> Value {
        let user_mods = discover_user_mods(&self.mods_dir());
        let (layouts, mut errors) = load_layouts(&self.layouts_dir(), &user_mods);
        if let Some(error) = &self.last_error {
            errors.insert(0, error.clone());
        }
        let mut value = json!({
            "dir": self.layouts_dir().display().to_string(),
            "mods_dir": self.mods_dir().display().to_string(),
            "layouts": layouts,
            "user_mods": user_mods.into_iter().collect::<Vec<_>>(),
            "created_seq": self.created_seq,
            "last_created": self.last_created,
            "errors": errors,
        });
        super::budget::fit(&mut value);
        value
    }

    pub(super) fn handle_message(&mut self, message: &Data) -> bool {
        if let Some(create) = message.get("create") {
            match self.create_layout(create) {
                Ok(id) => {
                    self.created_seq = self.created_seq.saturating_add(1);
                    self.last_created = Some(id);
                    self.last_error = None;
                }
                Err(error) => {
                    self.last_error = Some(error);
                }
            }
            return true;
        }
        if let Some(slug) = message.get("delete").and_then(Data::as_str) {
            match self.delete_layout(slug) {
                Ok(()) => self.last_error = None,
                Err(error) => self.last_error = Some(error),
            }
            return true;
        }
        false
    }

    fn create_layout(&self, payload: &Data) -> Result<String, String> {
        let raw_name = payload
            .get("name")
            .and_then(Data::as_str)
            .map(str::trim)
            .unwrap_or("");
        if raw_name.is_empty() {
            return Err("Layout name cannot be empty".into());
        }
        let name: String = raw_name.chars().take(MAX_NAME_LEN).collect();
        let description: String = payload
            .get("description")
            .and_then(Data::as_str)
            .map(str::trim)
            .unwrap_or("")
            .chars()
            .take(MAX_DESC_LEN)
            .collect();
        let icon = sanitize_icon(payload.get("icon").and_then(Data::as_str));

        let layouts_dir = self.layouts_dir();
        fs::create_dir_all(&layouts_dir)
            .map_err(|error| format!("Cannot create layouts folder: {error}"))?;
        let slug = unique_slug(&layouts_dir, &slugify(&name));

        let mut user_mods = discover_user_mods(&self.mods_dir());
        let scaffold = payload
            .get("scaffold_mod")
            .and_then(Data::as_bool)
            .unwrap_or(false);

        let tree = match payload.get("tree") {
            Some(data) => {
                let mut parsed = tree_from_data(data, 0)?;
                validate_tree(&mut parsed, &user_mods)?;
                Some(parsed)
            }
            None => None,
        };

        let mut left = if tree.is_some() {
            None
        } else {
            slot_from_payload(payload, "left_mod", Some("left_width"), None, &user_mods)?
        };
        if scaffold {
            let mod_name = slug.replace('-', "_");
            scaffold_user_mod(&self.mods_dir(), &mod_name, &name)?;
            user_mods.insert(mod_name.clone());
            if tree.is_none() && left.is_none() {
                left = Some(SlotSpec {
                    module: mod_name,
                    width: Some(344),
                    height: None,
                });
            }
        }
        let top = if tree.is_some() {
            None
        } else {
            slot_from_payload(payload, "top_mod", None, Some("top_height"), &user_mods)?
        };
        let right = if tree.is_some() {
            None
        } else {
            slot_from_payload(payload, "right_mod", Some("right_width"), None, &user_mods)?
        };
        let bottom = if tree.is_some() {
            None
        } else {
            slot_from_payload(
                payload,
                "bottom_mod",
                None,
                Some("bottom_height"),
                &user_mods,
            )?
        };

        let show_activity_bar = payload
            .get("show_activity_bar")
            .and_then(Data::as_bool)
            .unwrap_or(true);
        let show_status_bar = payload
            .get("show_status_bar")
            .and_then(Data::as_bool)
            .unwrap_or(true);

        let spec = LayoutFile {
            name,
            description,
            icon,
            tree,
            left,
            top,
            right,
            bottom,
            show_activity_bar,
            show_status_bar,
        };
        let bytes = serde_json::to_vec_pretty(&spec)
            .map_err(|error| format!("Cannot serialize layout: {error}"))?;
        write_atomic(&layouts_dir.join(format!("{slug}.json")), &bytes)?;
        Ok(format!("custom:{slug}"))
    }

    fn delete_layout(&self, slug: &str) -> Result<(), String> {
        if !is_valid_slug(slug) {
            return Err("Invalid custom layout identifier".into());
        }
        let path = self.layouts_dir().join(format!("{slug}.json"));
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!("Cannot delete layout `{slug}`: {error}")),
        }
    }
}

impl Native for Layouts {
    fn start(&mut self, host: &Handle) -> Result<(), String> {
        self.tick(host);
        Ok(())
    }

    fn tick(&mut self, host: &Handle) {
        let value = self.snapshot();
        if self.last.as_ref() != Some(&value) {
            host.publish_json(&value);
            self.last = Some(value);
        }
    }

    fn receive(&mut self, host: &Handle, _: &str, message: Data) {
        if self.handle_message(&message) {
            self.tick(host);
        }
    }
}

/// Resolves `<config>/sheprd` matching Moonframe's own `XDG_CONFIG_HOME` / `HOME` rules.
fn default_root() -> PathBuf {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        let path = PathBuf::from(xdg);
        if path.is_absolute() {
            return path.join(super::NAME);
        }
    }
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
        .join(super::NAME)
}

fn discover_user_mods(mods_dir: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let Ok(entries) = fs::read_dir(mods_dir) else {
        return found;
    };
    for entry in entries.flatten().take(MAX_MODS * 2) {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !is_valid_mod_name(name) || is_reserved_mod_name(name) {
            continue;
        }
        if entry.path().join("main.luau").is_file() {
            found.insert(name.to_owned());
            if found.len() >= MAX_MODS {
                break;
            }
        }
    }
    found
}

fn load_layouts(dir: &Path, user_mods: &BTreeSet<String>) -> (Vec<Value>, Vec<String>) {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return (Vec::new(), Vec::new());
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") || !path.is_file() {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if is_valid_slug(stem) {
            files.push((stem.to_owned(), path));
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::new();
    let mut errors = Vec::new();
    for (slug, path) in files.into_iter().take(MAX_LAYOUTS) {
        match read_layout(&path, user_mods) {
            Ok(layout) => out.push(layout_json(&slug, &layout)),
            Err(error) => errors.push(format!("{slug}.json: {error}")),
        }
    }
    (out, errors)
}

fn read_layout(path: &Path, user_mods: &BTreeSet<String>) -> Result<LayoutFile, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_LAYOUT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MAX_LAYOUT_BYTES {
        return Err("exceeds 32 KiB limit".into());
    }
    let mut spec: LayoutFile =
        serde_json::from_slice(&bytes).map_err(|error| format!("invalid JSON ({error})"))?;
    spec.name = spec.name.trim().chars().take(MAX_NAME_LEN).collect();
    if spec.name.is_empty() {
        return Err("missing `name`".into());
    }
    spec.description = spec.description.trim().chars().take(MAX_DESC_LEN).collect();
    spec.icon = sanitize_icon(Some(&spec.icon));
    if let Some(tree) = &mut spec.tree {
        validate_tree(tree, user_mods)?;
    }
    validate_slot(&mut spec.left, true, user_mods)?;
    validate_slot(&mut spec.top, false, user_mods)?;
    validate_slot(&mut spec.right, true, user_mods)?;
    validate_slot(&mut spec.bottom, false, user_mods)?;
    Ok(spec)
}

fn tree_from_data(data: &Data, depth: usize) -> Result<TreeNodeSpec, String> {
    if depth > MAX_TREE_DEPTH {
        return Err("split tree exceeds maximum nesting depth".into());
    }
    let id = data
        .get("id")
        .and_then(Data::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "split tree node missing `id`".to_owned())?
        .to_owned();
    let kind = data
        .get("kind")
        .and_then(Data::as_str)
        .unwrap_or("leaf")
        .to_owned();
    let title = data
        .get("title")
        .and_then(Data::as_str)
        .map(|s| s.trim().chars().take(MAX_NAME_LEN).collect());
    let size = data
        .get("size")
        .and_then(Data::as_f64)
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| (v.round() as u16).clamp(MIN_TREE_SIZE, MAX_TREE_SIZE));
    if kind == "row" || kind == "column" {
        let a = data
            .get("a")
            .ok_or_else(|| format!("split node `{id}` missing `a`"))?;
        let b = data
            .get("b")
            .ok_or_else(|| format!("split node `{id}` missing `b`"))?;
        Ok(TreeNodeSpec {
            id,
            kind,
            title,
            size,
            a: Some(Box::new(tree_from_data(a, depth + 1)?)),
            b: Some(Box::new(tree_from_data(b, depth + 1)?)),
        })
    } else {
        Ok(TreeNodeSpec {
            id,
            kind: "leaf".into(),
            title,
            size,
            a: None,
            b: None,
        })
    }
}

fn validate_tree(root: &mut TreeNodeSpec, user_mods: &BTreeSet<String>) -> Result<(), String> {
    let mut leaves = BTreeSet::new();
    validate_tree_node(root, 0, user_mods, &mut leaves)
}

fn validate_tree_node(
    node: &mut TreeNodeSpec,
    depth: usize,
    user_mods: &BTreeSet<String>,
    leaves: &mut BTreeSet<String>,
) -> Result<(), String> {
    if depth > MAX_TREE_DEPTH {
        return Err("split tree exceeds maximum nesting depth".into());
    }
    if !is_valid_slug(&node.id) {
        return Err(format!("invalid split node id `{}`", node.id));
    }
    node.size = node
        .size
        .map(|size| size.clamp(MIN_TREE_SIZE, MAX_TREE_SIZE));
    match node.kind.as_str() {
        "row" | "column" => {
            let a = node
                .a
                .as_deref_mut()
                .ok_or_else(|| format!("split node `{}` missing `a`", node.id))?;
            validate_tree_node(a, depth + 1, user_mods, leaves)?;
            let b = node
                .b
                .as_deref_mut()
                .ok_or_else(|| format!("split node `{}` missing `b`", node.id))?;
            validate_tree_node(b, depth + 1, user_mods, leaves)
        }
        "leaf" => {
            if node.id == "three_pane" {
                return Err(
                    "tree leaf `three_pane` is a composite preset; use `worktrees_col` and `settled_agents` leaves instead"
                        .into(),
                );
            }
            if !is_known_mod(&node.id, user_mods) {
                return Err(format!("unknown tree leaf mod `{}`", node.id));
            }
            if !leaves.insert(node.id.clone()) {
                return Err(format!("duplicate tree leaf `{}`", node.id));
            }
            if leaves.len() > MAX_TREE_LEAVES {
                return Err("split tree exceeds maximum leaf count".into());
            }
            Ok(())
        }
        other => Err(format!("unknown split node kind `{other}`")),
    }
}

fn collect_tree_leaves(node: &TreeNodeSpec, out: &mut Vec<String>) {
    if node.kind == "row" || node.kind == "column" {
        if let Some(a) = &node.a {
            collect_tree_leaves(a, out);
        }
        if let Some(b) = &node.b {
            collect_tree_leaves(b, out);
        }
    } else {
        out.push(node.id.clone());
    }
}

fn validate_slot(
    slot: &mut Option<SlotSpec>,
    horizontal: bool,
    user_mods: &BTreeSet<String>,
) -> Result<(), String> {
    let Some(spec) = slot else {
        return Ok(());
    };
    if !is_known_mod(&spec.module, user_mods) {
        return Err(format!("unknown mod `{}`", spec.module));
    }
    if horizontal {
        let width = spec.width.unwrap_or(320).clamp(MIN_WIDTH, MAX_WIDTH);
        spec.width = Some(width);
        spec.height = None;
    } else {
        let height = spec.height.unwrap_or(220).clamp(MIN_HEIGHT, MAX_HEIGHT);
        spec.height = Some(height);
        spec.width = None;
    }
    Ok(())
}

fn layout_json(slug: &str, spec: &LayoutFile) -> Value {
    let origin = if spec.description.is_empty() {
        auto_origin(spec)
    } else {
        spec.description.clone()
    };
    json!({
        "id": format!("custom:{slug}"),
        "slug": slug,
        "name": spec.name,
        "origin": origin,
        "icon": spec.icon,
        "custom": true,
        "tree": spec.tree,
        "left": spec.left,
        "top": spec.top,
        "right": spec.right,
        "bottom": spec.bottom,
        "show_activity_bar": spec.show_activity_bar,
        "show_status_bar": spec.show_status_bar,
    })
}

fn auto_origin(spec: &LayoutFile) -> String {
    if let Some(tree) = &spec.tree {
        let mut leaves = Vec::new();
        collect_tree_leaves(tree, &mut leaves);
        if !leaves.is_empty() {
            return format!("Custom split tree · {}", leaves.join(" + "));
        }
    }
    let mut parts = Vec::new();
    if let Some(left) = &spec.left {
        parts.push(format!("Left: {}", left.module));
    }
    if let Some(top) = &spec.top {
        parts.push(format!("Top: {}", top.module));
    }
    if let Some(right) = &spec.right {
        parts.push(format!("Right: {}", right.module));
    }
    if let Some(bottom) = &spec.bottom {
        parts.push(format!("Bottom: {}", bottom.module));
    }
    if parts.is_empty() {
        "Custom · Minimal focus layout".into()
    } else {
        format!("Custom · {}", parts.join(" · "))
    }
}

fn slot_from_payload(
    payload: &Data,
    mod_key: &str,
    width_key: Option<&str>,
    height_key: Option<&str>,
    user_mods: &BTreeSet<String>,
) -> Result<Option<SlotSpec>, String> {
    let raw = payload
        .get(mod_key)
        .and_then(Data::as_str)
        .map(str::trim)
        .unwrap_or("");
    if raw.is_empty() || raw == "none" {
        return Ok(None);
    }
    if !is_known_mod(raw, user_mods) {
        return Err(format!("Unknown panel mod `{raw}`"));
    }
    let width = width_key.map(|key| {
        payload
            .get(key)
            .and_then(Data::as_f64)
            .map(|n| n.round() as u16)
            .unwrap_or(344)
            .clamp(MIN_WIDTH, MAX_WIDTH)
    });
    let height = height_key.map(|key| {
        payload
            .get(key)
            .and_then(Data::as_f64)
            .map(|n| n.round() as u16)
            .unwrap_or(230)
            .clamp(MIN_HEIGHT, MAX_HEIGHT)
    });
    Ok(Some(SlotSpec {
        module: raw.to_owned(),
        width,
        height,
    }))
}

fn is_known_mod(name: &str, user_mods: &BTreeSet<String>) -> bool {
    is_valid_mod_name(name) && (BUILTIN_MODS.contains(&name) || user_mods.contains(name))
}

fn is_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 48
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && !slug.starts_with('-')
        && !slug.starts_with('_')
}

fn is_valid_mod_name(name: &str) -> bool {
    is_valid_slug(name)
}

fn sanitize_icon(raw: Option<&str>) -> String {
    raw.filter(|icon| VALID_ICONS.contains(icon))
        .unwrap_or("sparkles")
        .to_owned()
}

fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in name.chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_alphanumeric() {
            slug.push(lower);
            prev_dash = false;
        } else if !prev_dash && slug.len() < 40 {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 40 {
            break;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "custom-layout".into()
    } else {
        trimmed.to_owned()
    }
}

fn unique_slug(dir: &Path, base: &str) -> String {
    if !dir.join(format!("{base}.json")).exists() {
        return base.to_owned();
    }
    for n in 2..=999 {
        let candidate = format!("{base}-{n}");
        if !dir.join(format!("{candidate}.json")).exists() {
            return candidate;
        }
    }
    format!("{base}-new")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
    fs::rename(&tmp, path).map_err(|error| format!("Cannot save {}: {error}", path.display()))
}

fn scaffold_user_mod(mods_dir: &Path, mod_name: &str, title: &str) -> Result<(), String> {
    if !is_valid_mod_name(mod_name) {
        return Err("Invalid custom mod name".into());
    }
    if is_reserved_mod_name(mod_name) {
        return Err(format!(
            "Cannot scaffold custom mod `{mod_name}`: name is reserved by a built-in panel"
        ));
    }
    let mod_dir = mods_dir.join(mod_name);
    let main_path = mod_dir.join("main.luau");
    if main_path.exists() {
        return Ok(());
    }
    fs::create_dir_all(&mod_dir)
        .map_err(|error| format!("Cannot create custom mod folder: {error}"))?;
    let safe_title = title.replace(['"', '\\', '\n', '\r'], " ");
    let source = format!(
        "-- Custom Sheprd layout panel: {safe_title}\n\
         -- Edit this file (or ask Moonframe's Sparkles agent) to customize this panel.\n\
         local SHEPRD = \"provider:sheprd\"\n\n\
         return mod {{\n\
         \tinit = function(previous)\n\
         \t\treturn previous or {{}}\n\
         \tend,\n\
         \tupdate = function() end,\n\
         \tview = function(_, app)\n\
         \t\tlocal sheprd = app.sheprd or {{ agents = {{}}, workspaces = {{}} }}\n\
         \t\tlocal theme = app.sheprd_theme or {{}}\n\
         \t\tlocal rows = {{}}\n\
         \t\tfor _, a in sheprd.agents or {{}} do\n\
         \t\t\ttable.insert(rows, ui.row {{\n\
         \t\t\t\talign = \"center\",\n\
         \t\t\t\tgap = \"small\",\n\
         \t\t\t\tcursor = \"pointer\",\n\
         \t\t\t\tmsg = {{ focus_pane = a.pane, endpoint = a.endpoint }},\n\
         \t\t\t\tto = SHEPRD,\n\
         \t\t\t\tstyle = {{ padding = {{ x = 8, y = 6 }}, radius = 8, background = if a.focused then theme.active else theme.surface }},\n\
         \t\t\t\tui.text {{ a.title or a.workspace_label or a.name or \"Agent\", size = \"small\", weight = \"semibold\", truncate = true }},\n\
         \t\t\t\tui.spacer(),\n\
         \t\t\t\tui.badge {{ a.status or \"idle\" }},\n\
         \t\t\t}})\n\
         \t\tend\n\
         \t\treturn ui.column {{\n\
         \t\t\tgrow = true,\n\
         \t\t\tgap = \"small\",\n\
         \t\t\tpadding = \"small\",\n\
         \t\t\tstyle = {{ background = theme.sidebar, border = \"right\", border_color = theme.active }},\n\
         \t\t\tui.text {{ \"{safe_title}\", size = \"small\", weight = \"bold\" }},\n\
         \t\t\tui.column {{ grow = true, scroll = true, gap = \"small\", table.unpack(rows) }},\n\
         \t\t}}\n\
         \tend,\n\
         }}\n"
    );
    fs::write(&main_path, source)
        .map_err(|error| format!("Cannot write {}: {error}", main_path.display()))
}

#[cfg(test)]
mod tests;
