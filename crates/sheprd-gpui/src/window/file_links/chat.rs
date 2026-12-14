//! Local chat links and file cards share a destination, including the
//! thumbnail and the Open button. Terminal links keep their own policy.

use crate::{
    SheprdWindow,
    browser::{self, LocalFile, Location},
    config::FileTarget,
    i18n::fl,
    window::{
        FileLink, Flash,
        file_links::{executable, real_path, text::Document},
    },
};
use gpui::{AppContext as _, Context, Window};
use std::{
    io::Read as _,
    path::{Path, PathBuf},
};

enum Preview {
    Page(LocalFile),
    Image(PathBuf, crate::chat::visual::Drawn),
    Audio(std::fs::File),
    Text(Document),
}

fn preview(path: &Path, home: Option<&Path>, embedded: bool, attachment: bool) -> Option<Preview> {
    let real = real_path(path).ok()?;
    let meta = real.metadata().ok()?;
    if !meta.is_file() || executable(&meta) {
        return None;
    }
    if crate::chat::audio::supported(&real) && crate::chat::audio::supported(path) {
        return std::fs::File::open(real).ok().map(Preview::Audio);
    }
    if meta.len() <= 3 * 1024 * 1024
        && real
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "png" | "jpg" | "jpeg" | "gif" | "webp"
                )
            })
    {
        let mut bytes = Vec::new();
        std::fs::File::open(&real)
            .ok()?
            .take(meta.len())
            .read_to_end(&mut bytes)
            .ok()?;
        return crate::chat::visual::decode_file(bytes)
            .ok()
            .map(|image| Preview::Image(real, image));
    }
    if LocalFile::previews(&real, meta.len()) {
        if !embedded {
            return None;
        }
        let copy = crate::chat::page::attachment_preview(&real, meta.len()).ok()?;
        return LocalFile::from_attachment(&copy, real, home)
            .ok()
            .map(Preview::Page);
    }
    let ext = real
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let prose = [
        "txt", "text", "log", "csv", "tsv", "json", "jsonc", "yaml", "yml", "toml", "ini", "cfg",
        "conf", "diff", "patch", "rst",
    ];
    let source = [
        "", "c", "cc", "cpp", "cs", "css", "env", "go", "h", "hpp", "java", "js", "jsx", "kt",
        "lock", "mjs", "proto", "py", "rs", "scss", "sh", "sql", "swift", "tex", "ts", "tsx",
        "vue", "zig",
    ];
    if prose.contains(&ext.as_str()) || (attachment && source.contains(&ext.as_str())) {
        return Document::read(real).map(Preview::Text);
    }
    None
}

impl SheprdWindow {
    pub(crate) fn open_chat_link(
        &mut self,
        link: FileLink,
        attachment: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = !attachment && self.config.open_files_in == FileTarget::Editor;
        if link.line.is_some() {
            return self.open_file_link(link, editor, cx);
        }
        if self.toggle_attachment_audio(&link, cx)
            || self.chats.opening_file.as_ref() == Some(&link)
        {
            return;
        }
        self.chats.opening_file = Some(link.clone());
        cx.notify();
        let workspace = self.browser_key();
        let embedded = browser::embedded() && workspace.is_some();
        let epoch = self.selection_epoch;
        let session = self
            .chats
            .pane(&link.pane_id)
            .map(|pane| (pane.target.clone(), pane.session.since()));
        let found = cx.background_spawn(async move {
            let home = crate::config::home().ok();
            let destination = link
                .resolve(home.as_deref())
                .and_then(|path| preview(&path, home.as_deref(), embedded, attachment));
            (link, destination)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (link, destination) = found.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.chats.opening_file.as_ref() != Some(&link) {
                    return;
                }
                this.chats.opening_file = None;
                cx.notify();
                if this.selection_epoch != epoch
                    || this.browser_key() != workspace
                    || this.selected_is_remote()
                    || session.is_some_and(|(target, cursor)| {
                        !this
                            .chats
                            .pane(&link.pane_id)
                            .is_some_and(|pane| pane.is_current(&target, cursor))
                    })
                {
                    return;
                }
                match destination {
                    Some(Preview::Page(file)) => {
                        let Some((_, workspace)) = workspace else {
                            return;
                        };
                        if this
                            .open_agent_tab(
                                this.selected_endpoint,
                                &workspace,
                                None,
                                &Location::Local { file },
                                true,
                                window,
                                cx,
                            )
                            .is_none()
                        {
                            this.show_flash(Flash::warning(fl!("browser-too-many-tabs")), cx);
                        }
                    }
                    Some(Preview::Image(path, image)) => {
                        this.open_attachment_image(&link.pane_id, path, image, window, cx)
                    }
                    Some(Preview::Audio(file)) => this.play_attachment_audio(link, file, cx),
                    Some(Preview::Text(document)) => document.open(this, cx),
                    None => this.open_file_link(link, editor, cx),
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::browser::LocalFile;
    use crate::window::file_links::chat::{Preview, preview};
    use std::path::Path;

    #[test]
    fn browser_documents_are_distinct_from_assets_and_text() {
        for name in [
            "a.HTML",
            "a.htm",
            "a.xhtml",
            "a.pdf",
            "a.md",
            "a.markdown",
            "a.xml",
        ] {
            assert!(LocalFile::previews(Path::new(name), 1), "{name}");
            assert!(!LocalFile::previews(Path::new(name), u64::MAX));
        }
        for name in [
            "a.png", "a.svg", "a.avif", "a.mov", "a.mp4", "a.webm", "a.wav", "a.mp3", "a.css",
            "a.js", "a.zip", "a.woff", "a.txt", "a.xlsx",
        ] {
            assert!(!LocalFile::previews(Path::new(name), 1), "{name}");
        }
    }

    #[test]
    fn native_audio_decodes_the_real_attachment_without_opening_a_device() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sound.MP3");
        std::fs::write(
            &path,
            include_bytes!("../../../../../assets/sounds/done.mp3"),
        )
        .unwrap();
        let Some(Preview::Audio(file)) = preview(&path, None, true, true) else {
            panic!("expected audio")
        };
        let mut blocks = 0;
        crate::voice::stream::decode_file(std::io::BufReader::new(file), |_| {
            blocks += 1;
            true
        })
        .unwrap();
        assert!(blocks > 0);
        assert!(crate::chat::audio::supported(Path::new("clip.WAV")));
    }

    #[test]
    fn a_source_link_keeps_its_configured_opener_and_a_card_can_edit_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file.rs");
        std::fs::write(&path, "fn main() {}").unwrap();
        assert!(preview(&path, None, true, false).is_none());
        assert!(matches!(
            preview(&path, None, true, true),
            Some(Preview::Text(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn an_html_alias_cannot_make_an_executable_a_browser_page() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("script.html");
        std::fs::write(&path, "echo test").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let alias = dir.path().join("alias.html");
        symlink(path, &alias).unwrap();
        assert!(preview(&alias, None, true, true).is_none());
    }
}
