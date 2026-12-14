//! Caption formatting, pasteboard copy, and disk save actions for chat
//! pictures and file assets.

use crate::chat::visual::EncodedImage;
use crate::{SheprdWindow, i18n::fl, window::Flash};
use gpui::{AppContext as _, Context};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// Maximum length of the stem in a suggested download filename.
const MAX_STEM: usize = 64;

/// Splits a picture caption into its headline and optional detail text.
pub(crate) fn split_caption(caption: &str) -> Option<(&str, Option<&str>)> {
    let mut parts = caption.splitn(2, '\n');
    let first = parts.next().map(str::trim).unwrap_or("");
    let rest = parts.next().map(str::trim).filter(|text| !text.is_empty());
    match (first.is_empty(), rest) {
        (false, detail) => Some((first, detail)),
        (true, Some(detail)) => Some((detail, None)),
        (true, None) => None,
    }
}

/// A filesystem-safe filename derived from `caption`'s headline and
/// `extension` (without leading dot), falling back to `image.<extension>`.
pub(crate) fn suggested_image_name(caption: Option<&str>, extension: &str) -> String {
    let stem = caption
        .and_then(split_caption)
        .map(|(title, _)| slugify(title))
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "image".to_owned());
    format!("{stem}.{extension}")
}

/// Converts a headline into a short, portable filename stem.
fn slugify(text: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in text.chars() {
        if out.chars().count() >= MAX_STEM {
            break;
        }
        if ch.is_ascii_alphanumeric() {
            if dash && !out.is_empty() {
                out.push('-');
                if out.chars().count() >= MAX_STEM {
                    break;
                }
            }
            dash = false;
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() {
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// Default folder offered when saving a chat picture or file asset.
pub(crate) fn downloads_dir() -> PathBuf {
    if let Some(home) = sheprd_client::local_path::home_dir() {
        let downloads = home.join("Downloads"); // i18n: data
        if downloads.is_dir() {
            return downloads;
        }
        return home;
    }
    PathBuf::from(".")
}

/// Short display name for a saved destination path.
pub(crate) fn saved_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| path.display().to_string())
}

impl SheprdWindow {
    /// A transcript image may have come over the wire with no local path.
    pub(super) fn open_encoded_picture(
        &self,
        image: Arc<EncodedImage>,
        caption: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let copy = cx.background_spawn(async move {
            let name = suggested_image_name(caption.as_deref(), image.extension());
            crate::chat::page::write_preview(&image.bytes, &name)
        });
        cx.spawn(async move |this, cx| {
            let result = copy.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(path) => this.open_in_system_app(path, cx),
                Err(_) => this.show_flash(Flash::warning(fl!("chat-asset-copy-failed")), cx),
            });
        })
        .detach();
    }

    /// Copies `encoded` to the system pasteboard and confirms with a flash.
    pub(crate) fn copy_chat_image(&mut self, encoded: Arc<EncodedImage>, cx: &mut Context<Self>) {
        #[cfg(all(target_os = "linux", not(test)))]
        {
            use crate::window::clipboard::write::{self, WriteOutcome};
            let mime = encoded.mime();
            let bytes = encoded.bytes.clone();
            let view = cx.entity().downgrade();
            write::write_linux_ordered(
                cx,
                move || write::write_bytes_linux(mime, &bytes),
                move |outcome, cx| {
                    let _ = view.update(cx, |this, cx| match outcome {
                        WriteOutcome::Written => {
                            this.show_flash(Flash::success(fl!("chat-viewer-copied")), cx);
                        }
                        WriteOutcome::Failed => {
                            this.show_flash(Flash::warning(fl!("chat-asset-copy-failed")), cx);
                        }
                        WriteOutcome::Superseded => {}
                    });
                },
            );
        }
        #[cfg(not(all(target_os = "linux", not(test))))]
        {
            crate::window::clipboard::write::write_item(
                gpui::ClipboardItem::new_image(&encoded.to_gpui_image()),
                cx,
            );
            self.show_flash(Flash::success(fl!("chat-viewer-copied")), cx);
        }
    }

    /// Prompts for a save location and writes `encoded`'s bytes off the UI
    /// thread.
    pub(crate) fn download_chat_image(
        &mut self,
        encoded: Arc<EncodedImage>,
        caption: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let filename = suggested_image_name(caption.as_deref(), encoded.extension());
        let directory = downloads_dir();
        let picker = cx.prompt_for_new_path(&directory, Some(&filename));
        cx.spawn(async move |this, cx| {
            let path = match picker.await {
                Ok(Ok(Some(path))) => path,
                Ok(Ok(None)) => return,
                Err(_) | Ok(Err(_)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.show_flash(Flash::warning(fl!("chat-asset-no-save-dialog")), cx);
                    });
                    return;
                }
            };
            let target = path.clone();
            let result = cx
                .background_executor()
                .spawn(async move { std::fs::write(&target, &encoded.bytes) })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => {
                    let name = saved_name(&path);
                    this.show_flash(Flash::success(fl!("chat-asset-saved", name = name)), cx);
                }
                Err(error) => {
                    tracing::warn!(kind = ?error.kind(), "Saving chat picture failed");
                    this.show_flash(
                        Flash::warning(fl!(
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_caption_separates_headline_and_detail() {
        assert_eq!(
            split_caption("D · pill holds sort + filter"),
            Some(("D · pill holds sort + filter", None))
        );
        assert_eq!(
            split_caption("Variant A · glass pill\nMatches the viewer's buttons"),
            Some((
                "Variant A · glass pill",
                Some("Matches the viewer's buttons")
            ))
        );
        assert_eq!(
            split_caption("  \n  Detail only  "),
            Some(("Detail only", None))
        );
        assert_eq!(split_caption("   \n\t "), None);
    }

    #[test]
    fn suggested_image_name_sanitizes_caption_and_falls_back() {
        assert_eq!(
            suggested_image_name(Some("D · pill holds sort + filter\nExtra line"), "png"),
            "d-pill-holds-sort-filter.png"
        );
        assert_eq!(
            suggested_image_name(Some("../../etc/passwd"), "jpg"),
            "etc-passwd.jpg"
        );
        assert_eq!(
            suggested_image_name(Some("   ···   "), "webp"),
            "image.webp"
        );
        assert_eq!(suggested_image_name(None, "gif"), "image.gif");
        let long = "a".repeat(200);
        let name = suggested_image_name(Some(&long), "png");
        assert_eq!(name.len(), MAX_STEM + 4);
    }
}
