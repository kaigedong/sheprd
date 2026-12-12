//! What a message shows for things loaded only when asked: pages from HTML
//! fences and HTML files, pictures on the web, and the captions of pictures
//! herdr-acp adds after the message.

use super::{
    overlay::{attach_with, open, poll},
    visual::message,
    *,
};
use crate::SheprdWindow;
use crate::{
    browser::TabId,
    chat::{
        page::{self, ChatPage, PageKey},
        visual::VisualId,
    },
    config::HtmlRender,
};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, px};
use sheprd_chat_protocol::{Tool, ToolKind, ToolStatus};
use sheprd_client::ConnectTarget;

const BROWSER_COMPLETE: &str = r#"::browser-complete{title="Checked Studio app access"}"#;

#[test]
fn browser_completion_in_multiline_inline_code_stays_code() {
    use crate::chat::{
        prepared::{Body, Part},
        rich::{Block, Inline},
    };

    for ticks in ["`", "``"] {
        let text = format!("{ticks}\n{BROWSER_COMPLETE}\n{ticks}\n{BROWSER_COMPLETE}");
        let (prepared, shape) = message(&text);
        assert_eq!(
            shape,
            [
                format!("text:{BROWSER_COMPLETE}"),
                "browser-complete:Checked Studio app access".to_owned(),
            ]
        );
        let body = prepared.body(EntryId(1)).unwrap();
        let Body::Message(parts) = &*body else {
            panic!("expected a message")
        };
        assert!(matches!(&parts[0], Part::Rich(blocks)
            if matches!(&blocks[0], Block::Paragraph { content, .. }
                if matches!(&content[0], Inline::Text(source, style)
                    if style.code && source == BROWSER_COMPLETE))));
    }
}

#[gpui::test]
fn browser_completion_renders_a_finished_activity_with_its_title(cx: &mut TestAppContext) {
    use crate::chat::selection::{Cell, Region};

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, said(BROWSER_COMPLETE), cx);
    assert!(cx.debug_bounds("chat-browser-complete").is_some());
    let pane = chat_pane(&view, cx);
    view.read_with(cx, |view, _| {
        let document = view.chats.pane(&pane).unwrap().prepared.text();
        let key = document
            .key(EntryId(1), Region::Body(0), Cell::default())
            .unwrap();
        assert_eq!(
            document.segment(key).unwrap().text(),
            "Checked Studio app access"
        );
    });
}

#[test]
fn browser_completion_requires_a_complete_standalone_line_outside_code() {
    assert_eq!(
        message(&format!("Before\n{BROWSER_COMPLETE}\nAfter")).1,
        [
            "text:Before",
            "browser-complete:Checked Studio app access",
            "text:After"
        ]
    );
    assert_eq!(
        message(&format!("```\n{BROWSER_COMPLETE}\n```")).1,
        [format!("text:{BROWSER_COMPLETE}")]
    );
    for literal in [
        format!("{BROWSER_COMPLETE} in prose"),
        BROWSER_COMPLETE.trim_end_matches('}').to_owned(),
        r#"::browser-complete{title=""}"#.to_owned(),
    ] {
        assert_eq!(message(&literal).1, [format!("text:{literal}")]);
    }
}

#[test]
fn a_closed_html_fence_becomes_a_page_and_an_open_one_stays_code() {
    let (_, shape) = message("Here it is:\n```html\n<h1>Hi</h1>\n```\nEnjoy.");
    assert_eq!(shape, ["text:Here it is:", "page", "text:Enjoy."]);
    let (_, shape) = message("Here it is:\n```html\n<h1>Hi</h1>\n");
    assert_eq!(shape, ["text:Here it is:"]);
    let long = format!(
        "```html\n{}\n```",
        "x".repeat(crate::chat::prepared::MAX_PAGE + 1)
    );
    let (_, shape) = message(&long);
    assert!(!shape.contains(&"page".to_owned()), "too long to preview");
}

#[test]
fn an_agent_luau_fence_becomes_a_component_and_a_plain_one_stays_code() {
    let fence = "```sheprd-luau\nreturn sheprd.mod { view = function() end }\n```";
    let (_, shape) = message(&format!("Try it:\n{fence}\nDone."));
    assert_eq!(shape, ["text:Try it:", "luau", "text:Done."]);
    let (_, shape) = message("```luau\nlocal x = 1\n```");
    assert!(!shape.contains(&"luau".to_owned()), "plain Luau is code");
    let many = [fence; 5].join("\n");
    let (_, shape) = message(&many);
    assert_eq!(shape.iter().filter(|part| *part == "luau").count(), 4);
}

#[test]
fn picture_lines_load_on_request_or_name_what_follows() {
    let (prepared, shape) = message(
        "A chart:\n![chart](out/chart.png)\n![logo](https://example.com/logo.png)\n\
         See ![inline](a.png) here.\n![data](data:image/png;base64,AAAA)\n\
         ![odd](ftp://example.com/a.png)",
    );
    assert_eq!(
        shape,
        [
            "text:A chart:",
            "picture:chart",
            "remote:https://example.com/logo.png",
            "text:See ![inline](a.png) here. ![data](data:image/png;base64,AAAA) ![odd](ftp://example.com/a.png)",
        ]
    );
    let remote = VisualId::of("https://example.com/logo.png");
    assert!(!prepared.visuals.wants(remote), "nothing loads unasked");
}

/// The pane the fixture's agent runs in, which the chat stands in for.
fn chat_pane(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |view, _| {
        view.live.snapshot.as_ref().unwrap().agents[0]
            .pane_id
            .clone()
    })
}

fn said(text: &str) -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, text)];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

#[gpui::test]
fn a_web_picture_loads_only_once_asked(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    // Nothing listens there, so asking fails at once without the network.
    let url = "http://127.0.0.1:9/chart.png";
    let _stream = attach_with(&view, &program, said(&format!("![chart]({url})")), cx);
    let id = VisualId::of(url);
    let pane = chat_pane(&view, cx);
    let wants = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.chats.pane(&pane).unwrap().prepared.visuals.wants(id)
        })
    };
    assert!(!wants(cx));
    let load = cx.debug_bounds("chat-load-picture").unwrap();
    cx.simulate_click(load.center(), Modifiers::default());
    assert!(wants(cx));
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-load-picture").is_none());
}

#[gpui::test]
fn a_shown_page_lives_in_its_message_and_hides_back_to_its_card(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    view.update(cx, |view, _| {
        view.config.chat.render_html = HtmlRender::Default;
    });
    let _stream = attach_with(&view, &program, said("Look:\n```html\n<p>hi</p>\n```"), cx);
    assert!(cx.debug_bounds("chat-html-1").is_some());
    assert!(cx.debug_bounds("chat-show-page").is_some());
    assert!(cx.debug_bounds("chat-page").is_none());
    let card = cx.debug_bounds("chat-html-1").unwrap();
    // As if Show page had opened it: a real page needs a desktop.
    let pane = chat_pane(&view, cx);
    let key = PageKey {
        entry: EntryId(1),
        part: 1,
    };
    view.update(cx, |view, _| {
        let chat = view.chats.pane_mut(&pane).unwrap();
        chat.pages.push(ChatPage::new(key, TabId::panel(1)));
        chat.remeasure(key.entry);
    });
    poll(&view, &program, cx);
    // The list lays a row out again the frame after it is measured anew.
    poll(&view, &program, cx);
    let page = cx.debug_bounds("chat-page").unwrap();
    assert!(
        cx.debug_bounds("chat-html-1").is_none(),
        "in place of its card"
    );
    assert!(
        (page.top() - card.top()).abs() < px(page::PAGE_HEIGHT),
        "where it was"
    );
    assert!(
        page.size.height > px(page::PAGE_HEIGHT),
        "the page and its bar"
    );
    assert!(
        cx.debug_bounds("chat-rail").is_none()
            || page.right() < cx.debug_bounds("chat-rail").unwrap().left()
    );
    // The test window is shorter than the page, so its bar starts above
    // the list until the list scrolls to the top.
    view.update(cx, |view, _| {
        let chat = view.chats.pane(&pane).unwrap();
        chat.list.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: px(0.),
        });
        chat.glide.user_scrolled();
    });
    poll(&view, &program, cx);
    let hide = cx.debug_bounds("chat-hide-page").unwrap();
    assert!(hide.top() >= cx.debug_bounds("chat-view").unwrap().top());
    cx.simulate_click(hide.center(), Modifiers::default());
    assert!(view.read_with(cx, |view, _| {
        view.chats.pane(&pane).unwrap().pages.is_empty()
    }));
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-html-1").is_some());
}

#[gpui::test]
fn an_html_file_a_tool_wrote_offers_a_preview(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    let page = if cfg!(windows) {
        r"C:\work\index.html"
    } else {
        "/work/index.html"
    };
    transcript.entries = vec![Entry {
        id: EntryId(1),
        kind: EntryKind::Tool(Tool {
            call_id: "write".into(),
            content: Vec::new(),
            kind: ToolKind::Edit,
            locations: vec![page.into()],
            parent: None,
            started_ms: None,
            status: ToolStatus::Completed,
            title: "Write index.html".into(),
        }),
    }];
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    assert!(cx.debug_bounds("chat-show-page").is_some());
}

#[gpui::test]
fn a_live_page_fits_its_content_and_holds_its_result_for_a_click(cx: &mut TestAppContext) {
    use crate::browser::PostedFrom;
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    view.update(cx, |view, _| {
        view.config.chat.render_html = HtmlRender::Default;
    });
    let _stream = attach_with(&view, &program, said("Look:\n```html\n<p>hi</p>\n```"), cx);
    let pane = chat_pane(&view, cx);
    let key = PageKey {
        entry: EntryId(1),
        part: 1,
    };
    let id = TabId::panel(1);
    view.update(cx, |view, _| {
        let chat = view.chats.pane_mut(&pane).unwrap();
        chat.pages.push(ChatPage::new(key, id));
        chat.remeasure(key.entry);
    });
    let post = |body: &str, from: PostedFrom, cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.chat_page_posted(id, body, from, cx));
    };
    let height = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.chats.pane(&pane).unwrap().pages[0].height
        })
    };
    let composer = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let chat = view.chats.pane(&pane).unwrap();
            chat.composer.as_ref().unwrap().read(cx).text().to_string()
        })
    };

    post(r#"{"kind":"size","height":180.2}"#, PostedFrom::Preview, cx);
    assert_eq!(height(cx), 181.);
    poll(&view, &program, cx);
    poll(&view, &program, cx);
    let drawn = cx.debug_bounds("chat-page").unwrap();
    assert!(
        drawn.size.height > px(181.) && drawn.size.height < px(page::PAGE_HEIGHT),
        "the message fits the page: {drawn:?}"
    );
    post(r#"{"kind":"size","height":4}"#, PostedFrom::Preview, cx);
    assert_eq!(height(cx), page::MIN_HEIGHT);
    post(r#"{"kind":"size","height":90000}"#, PostedFrom::Preview, cx);
    assert_eq!(height(cx), page::MAX_HEIGHT);
    post(r#"{"kind":"size","height":200}"#, PostedFrom::Elsewhere, cx);
    assert_eq!(
        height(cx),
        page::MAX_HEIGHT,
        "a frame it embeds is not heard"
    );

    // A result waits on the page's bar, a newer in place of an older, and
    // reaches the message box only from the person's click.
    post(r#"{"kind":"size","height":150}"#, PostedFrom::Preview, cx);
    poll(&view, &program, cx);
    let sent = r#"{"kind":"send","summary":"Picked B","data":{"variant":"B"}}"#;
    post(sent, PostedFrom::Elsewhere, cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-page-add-result").is_none());
    post(sent, PostedFrom::Preview, cx);
    post(
        r#"{"kind":"send","summary":"Then C"}"#,
        PostedFrom::Preview,
        cx,
    );
    poll(&view, &program, cx);
    assert_eq!(composer(cx), "", "nothing is typed for the person");
    let add = cx.debug_bounds("chat-page-add-result").unwrap();
    cx.simulate_click(add.center(), Modifiers::default());
    assert_eq!(composer(cx), "The page sent a result: \"Then C\"");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-page-add-result").is_none());
}

/// A page out of view when its preview was due gets it once it shows
/// again, though its content, and so its height, never changes.
#[gpui::test]
fn a_page_that_laid_out_is_previewed_once_it_shows(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, said("Look:\n```html\n<p>hi</p>\n```"), cx);
    let pane = chat_pane(&view, cx);
    let key = PageKey {
        entry: EntryId(1),
        part: 1,
    };
    let (laid_out, loading) = (TabId::panel(1), TabId::panel(2));
    view.update(cx, |view, _| {
        let chat = view.chats.pane_mut(&pane).unwrap();
        chat.pages.push(ChatPage {
            sized: true,
            ..ChatPage::new(key, laid_out)
        });
        chat.pages
            .push(ChatPage::new(PageKey { part: 2, ..key }, loading));
    });
    let previewed = |cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            let pages = &view.chats.pane(&pane).unwrap().pages;
            (pages[0].previewed, pages[1].previewed)
        })
    };
    view.update(cx, |view, cx| view.preview_shown_chat_pages(&[], cx));
    assert_eq!(previewed(cx), (false, false), "nothing shows");
    view.update(cx, |view, cx| {
        view.preview_shown_chat_pages(&[laid_out, loading], cx);
    });
    assert_eq!(previewed(cx), (true, false), "only one that laid out");
}
