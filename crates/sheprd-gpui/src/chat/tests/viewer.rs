//! A picture in the conversation opens large on a click, and a click
//! anywhere or Escape closes it again.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::chat::visual::{Shown, VisualId};
use base64::Engine as _;
use gpui::{Modifiers, TestAppContext, point, px};
use sheprd_chat_protocol::{Author, Image};
use sheprd_client::ConnectTarget;
use std::io::Cursor;

fn png(width: u32, height: u32) -> Image {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(width, height, image::Rgba([30, 120, 200, 255]))
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    Image::new("image/png", data).unwrap()
}

fn with_picture(image: &Image) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![
        agent(1, "Here is the screenshot."),
        Entry {
            id: EntryId(2),
            kind: EntryKind::Image {
                author: Author::Agent,
                image: image.clone(),
                caption: None,
            },
        },
    ];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn a_clicked_picture_opens_large_and_closes(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let image = png(40, 30);
    let _stream = attach_with(&view, &program, with_picture(&image), cx);
    let id = VisualId::of(&image.data);
    wait_until(|| {
        poll(&view, &program, cx);
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            view.chats
                .panes()
                .next()
                .is_some_and(|pane| matches!(pane.prepared.visuals.shown(id), Shown::Ready(_)))
        })
    });
    poll(&view, &program, cx);
    let small = cx.debug_bounds("chat-visual").unwrap();
    assert!(cx.debug_bounds("chat-viewer").is_none());

    cx.simulate_click(small.center(), Modifiers::default());
    poll(&view, &program, cx);
    let chat = cx.debug_bounds("chat-view").unwrap();
    assert_eq!(cx.debug_bounds("chat-viewer").unwrap(), chat);
    assert!(cx.debug_bounds("chat-viewer-next").is_none());
    // A small picture grows, up to twice its size, to fill the chat.
    let large = cx.debug_bounds("chat-viewer-picture").unwrap();
    assert!(
        large.size.width > small.size.width,
        "{large:?} vs {small:?}"
    );
    assert!(large.size.width <= px(80.) + px(1.), "{large:?}");

    // A click anywhere closes it, after it has faded out.
    cx.simulate_click(chat.origin + point(px(4.), px(4.)), Modifiers::default());
    cx.executor().advance_clock(crate::motion::LEAVE * 2);
    cx.run_until_parked();
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-viewer").is_none());

    // While it shows, typing never reaches the composer hidden behind it.
    cx.simulate_click(small.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-viewer").is_some());
    cx.simulate_input("hidden");
    cx.simulate_keystrokes("enter");
    poll(&view, &program, cx);
    assert_eq!(composer_text(&view, cx), "");
    assert!(cx.debug_bounds("chat-viewer").is_some());

    // Escape closes it, and the keyboard is back on the composer.
    cx.simulate_keystrokes("escape");
    cx.executor().advance_clock(crate::motion::LEAVE * 2);
    cx.run_until_parked();
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-viewer").is_none());
    cx.simulate_input("back");
    assert_eq!(composer_text(&view, cx), "back");
}

fn composer_text(
    view: &gpui::Entity<crate::SheprdWindow>,
    cx: &mut gpui::VisualTestContext,
) -> String {
    view.read_with(cx, |view, cx| {
        let pane = view.chats.panes().next().unwrap();
        pane.composer
            .as_ref()
            .map(|input| input.read(cx).text().to_owned())
            .unwrap_or_default()
    })
}

#[gpui::test]
fn a_picture_in_another_pane_makes_its_pane_active(cx: &mut TestAppContext) {
    let (view, mut peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let image = png(40, 30);
    let _stream = attach_with(&view, &program, with_picture(&image), cx);
    // Input waits for the daemon's frame to match the window.
    selection::acknowledge_size(&view, cx);
    let id = VisualId::of(&image.data);
    wait_until(|| {
        poll(&view, &program, cx);
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            view.chats
                .panes()
                .next()
                .is_some_and(|pane| matches!(pane.prepared.visuals.shown(id), Shown::Ready(_)))
        })
    });
    poll(&view, &program, cx);
    // Another pane is the active one when the picture is clicked.
    let chat_pane = view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        snapshot.focused_pane_id = Some("elsewhere".into());
        view.chats.panes().next().unwrap().target.pane_id.clone()
    });
    let small = cx.debug_bounds("chat-visual").unwrap();
    cx.simulate_click(small.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-viewer").is_some());
    // The clicked chat's pane becomes the active one.
    let focus = std::iter::repeat_with(|| peer.request())
        .take(8)
        .find(|request| request["method"] == sheprd_client::Method::PaneFocus.as_str())
        .expect("a pane focus request");
    assert_eq!(focus["params"]["pane_id"], chat_pane.as_str());
}

#[gpui::test]
fn browse_message_and_tool_pictures(cx: &mut TestAppContext) {
    use sheprd_chat_protocol::{Tool, ToolContent, ToolKind, ToolStatus};

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let first = png(30, 20);
    let second = png(50, 20);
    let ids = [VisualId::of(&first.data), VisualId::of(&second.data)];
    let mut message = with_picture(&first);
    let ServerMessage::Snapshot { transcript, .. } = &mut message else {
        unreachable!()
    };
    transcript.entries.push(Entry {
        id: EntryId(3),
        kind: EntryKind::Tool(Tool {
            call_id: "read".into(),
            content: vec![
                ToolContent::Image { image: second },
                ToolContent::Image { image: first },
            ],
            kind: ToolKind::Read,
            locations: vec![],
            parent: None,
            started_ms: None,
            status: ToolStatus::Completed,
            title: "Read pictures".into(),
        }),
    });
    let _stream = attach_with(&view, &program, message, cx);
    wait_until(|| {
        poll(&view, &program, cx);
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            let pane = view.chats.panes().next().unwrap();
            ids.iter()
                .all(|id| matches!(pane.prepared.visuals.shown(*id), Shown::Ready(_)))
        })
    });
    poll(&view, &program, cx);
    let small = cx.debug_bounds("chat-visual").unwrap();
    cx.simulate_click(small.center(), Modifiers::default());
    poll(&view, &program, cx);
    cx.simulate_keystrokes("left left left");
    poll(&view, &program, cx);
    for (button, width) in [
        ("chat-viewer-previous", 60.),
        ("chat-viewer-next", 100.),
        ("chat-viewer-next", 60.),
        ("chat-viewer-next", 60.),
        ("chat-viewer-previous", 100.),
    ] {
        let control = cx.debug_bounds(button).unwrap();
        cx.simulate_click(control.center(), Modifiers::default());
        poll(&view, &program, cx);
        assert_eq!(
            cx.debug_bounds("chat-viewer-picture").unwrap().size.width,
            px(width)
        );
    }
    cx.simulate_keystrokes("right");
    poll(&view, &program, cx);
    assert_eq!(
        cx.debug_bounds("chat-viewer-picture").unwrap().size.width,
        px(60.)
    );
}

#[gpui::test]
fn captioned_picture_shows_caption_and_supports_copy_and_download(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let image = png(180, 120);
    let expected_bytes = base64::engine::general_purpose::STANDARD
        .decode(&image.data)
        .unwrap();
    let mut snapshot = with_picture(&image);
    let ServerMessage::Snapshot { transcript, .. } = &mut snapshot else {
        unreachable!()
    };
    transcript.entries[1] = Entry {
        id: EntryId(2),
        kind: EntryKind::Image {
            author: Author::Agent,
            image: image.clone(),
            caption: Some("D · pill holds sort + filter\nMatches the viewer's buttons".into()),
        },
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    let id = VisualId::of(&image.data);
    wait_until(|| {
        poll(&view, &program, cx);
        cx.run_until_parked();
        view.read_with(cx, |view, _| {
            view.chats
                .panes()
                .next()
                .is_some_and(|pane| matches!(pane.prepared.visuals.shown(id), Shown::Ready(_)))
        })
    });
    poll(&view, &program, cx);

    // Inline image shows its caption header above the picture.
    let caption = cx.debug_bounds("chat-visual-caption").unwrap();
    let card = cx.debug_bounds("chat-visual").unwrap();
    assert!(caption.top() >= card.top(), "{caption:?} vs {card:?}");

    // Inline copy button copies the image without opening the viewer.
    let inline_copy = cx.debug_bounds("chat-visual-copy").unwrap();
    cx.simulate_click(inline_copy.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-viewer").is_none());
    let copied = cx.read_from_clipboard().unwrap();
    match copied.entries() {
        [gpui::ClipboardEntry::Image(copied_image)] => {
            assert_eq!(copied_image.format, gpui::ImageFormat::Png);
            assert_eq!(copied_image.bytes, expected_bytes);
        }
        other => panic!("expected copied PNG image, got {other:?}"),
    }

    // Clicking the picture opens the viewer with its caption on top.
    cx.simulate_click(card.center(), Modifiers::default());
    poll(&view, &program, cx);
    let viewer_caption = cx.debug_bounds("chat-viewer-caption").unwrap();
    let viewer_picture = cx.debug_bounds("chat-viewer-picture").unwrap();
    assert!(
        viewer_caption.bottom() <= viewer_picture.top(),
        "caption sits above picture: {viewer_caption:?} vs {viewer_picture:?}"
    );

    // Clicking the caption does not close the viewer.
    cx.simulate_click(viewer_caption.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-viewer").is_some());

    let external = cx.debug_bounds("chat-viewer-external").unwrap();
    cx.simulate_click(external.center(), Modifiers::default());
    wait_until(|| {
        cx.run_until_parked();
        cx.opened_url().is_some()
    });
    let copy = url::Url::parse(&cx.opened_url().unwrap())
        .unwrap()
        .to_file_path()
        .unwrap();
    assert_eq!(std::fs::read(copy).unwrap(), expected_bytes);
    assert!(cx.debug_bounds("chat-viewer").is_some());

    // Viewer Copy button writes the image to the clipboard without closing.
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("cleared".into())));
    let copy_button = cx.debug_bounds("chat-viewer-copy").unwrap();
    cx.simulate_click(copy_button.center(), Modifiers::default());
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-viewer").is_some());
    match cx.read_from_clipboard().unwrap().entries() {
        [gpui::ClipboardEntry::Image(copied_image)] => {
            assert_eq!(copied_image.bytes, expected_bytes);
        }
        other => panic!("expected copied PNG image from viewer, got {other:?}"),
    }

    // Viewer Download button opens the save dialog and writes the bytes.
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("saved-mockup.png");
    let download_button = cx.debug_bounds("chat-viewer-download").unwrap();
    cx.simulate_click(download_button.center(), Modifiers::default());
    cx.run_until_parked();
    assert!(cx.did_prompt_for_new_path());
    let dest = saved.clone();
    cx.simulate_new_path_selection(move |_| Some(dest));
    wait_until(|| {
        cx.run_until_parked();
        saved.exists()
    });
    assert_eq!(std::fs::read(&saved).unwrap(), expected_bytes);

    // Keyboard shortcuts (Cmd/Super+C and Cmd/Super+S) also copy and save.
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("cleared".into())));
    cx.simulate_keystrokes("cmd-c");
    poll(&view, &program, cx);
    match cx.read_from_clipboard().unwrap().entries() {
        [gpui::ClipboardEntry::Image(copied_image)] => {
            assert_eq!(copied_image.bytes, expected_bytes);
        }
        other => panic!("expected copied PNG image via shortcut, got {other:?}"),
    }
    let saved_via_key = dir.path().join("saved-via-key.png");
    cx.simulate_keystrokes("cmd-s");
    cx.run_until_parked();
    assert!(cx.did_prompt_for_new_path());
    let dest = saved_via_key.clone();
    cx.simulate_new_path_selection(move |_| Some(dest));
    wait_until(|| {
        cx.run_until_parked();
        saved_via_key.exists()
    });
    assert_eq!(std::fs::read(&saved_via_key).unwrap(), expected_bytes);
}
