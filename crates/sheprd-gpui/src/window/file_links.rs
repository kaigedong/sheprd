//! Local file paths a pane prints or names in an explicit hyperlink, opened
//! by a link-modifier click. A path is read from its row alone; the click
//! resolves it against the pane's working directory and checks that it
//! exists off the UI thread, so a word that only looks like a path opens
//! nothing. A hyperlink's path is a link without that check, so a click on
//! one that is not there says so. A pane on an SSH host prints that host's
//! paths, which this machine cannot open, so none are read there.
//!
//! Terminal output is untrusted, and a hyperlink's text need not match its
//! target, so a click never launches anything. Only a plain folder or a
//! regular, non-executable file of a known document type opens itself, judged
//! by where any symlinks lead; anything else, from an application to a script
//! the system might run, opens the folder that holds it. A network path,
//! which would reach out to another machine, opens nothing.

mod chat;
mod text;

pub(crate) use text::hold_editor_quit;

use crate::SheprdWindow;
use crate::editor::EditorTarget;
use crate::terminal::{PaneLink, RowTarget, pane_link_at};
use gpui::{Context, Pixels, Point};
use std::{
    fs::Metadata,
    path::{Component, Path, PathBuf, Prefix},
};

/// Extensions of documents the system opens in a viewer or editor rather
/// than running. Scripts are left out on purpose: `.py`, `.sh`, or `.js` may
/// be run by the default application for them.
const DOCUMENTS: &[&str] = &[
    // keep-sorted start
    "aac", "avi", "avif", "bmp", "c", "cc", "cfg", "conf", "cpp", "cs", "css", "csv", "diff", "doc",
    "docx", "env", "flac", "gif", "go", "h", "hpp", "htm", "html", "ico", "ini", "java", "jpeg",
    "jpg", "json", "jsonc", "jsx", "kt", "lock", "log", "m4a", "m4v", "markdown", "md", "mkv",
    "mov", "mp3", "mp4", "oga", "ogg", "ogv", "opus", "patch", "pdf", "png", "ppt", "pptx",
    "proto", "rs", "rst", "scss", "sql", "svg", "swift", "tex", "text", "tif", "tiff", "toml",
    "ts", "tsv", "tsx", "txt", "vue", "wav", "webm", "webp", "xhtml", "xls", "xlsx", "xml", "yaml",
    "yml", "zig", "zip",
    // keep-sorted end
];

/// A path a pane printed, the line printed after it, and the pane and the
/// directory it was in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileLink {
    pub(crate) path: String,
    pub(crate) line: Option<u32>,
    pub(crate) pane_id: String,
    pub(crate) cwd: Option<String>,
    /// Whether an explicit hyperlink named the path. Such a path is a link
    /// whether or not its file is there, so a click on a missing one says
    /// so; a path read from printed text is a link only when it exists.
    pub(crate) explicit: bool,
}

/// Why a path has no real one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Unresolved {
    /// A step of the path is not there.
    Missing,
    /// A step could not be read, or is not a file name at all.
    Unreadable,
    /// The path leads to another machine.
    Remote,
    /// More symlinks than a path may follow.
    Loop,
}

/// Where a clicked path opens, decided off the UI thread.
enum Opened {
    Editor(EditorTarget),
    System(url::Url),
    /// An explicit hyperlink's file is not there.
    Missing(PathBuf),
}

impl FileLink {
    /// The absolute path this link names: `~/` under `home`, and a relative
    /// path under the pane's working directory. `None` when either is
    /// unknown.
    fn resolve(&self, home: Option<&Path>) -> Option<PathBuf> {
        let path = Path::new(&self.path);
        if let Ok(rest) = path.strip_prefix("~") {
            return Some(home?.join(rest));
        }
        if path.is_absolute() {
            return Some(path.to_owned());
        }
        let cwd = Path::new(self.cwd.as_deref()?);
        cwd.is_absolute().then(|| cwd.join(path))
    }
}

/// Symlinks followed while resolving one path, Linux's `MAXSYMLINKS`.
const MAX_SYMLINKS: usize = 40;

/// Whether `path` may name a share on another machine, which the system
/// would reach out to, credentials and all, merely to look at. On Windows
/// only a drive letter is known to be local: a UNC path, a device path, or
/// a verbatim one such as `\\?\GLOBALROOT\Device\Mup\…` can reach the
/// network. Elsewhere it is the automounter's `/net` host map.
fn remote(path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => {
            !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        }
        _ => cfg!(unix) && path.starts_with("/net"),
    }
}

/// `path` with every symlink resolved, one step at a time, so a link that
/// leads to another machine is refused before anything follows it, unlike
/// `canonicalize`.
fn real_path(path: &Path) -> Result<PathBuf, Unresolved> {
    let unread = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::NotFound => Unresolved::Missing,
        _ => Unresolved::Unreadable,
    };
    let mut resolved = PathBuf::new();
    let mut pending: Vec<_> = path
        .components()
        .map(|c| c.as_os_str().to_owned())
        .collect();
    pending.reverse();
    let mut followed = 0;
    while let Some(part) = pending.pop() {
        match Path::new(&part)
            .components()
            .next()
            .ok_or(Unresolved::Unreadable)?
        {
            Component::CurDir => continue,
            Component::ParentDir => {
                resolved.pop();
                continue;
            }
            // A root or prefix, from the path or an absolute link target,
            // starts over from there.
            Component::RootDir | Component::Prefix(_) => resolved.push(&part),
            Component::Normal(name) => resolved.push(name),
        }
        if remote(&resolved) {
            return Err(Unresolved::Remote);
        }
        if !std::fs::symlink_metadata(&resolved)
            .map_err(unread)?
            .is_symlink()
        {
            continue;
        }
        followed += 1;
        if followed > MAX_SYMLINKS {
            return Err(Unresolved::Loop);
        }
        let target = std::fs::read_link(&resolved).map_err(unread)?;
        resolved.pop();
        pending.extend(target.components().rev().map(|c| c.as_os_str().to_owned()));
    }
    Ok(resolved)
}

/// What a click on `path` opens, once symlinks are resolved: a plain folder
/// or a document itself, and otherwise the nearest folder holding it that
/// is not itself a bundle the system would launch. `None` when the path
/// does not exist or leads to another machine.
fn opened(path: &Path) -> Option<PathBuf> {
    let real = real_path(path).ok()?;
    let metadata = std::fs::metadata(&real).ok()?;
    let extension = real
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase());
    let opens = if metadata.is_dir() {
        // A folder with an extension may be a bundle the system launches.
        extension.is_none()
    } else {
        // An extensionless file, such as `Makefile`, opens as text.
        metadata.is_file()
            && !executable(&metadata)
            && extension.is_none_or(|extension| DOCUMENTS.contains(&extension.as_str()))
    };
    if opens {
        return Some(real);
    }
    // The folder holding `Tool.app/run.sh` is a bundle too.
    real.ancestors()
        .skip(1)
        .find(|folder| folder.extension().is_none())
        .map(Path::to_owned)
}

impl FileLink {
    /// A regular, non-executable local file for a background thumbnail job.
    /// Use the same symlink/network policy as the explicit file opener.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    pub(crate) fn thumbnail_path(&self) -> Option<PathBuf> {
        let home = crate::config::home().ok();
        let real = real_path(&self.resolve(home.as_deref())?).ok()?;
        let metadata = std::fs::metadata(&real).ok()?;
        (metadata.is_file() && !executable(&metadata) && metadata.len() <= 1024 * 1024 * 1024)
            .then_some(real)
    }

    /// Whether the path is there for a click to open. This reads the disk,
    /// so it runs off the UI thread.
    pub(crate) fn found(&self) -> bool {
        let home = crate::config::home().ok();
        self.resolve(home.as_deref())
            .is_some_and(|path| real_path(&path).is_ok())
    }
}

/// Whether a regular file carries an execute bit, which the system may honor
/// by running it.
#[cfg(unix)]
fn executable(metadata: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
}

/// Windows has no execute bit; what runs is chosen by extension.
#[cfg(not(unix))]
fn executable(_: &Metadata) -> bool {
    false
}

fn open_document<V: 'static>(path: PathBuf, cx: &mut Context<V>) {
    let found = cx
        .background_executor()
        .spawn(async move { url::Url::from_file_path(opened(&path)?).ok() });
    cx.spawn(async move |_, cx| {
        if let Some(url) = found.await {
            cx.update(|cx| cx.open_url(url.as_str()));
        }
    })
    .detach();
}

impl SheprdWindow {
    /// The row-local link of either kind under `position` in a pane. Paths
    /// count only on a pane this machine runs.
    pub(crate) fn local_link_at(&self, position: Point<Pixels>) -> Option<PaneLink> {
        if self.menu.page.is_some()
            || !self.live.surface_ready()
            || !self.bounds.contains(&position)
        {
            return None;
        }
        let (x, y) = self.drawn_position(position)?;
        let link = pane_link_at(
            self.live.surface.as_deref()?,
            x,
            y,
            self.cell_width,
            self.config.terminal.line_height(),
        )?;
        (!matches!(link.link.target, RowTarget::Path { .. }) || !self.selected_is_remote())
            .then_some(link)
    }

    /// The file path under `position`, with the directory it is relative to.
    #[cfg(test)]
    pub(crate) fn file_link_at(&self, position: Point<Pixels>) -> Option<FileLink> {
        self.file_link(self.local_link_at(position)?)
    }

    /// The file path `link` reads, with the directory it is relative to.
    pub(crate) fn file_link(&self, link: PaneLink) -> Option<FileLink> {
        let PaneLink { pane_id, link } = link;
        let RowTarget::Path {
            path,
            line,
            explicit,
        } = link.target
        else {
            return None;
        };
        let cwd = self.live.snapshot.as_ref().and_then(|snapshot| {
            let pane = snapshot.panes.iter().find(|pane| pane.pane_id == pane_id)?;
            pane.foreground_cwd.clone().or_else(|| pane.cwd.clone())
        });
        Some(FileLink {
            path,
            line,
            pane_id,
            cwd,
            explicit,
        })
    }

    /// Opens `path` with the system's default application under the same
    /// rule as a clicked path: a document itself, and otherwise the folder
    /// holding it, so an executable or a bundle is never launched. Checked
    /// on the background executor.
    pub(crate) fn open_in_system_app(&self, path: PathBuf, cx: &mut Context<Self>) {
        open_document(path, cx);
    }

    /// Opens the file `link` names, once a background check finds it there:
    /// in the terminal editor beside its pane when `in_editor` and the file
    /// is one an editor shows, and otherwise with the system's default
    /// application, or the folder holding it when it is not a known document.
    pub(crate) fn open_file_link(
        &mut self,
        link: FileLink,
        in_editor: bool,
        cx: &mut Context<Self>,
    ) {
        let pane = link.pane_id.clone();
        let selection_epoch = self.selection_epoch;
        let found = cx.background_executor().spawn(async move {
            let home = crate::config::home().ok();
            let path = link.resolve(home.as_deref())?;
            let real = match real_path(&path) {
                Ok(real) => real,
                // The system opens a missing file silently, so the click
                // on a link that promised one is answered here.
                Err(Unresolved::Missing) if link.explicit => return Some(Opened::Missing(path)),
                Err(_) => return None,
            };
            if in_editor
                && std::fs::metadata(&real)
                    .is_ok_and(|metadata| EditorTarget::editable(&real, &metadata))
            {
                let target = EditorTarget {
                    path: path.clone(),
                    line: link.line,
                };
                if crate::editor::command_line(&target, None, None).is_ok() {
                    return Some(Opened::Editor(target));
                }
            }
            url::Url::from_file_path(opened(&path)?)
                .ok()
                .map(Opened::System)
        });
        cx.spawn(async move |this, cx| {
            let Some(opened) = found.await else {
                tracing::debug!("Clicked file path not found");
                return;
            };
            // The window may have closed meanwhile; the file is no longer
            // asked for then.
            let _ = this.update(cx, |this, cx| {
                if this.selection_epoch != selection_epoch {
                    return;
                }
                match opened {
                    Opened::Editor(target) => {
                        if !this.open_link_in_core_editor(&target, &pane, cx) {
                            this.open_in_editor(&target, Some(&pane), cx);
                        }
                    }
                    Opened::System(url) => cx.open_url(url.as_str()),
                    Opened::Missing(path) => this.show_flash(
                        super::flash::Flash::warning(
                            crate::Error::LinkedFileMissing { path }.to_string(),
                        ),
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    /// Selects the file `link` names in the system file manager, once a
    /// background check finds it there. A missing file is answered with a
    /// flash, as an explicit open is.
    pub(crate) fn reveal_file_link(&mut self, link: FileLink, cx: &mut Context<Self>) {
        let selection_epoch = self.selection_epoch;
        let found = cx.background_executor().spawn(async move {
            let home = crate::config::home().ok();
            revealed(&link.resolve(home.as_deref())?)
        });
        cx.spawn(async move |this, cx| {
            let Some(found) = found.await else {
                tracing::debug!("Revealed file path not found");
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.selection_epoch != selection_epoch {
                    return;
                }
                match found {
                    Ok(real) => cx.reveal_path(&real),
                    Err(path) => this.show_flash(
                        super::flash::Flash::warning(
                            crate::Error::LinkedFileMissing { path }.to_string(),
                        ),
                        cx,
                    ),
                }
            });
        })
        .detach();
    }

    /// Saves a copy of the local file `link` names to a user-chosen path,
    /// under the same symlink and network-share checks as opening it.
    pub(crate) fn download_file_link(&mut self, link: FileLink, cx: &mut Context<Self>) {
        let selection_epoch = self.selection_epoch;
        let found = cx.background_executor().spawn(async move {
            let home = crate::config::home().ok();
            regular_file(&link.resolve(home.as_deref())?)
        });
        cx.spawn(async move |this, cx| {
            let Some(found) = found.await else {
                tracing::debug!("Downloaded file path is not a readable regular file");
                return;
            };
            let source = match found {
                Ok(real) => real,
                Err(path) => {
                    let _ = this.update(cx, |this, cx| {
                        if this.selection_epoch == selection_epoch {
                            this.show_flash(
                                super::flash::Flash::warning(
                                    crate::Error::LinkedFileMissing { path }.to_string(),
                                ),
                                cx,
                            );
                        }
                    });
                    return;
                }
            };
            let filename = crate::chat::view::viewer::assets::saved_name(&source);
            let directory = crate::chat::view::viewer::assets::downloads_dir();
            let picker = this
                .update(cx, |this, cx| {
                    (this.selection_epoch == selection_epoch)
                        .then(|| cx.prompt_for_new_path(&directory, Some(&filename)))
                })
                .ok()
                .flatten();
            let Some(picker) = picker else {
                return;
            };
            let dest = match picker.await {
                Ok(Ok(Some(dest))) => dest,
                Ok(Ok(None)) => return,
                Err(_) | Ok(Err(_)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.show_flash(
                            super::flash::Flash::warning(crate::i18n::fl!(
                                "chat-asset-no-save-dialog"
                            )),
                            cx,
                        );
                    });
                    return;
                }
            };
            let target = dest.clone();
            let result = cx
                .background_executor()
                .spawn(async move { copy_file_safely(&source, &target) })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => {
                    let name = crate::chat::view::viewer::assets::saved_name(&dest);
                    this.show_flash(
                        super::flash::Flash::success(crate::i18n::fl!(
                            "chat-asset-saved",
                            name = name
                        )),
                        cx,
                    );
                }
                Err(error) => {
                    tracing::warn!(kind = ?error.kind(), "Saving chat file failed");
                    this.show_flash(
                        super::flash::Flash::warning(crate::i18n::fl!(
                            "chat-asset-save-failed",
                            error = error.kind().to_string()
                        )),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    /// Copies the local file `link` names to the system pasteboard so it can
    /// be pasted into Finder, Slack, Mail, or another chat.
    pub(crate) fn copy_file_link(&mut self, link: FileLink, cx: &mut Context<Self>) {
        let selection_epoch = self.selection_epoch;
        let found = cx.background_executor().spawn(async move {
            let home = crate::config::home().ok();
            regular_file(&link.resolve(home.as_deref())?)
        });
        cx.spawn(async move |this, cx| {
            let Some(found) = found.await else {
                tracing::debug!("Copied file path is not a readable regular file");
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.selection_epoch != selection_epoch {
                    return;
                }
                let real = match found {
                    Ok(real) => real,
                    Err(path) => {
                        this.show_flash(
                            super::flash::Flash::warning(
                                crate::Error::LinkedFileMissing { path }.to_string(),
                            ),
                            cx,
                        );
                        return;
                    }
                };
                this.copy_file_to_clipboard(real, cx);
            });
        })
        .detach();
    }

    fn copy_file_to_clipboard(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        #[cfg(test)]
        {
            crate::window::clipboard::write::write_item(
                gpui::ClipboardItem {
                    entries: vec![gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
                        vec![path].into(),
                    ))],
                },
                cx,
            );
            self.show_flash(
                super::flash::Flash::success(crate::i18n::fl!("chat-file-copied")),
                cx,
            );
        }
        #[cfg(all(target_os = "macos", not(test)))]
        {
            if crate::window::clipboard::write::write_file_macos(&path) {
                self.show_flash(
                    super::flash::Flash::success(crate::i18n::fl!("chat-file-copied")),
                    cx,
                );
            } else {
                self.show_flash(
                    super::flash::Flash::warning(crate::i18n::fl!("chat-asset-copy-failed")),
                    cx,
                );
            }
        }
        #[cfg(all(target_os = "linux", not(test)))]
        {
            use crate::window::clipboard::write::{self, WriteOutcome};
            let view = cx.entity().downgrade();
            write::write_linux_ordered(
                cx,
                move || write::write_file_linux(&path),
                move |outcome, cx| {
                    let _ = view.update(cx, |this, cx| match outcome {
                        WriteOutcome::Written => {
                            this.show_flash(
                                super::flash::Flash::success(crate::i18n::fl!("chat-file-copied")),
                                cx,
                            );
                        }
                        WriteOutcome::Failed => {
                            this.show_flash(
                                super::flash::Flash::warning(crate::i18n::fl!(
                                    "chat-asset-copy-failed"
                                )),
                                cx,
                            );
                        }
                        WriteOutcome::Superseded => {}
                    });
                },
            );
        }
        #[cfg(all(not(any(target_os = "macos", target_os = "linux")), not(test)))]
        {
            crate::window::clipboard::write::write_item(
                gpui::ClipboardItem::new_string(path.display().to_string()),
                cx,
            );
            self.show_flash(
                super::flash::Flash::success(crate::i18n::fl!("chat-file-copied")),
                cx,
            );
        }
    }
}

/// Copies `source` to `target` without ever truncating `source` when `target`
/// is the same file (including hard links or symlink aliases). Copies through a
/// sibling temporary file and atomically renames it into place.
fn copy_file_safely(source: &Path, target: &Path) -> std::io::Result<()> {
    if same_file(source, target) {
        return Ok(());
    }
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut reader = std::fs::File::open(source)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(&mut reader, &mut temp)?;
    std::io::Write::flush(&mut temp)?;
    temp.as_file()
        .set_permissions(reader.metadata()?.permissions())?;
    temp.persist(target).map_err(|error| error.error)?;
    Ok(())
}

/// Whether `source` and `target` currently refer to the exact same underlying file.
fn same_file(source: &Path, target: &Path) -> bool {
    if source == target {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if let (Ok(src), Ok(dst)) = (std::fs::metadata(source), std::fs::metadata(target)) {
            return src.dev() == dst.dev() && src.ino() == dst.ino();
        }
        false
    }
    #[cfg(not(unix))]
    {
        if let (Ok(src), Ok(dst)) = (std::fs::canonicalize(source), std::fs::canonicalize(target)) {
            return src == dst;
        }
        false
    }
}

/// The real path of a regular file at `path`, or `Err(path)` when nothing is
/// there. `None` for directories, symlinks to shares, or unreadable paths.
fn regular_file(path: &Path) -> Option<Result<PathBuf, PathBuf>> {
    match real_path(path) {
        Ok(real) => std::fs::metadata(&real)
            .ok()
            .filter(Metadata::is_file)
            .map(|_| Ok(real)),
        Err(Unresolved::Missing) => Some(Err(path.to_owned())),
        Err(_) => None,
    }
}

/// The real path to select for `path`, or `Err(path)` when nothing is there.
/// `None` when it cannot be read, which is not worth a flash.
fn revealed(path: &Path) -> Option<Result<PathBuf, PathBuf>> {
    match real_path(path) {
        Ok(real) => Some(Ok(real)),
        Err(Unresolved::Missing) => Some(Err(path.to_owned())),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests;
