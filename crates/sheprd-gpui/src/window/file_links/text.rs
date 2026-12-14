//! Small UTF-8 attachments use the same native editing field as long-form chat.
// i18n: migrated

use crate::{
    SheprdWindow, actions,
    config::Theme,
    i18n::fl,
    multiline_input::{Changed, MultilineInput},
    window::{
        Flash,
        file_links::{executable, open_document, real_path},
    },
};
use gpui::{prelude::*, *};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::PathBuf,
};

// The wrapping field shapes the entire buffer on each edit.
const LIMIT: u64 = 128 * 1024;

#[derive(Clone)]
pub(super) struct Document {
    path: PathBuf,
    text: String,
    crlf: bool,
}

impl Document {
    pub(super) fn read(path: PathBuf) -> Option<Self> {
        let mut text = String::new();
        File::open(&path)
            .ok()?
            .take(LIMIT + 1)
            .read_to_string(&mut text)
            .ok()?;
        if text.len() as u64 > LIMIT || text.contains('\0') {
            return None;
        }
        let crlf = text.contains("\r\n");
        let original_len = text.len();
        if crlf {
            text = text.replace("\r\n", "\n");
        }
        if text.contains('\r') || (crlf && text.len() + text.matches('\n').count() != original_len)
        {
            return None;
        }
        Some(Self { path, text, crlf })
    }

    fn accepts(&self, text: &str) -> bool {
        let len = text.len() as u64;
        len <= LIMIT
            && !text.contains(['\0', '\r'])
            && (!self.crlf || len + text.matches('\n').count() as u64 <= LIMIT)
    }

    fn save(&self, text: &str) -> io::Result<()> {
        if !self.accepts(text) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let parent = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let bytes = if self.crlf {
            text.replace('\n', "\r\n")
        } else {
            text.to_owned()
        };
        if real_path(&self.path).as_ref() != Ok(&self.path) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let meta = self.path.symlink_metadata()?;
        if !meta.is_file() || executable(&meta) || meta.permissions().readonly() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut output = tempfile::NamedTempFile::new_in(parent)?;
        output.write_all(bytes.as_bytes())?;
        output.as_file().set_permissions(meta.permissions())?;
        output.as_file().sync_all()?;
        let current = Self::read(self.path.clone());
        if !current.is_some_and(|other| other.text == self.text && other.crlf == self.crlf) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        output.persist(&self.path).map_err(|e| e.error)?;
        Ok(())
    }

    pub(super) fn open(self, source: &SheprdWindow, cx: &mut Context<SheprdWindow>) {
        for handle in cx
            .windows()
            .into_iter()
            .filter_map(|window| window.downcast::<Editor>())
        {
            if handle
                .update(cx, |editor, window, _| {
                    if editor.document.path != self.path {
                        return false;
                    }
                    window.activate_window();
                    true
                })
                .unwrap_or(false)
            {
                return;
            }
        }
        let title = self.path.file_name().unwrap_or_default().to_string_lossy();
        let bounds = Bounds::centered(None, size(px(780.), px(580.)), cx);
        let options = crate::aux_window::options(bounds, size(px(400.), px(260.)), &title);
        let theme = source.theme.clone();
        let font = source.config.terminal.clone();
        let owner = cx.weak_entity();
        crate::opening::window(
            options,
            move |window, cx| {
                crate::taskbar::mark(window, cx);
                let input = cx.new(|cx| {
                    let mut input = MultilineInput::new(cx);
                    input.set_appearance(font, theme.clone(), cx);
                    input.set_fill(true, cx);
                    input.set_text_at(&self.text, 0, cx);
                    input
                });
                window.focus(&input.read(cx).focus.clone(), cx);
                let editor = cx.new(|cx: &mut Context<Editor>| {
                    cx.subscribe(&input, |this, _, _: &Changed, cx| {
                        this.record(cx);
                        cx.notify();
                    })
                    .detach();
                    Editor {
                        input,
                        history: [(self.text.clone(), 0)].into(),
                        revision: 0,
                        document: self,
                        theme,
                        saving: false,
                        quit_after_save: false,
                        prompting: false,
                        error: None,
                    }
                });
                let weak = editor.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    weak.update(cx, |editor, cx| editor.should_close(false, window, cx))
                        .unwrap_or(true)
                });
                editor
            },
            move |opened, cx| {
                if opened.is_err() {
                    let _ = owner.update(cx, |this, cx| {
                        this.show_flash(Flash::warning(fl!("chat-text-open-error")), cx)
                    });
                }
            },
            cx,
        );
    }
}

/// Ask about one file at a time. A discard resumes the quit and checks
/// every remaining editor again. Keeping the file open cancels the quit.
pub(crate) fn hold_editor_quit(cx: &mut App) -> bool {
    cx.windows()
        .into_iter()
        .filter_map(|window| window.downcast::<Editor>())
        .any(|handle| {
            handle
                .update(cx, |editor, window, cx| {
                    !editor.should_close(true, window, cx)
                })
                .unwrap_or(true)
        })
}

struct Editor {
    input: Entity<MultilineInput>,
    document: Document,
    history: std::collections::VecDeque<(String, usize)>,
    revision: usize,
    theme: Theme,
    saving: bool,
    quit_after_save: bool,
    prompting: bool,
    error: Option<String>,
}

impl Editor {
    fn record(&mut self, cx: &mut Context<Self>) {
        let input = self.input.read(cx);
        let Some((text, cursor)) = self.history.get(self.revision) else {
            return;
        };
        if text == input.text() {
            return;
        }
        // Restore the current revision before changing either undo or redo.
        if !self.document.accepts(input.text()) {
            self.error = Some(fl!("chat-text-edit-limit"));
            self.input
                .update(cx, |input, cx| input.set_text_at(text, *cursor, cx));
            return;
        }
        self.error = None;
        self.history.truncate(self.revision + 1);
        // At most 4 MiB per window, even for a large paste.
        if self.history.len() == 32 {
            self.history.pop_front();
        }
        self.history
            .push_back((input.text().to_owned(), input.selection().end));
        self.revision = self.history.len().saturating_sub(1);
    }

    fn undo(&mut self, redo: bool, cx: &mut Context<Self>) {
        let next = if redo {
            self.revision + 1
        } else {
            self.revision.saturating_sub(1)
        };
        if let Some((text, cursor)) = self.history.get(next) {
            self.revision = next;
            self.input
                .update(cx, |input, cx| input.set_text_at(text, *cursor, cx));
        }
    }

    fn dirty(&self, cx: &App) -> bool {
        self.input.read(cx).text() != self.document.text
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving || self.prompting || !self.dirty(cx) || self.input.read(cx).is_composing() {
            return;
        }
        self.saving = true;
        self.error = None;
        cx.notify();
        let document = self.document.clone();
        let text = self.input.read(cx).text().to_owned();
        let writing = cx.background_spawn(async move { document.save(&text).map(|()| text) });
        cx.spawn(async move |this, cx| {
            let result = writing.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                let quit = std::mem::take(&mut this.quit_after_save);
                match result {
                    Ok(text) => {
                        this.document.text = text;
                        if quit {
                            crate::machine::request_quit(cx);
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                        this.error = Some(fl!("chat-text-conflict"))
                    }
                    Err(error) => {
                        this.error = Some(fl!("chat-text-save-error", error = error.to_string()))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn should_close(&mut self, quit: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.saving {
            self.quit_after_save |= quit;
            return false;
        }
        if self.prompting {
            return false;
        }
        if !self.dirty(cx) {
            return true;
        }
        if quit {
            window.activate_window();
        }
        self.prompting = true;
        let answer = window.prompt(
            PromptLevel::Warning,
            &fl!("chat-text-close"),
            Some(&self.document.path.to_string_lossy()),
            &[
                PromptButton::cancel(fl!("chat-text-cancel")),
                PromptButton::new(fl!("chat-text-discard")),
            ],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let discard = answer.await == Ok(1);
            let _ = this.update_in(cx, |this, window, cx| {
                this.prompting = false;
                if discard {
                    window.remove_window();
                    if quit {
                        crate::machine::request_quit(cx);
                    }
                }
            });
        })
        .detach();
        false
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.should_close(false, window, cx) {
            window.remove_window();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        if self.input.read(cx).is_composing() {
            return;
        }
        match key.key.as_str() {
            "z" if actions::edit_modifiers(Modifiers {
                shift: false,
                ..key.modifiers
            }) =>
            {
                self.undo(key.modifiers.shift, cx)
            }
            "s" if actions::edit_modifiers(key.modifiers) => self.save(cx),
            "w" if actions::edit_modifiers(key.modifiers) => self.close(window, cx),
            "enter" | "tab"
                if !key.modifiers.platform && !key.modifiers.control && !key.modifiers.alt =>
            {
                let text = if key.key == "enter" { "\n" } else { "\t" };
                self.input.update(cx, |input, cx| {
                    input.replace_text_in_range(None, text, window, cx)
                });
            }
            _ => return,
        }
        cx.stop_propagation();
        window.prevent_default();
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let theme = &self.theme;
        let header = crate::titlebar::header(theme, window, move |window, cx| {
            let _ = weak.update(cx, |this, cx| this.close(window, cx));
        });
        let dirty = self.dirty(cx);
        let status = if self.saving {
            fl!("chat-text-saving")
        } else if dirty {
            fl!("chat-text-modified")
        } else {
            String::new()
        };
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.foreground))
            .text_sm()
            .on_key_down(cx.listener(Self::key))
            .children(header)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(self.document.path.display().to_string()),
                    )
                    .child(div().text_color(rgb(theme.subtext())).child(status))
                    .child(
                        div()
                            .id("text-external")
                            .debug_selector(|| "text-external".into())
                            .cursor_pointer()
                            .p_1()
                            .rounded_md()
                            .hover(|button| button.bg(rgb(theme.active)))
                            .aria_label(fl!("chat-file-outside"))
                            .child(crate::icons::icon(
                                "icons/external.svg",
                                16.,
                                theme.foreground,
                            ))
                            .on_click(cx.listener(|this, _, _, cx| {
                                open_document(this.document.path.clone(), cx)
                            })),
                    )
                    .child(
                        div()
                            .id("save-file")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(theme.active))
                            .child(fl!("chat-text-save"))
                            .when(dirty && !self.saving, |button| {
                                button
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.save(cx)))
                            })
                            .when(!dirty || self.saving, |button| button.opacity(0.5)),
                    ),
            )
            .when_some(self.error.clone(), |root, error| {
                root.child(div().px_4().py_2().child(error))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p_4()
                    .bg(rgb(theme.background))
                    .child(self.input.clone()),
            );
        crate::titlebar::frame(window, theme.active, false, root)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::window::file_links::{
        FileLink, real_path,
        text::{Document, Editor, LIMIT},
    };
    use gpui::{TestAppContext, VisualTestContext};
    use std::fs;

    #[test]
    fn save_respects_newlines_and_refuses_an_external_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.txt");
        fs::write(&path, "old\r\n").unwrap();
        let doc = Document::read(real_path(&path).unwrap()).unwrap();
        assert_eq!(doc.text, "old\n");
        assert!(doc.accepts(&"\n".repeat(LIMIT as usize / 2)));
        assert!(!doc.accepts(&"\n".repeat(LIMIT as usize / 2 + 1)));
        assert!(!doc.accepts("invalid\0"));
        doc.save("café\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "café\r\n");
        assert_eq!(
            doc.save("stale").unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), "café\r\n");
    }

    #[test]
    fn binary_mixed_and_large_files_stay_out_of_the_editor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.txt");
        for bytes in [
            vec![0xff],
            vec![0],
            b"a\r\nb\n".to_vec(),
            vec![b'a'; LIMIT as usize + 1],
        ] {
            fs::write(&path, bytes).unwrap();
            assert!(Document::read(path.clone()).is_none());
        }
    }

    #[gpui::test]
    fn quitting_prompts_for_each_dirty_editor_and_cancel_keeps_the_draft(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (view, main) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
        for name in ["one.txt", "two.txt"] {
            let path = dir.path().join(name);
            fs::write(&path, "saved").unwrap();
            let doc = Document::read(path).unwrap();
            main.update(|_, cx| view.update(cx, |view, cx| doc.open(view, cx)));
            main.run_until_parked();
        }
        assert!(!main.update(|_, cx| crate::window::hold_editor_quit(cx)));
        let editors = main
            .windows()
            .into_iter()
            .filter_map(|handle| handle.downcast::<Editor>())
            .collect::<Vec<_>>();
        assert_eq!(editors.len(), 2);
        for handle in &editors {
            let mut editor = VisualTestContext::from_window((*handle).into(), main);
            editor.simulate_input("draft ");
        }
        // Quit can be dispatched while the editor window is itself borrowed.
        let mut active = VisualTestContext::from_window(editors[0].into(), main);
        active.update(|_, cx| crate::machine::request_quit(cx));
        active.run_until_parked();
        assert!(active.has_pending_prompt());
        active.simulate_prompt_answer(&crate::i18n::fl!("chat-text-discard"));
        active.run_until_parked();
        assert_eq!(main.windows().len(), 2);
        assert!(main.has_pending_prompt());
        main.simulate_prompt_answer(&crate::i18n::fl!("chat-text-cancel"));
        main.run_until_parked();
        assert!(!main.has_pending_prompt());
        main.update(|_, cx| {
            let remaining = editors
                .iter()
                .find_map(|handle| handle.read(cx).ok())
                .unwrap();
            assert_eq!(remaining.input.read(cx).text(), "draft saved");
        });
        for name in ["one.txt", "two.txt"] {
            assert_eq!(fs::read_to_string(dir.path().join(name)).unwrap(), "saved");
        }
    }

    #[gpui::test]
    fn chat_text_link_opens_an_editable_window_and_saves_to_disk(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("note.txt");
        fs::write(&path, "second").unwrap();
        let (view, main) = cx.add_window_view(crate::sidebar::layout_tests::fixture_window);
        main.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_chat_link(
                    FileLink {
                        path: path.to_str().unwrap().into(),
                        line: None,
                        cwd: None,
                        pane_id: "w1:p1".into(),
                        explicit: true,
                    },
                    true,
                    window,
                    cx,
                );
                assert!(view.chats.opening_file.is_some());
            })
        });
        main.run_until_parked();
        assert!(main.update(|_, cx| view.read(cx).chats.opening_file.is_none()));
        let handle = main
            .windows()
            .into_iter()
            .find_map(|handle| handle.downcast::<Editor>())
            .unwrap();
        let mut editor = VisualTestContext::from_window(handle.into(), main);
        let outside = editor.debug_bounds("text-external").unwrap();
        editor.simulate_click(outside.center(), gpui::Modifiers::default());
        editor.run_until_parked();
        let opened = url::Url::parse(&editor.opened_url().unwrap())
            .unwrap()
            .to_file_path()
            .unwrap();
        assert_eq!(opened.canonicalize().unwrap(), path.canonicalize().unwrap());
        editor.simulate_input("first");
        editor.simulate_keystrokes("enter");
        editor.simulate_input("x");
        editor.write_to_clipboard(gpui::ClipboardItem::new_string(
            "a".repeat(LIMIT as usize + 1),
        ));
        editor.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-a cmd-v"
        } else {
            "ctrl-a ctrl-v"
        });
        editor.run_until_parked();
        main.update(|_, cx| {
            let editor = handle.read(cx).unwrap();
            assert!(editor.error.is_some());
            assert_eq!(editor.input.read(cx).text(), "first\nxsecond");
        });
        editor.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-z"
        } else {
            "ctrl-z"
        });
        editor.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-s"
        } else {
            "ctrl-s"
        });
        editor.run_until_parked();
        assert_eq!(fs::read_to_string(&path).unwrap(), "first\nsecond");
        editor.simulate_input("unsaved");
        editor.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-w"
        } else {
            "ctrl-w"
        });
        assert!(editor.has_pending_prompt());
        editor.simulate_prompt_answer(&crate::i18n::fl!("chat-text-cancel"));
        editor.run_until_parked();
        assert_eq!(main.windows().len(), 2);
        assert_eq!(fs::read_to_string(&path).unwrap(), "first\nsecond");
    }
}
