use super::{super::selection::acknowledge_size, *};
use gpui::{Modifiers, px, size};
use sheprd_chat_protocol::{
    Agent, Choice, ConfigOption, Harnesses, OptionCategory, OptionKind, Usage,
};

/// When the last setting almost fits, it stays on the first line and
/// truncates its label rather than wrapping onto a line of its own.
#[gpui::test]
fn settings_stay_on_one_line_when_they_fit(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![agent(1, "Looking.")];
    transcript.usage = Some(Usage {
        used: 69_500,
        size: 1_000_000,
        cost: None,
    });
    transcript.options = [
        ("model", OptionCategory::Model, "Opus 5.5"),
        ("effort", OptionCategory::ThoughtLevel, "Auto"),
        ("mode", OptionCategory::Mode, "Bypass Permissions"),
    ]
    .into_iter()
    .map(|(id, category, name)| ConfigOption {
        id: id.into(),
        category,
        name: id.into(),
        description: None,
        kind: OptionKind::Select {
            choices: vec![
                Choice {
                    id: "selected".into(),
                    name: name.into(),
                    description: None,
                    group: None,
                },
                Choice {
                    id: "other".into(),
                    name: "Other".into(),
                    description: None,
                    group: None,
                },
            ],
            current: "selected".into(),
        },
    })
    .collect();
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    for mode in [
        ChatLayoutMode::Timeline,
        ChatLayoutMode::Document,
        ChatLayoutMode::Cards,
        ChatLayoutMode::IA,
    ] {
        switch(&view, mode, cx);
        view.update(cx, |view, cx| {
            view.config.chat.max_width = 900;
            cx.notify();
        });
        poll(&view, &program, cx);
        let attach = cx.debug_bounds("chat-attach").unwrap();
        let mode_setting = cx.debug_bounds("chat-setting-mode").unwrap();
        let usage = cx.debug_bounds("chat-usage").unwrap();
        assert!(
            mode_setting.top() < attach.bottom(),
            "{mode:?}: the settings stay on the first line"
        );
        assert!(
            mode_setting.right() <= usage.left(),
            "{mode:?}: the last setting truncates short of usage"
        );
    }
}

/// With agent switcher, model, effort, mode, and auto-accepting all present
/// alongside a 6-digit usage readout and Stop, every control stays on one line
/// inside the default 800px reading column.
#[gpui::test]
fn agent_picker_and_auto_accepting_fit_on_one_line_at_default_width(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Antigravity");
    transcript.status = Status::Working;
    transcript.auto_accept = true;
    transcript.entries = vec![agent(1, "Looking.")];
    transcript.harnesses = Some(Harnesses {
        available: vec![Agent::Claude, Agent::Codex],
        current: Some(Agent::Claude),
    });
    transcript.usage = Some(Usage {
        used: 185_400,
        size: 1_000_000,
        cost: None,
    });
    transcript.options = [
        ("model", OptionCategory::Model, "Gemini 4 Neon"),
        ("effort", OptionCategory::ThoughtLevel, "High"),
        ("mode", OptionCategory::Mode, "Auto"),
    ]
    .into_iter()
    .map(|(id, category, name)| ConfigOption {
        id: id.into(),
        category,
        name: id.into(),
        description: None,
        kind: OptionKind::Select {
            choices: vec![Choice {
                id: "selected".into(),
                name: name.into(),
                description: None,
                group: None,
            }],
            current: "selected".into(),
        },
    })
    .collect();
    let _stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot {
            cursor: cursor(1, 0),
            transcript: Box::new(transcript),
        },
        cx,
    );
    cx.simulate_resize(size(px(1400.), px(900.)));
    cx.run_until_parked();
    acknowledge_size(&view, cx);
    for mode in [
        ChatLayoutMode::Timeline,
        ChatLayoutMode::Document,
        ChatLayoutMode::Cards,
        ChatLayoutMode::IA,
    ] {
        switch(&view, mode, cx);
        view.update(cx, |view, cx| {
            view.config.chat.max_width = 1000;
            cx.notify();
        });
        poll(&view, &program, cx);
        let wide_model = cx.debug_bounds("chat-setting-model").unwrap().size.width;
        let wide_effort = cx.debug_bounds("chat-setting-effort").unwrap().size.width;
        let wide_mode = cx.debug_bounds("chat-setting-mode").unwrap().size.width;

        view.update(cx, |view, cx| {
            view.config.chat.max_width = 800;
            cx.notify();
        });
        poll(&view, &program, cx);
        let options = cx.debug_bounds("chat-settings-options").unwrap();
        let stop = cx.debug_bounds("chat-stop").unwrap();
        let usage = cx.debug_bounds("chat-usage").unwrap();
        let auto_accept = cx.debug_bounds("chat-auto-accept").unwrap();
        let attach = cx.debug_bounds("chat-attach").unwrap();
        assert_eq!(
            options.size.height, attach.size.height,
            "{mode:?}: one line"
        );
        for selector in [
            "chat-attach",
            "chat-agent-picker",
            "chat-setting-model",
            "chat-setting-effort",
            "chat-setting-mode",
            "chat-auto-accept",
            "chat-usage",
        ] {
            let control = cx.debug_bounds(selector).unwrap();
            assert!(
                (control.center().y - stop.center().y).abs() <= px(1.),
                "{mode:?}: {selector} stays on the same line"
            );
        }
        assert!(
            auto_accept.right() <= options.right(),
            "{mode:?}: auto-accepting fits without scrolling ({auto_accept:?} vs {options:?})"
        );
        assert!(options.right() <= usage.left(), "{mode:?}: clear of usage");

        // Under headless monospace metrics (or a narrower native pane), the
        // long model button yields width before short labels like High or
        // Auto, every control stays on one line, and controls remain clickable.
        let model_at_800 = cx.debug_bounds("chat-setting-model").unwrap();
        let effort_at_800 = cx.debug_bounds("chat-setting-effort").unwrap().size.width;
        let mode_at_800 = cx.debug_bounds("chat-setting-mode").unwrap().size.width;
        let model_shrink = wide_model - model_at_800.size.width;
        let effort_shrink = wide_effort - effort_at_800;
        let mode_shrink = wide_mode - mode_at_800;
        assert!(
            model_shrink > effort_shrink && model_shrink > mode_shrink,
            "{mode:?}: model should yield width first at 800px (model -{model_shrink:?}, effort -{effort_shrink:?}, mode -{mode_shrink:?})"
        );
        cx.simulate_click(model_at_800.center(), Modifiers::default());
        poll(&view, &program, cx);
        assert!(
            cx.debug_bounds("chat-menu").is_some(),
            "{mode:?}: clicking model opens its menu inside the single-line row"
        );
        // Close menu before checking the next layout.
        cx.simulate_click(model_at_800.center(), Modifiers::default());
        poll(&view, &program, cx);

        view.update(cx, |view, cx| {
            view.config.chat.max_width = 620;
            cx.notify();
        });
        poll(&view, &program, cx);
        let squeezed_options = cx.debug_bounds("chat-settings-options").unwrap();
        let squeezed_stop = cx.debug_bounds("chat-stop").unwrap();
        let squeezed_usage = cx.debug_bounds("chat-usage").unwrap();
        assert_eq!(
            squeezed_options.size.height, attach.size.height,
            "{mode:?}: squeezed row stays one line"
        );
        assert!(
            squeezed_options.right() <= squeezed_usage.left(),
            "{mode:?}: squeezed options stay clear of usage"
        );
        for selector in [
            "chat-setting-model",
            "chat-setting-effort",
            "chat-setting-mode",
            "chat-auto-accept",
        ] {
            let control = cx.debug_bounds(selector).unwrap();
            assert!(
                (control.center().y - squeezed_stop.center().y).abs() <= px(1.),
                "{mode:?}: squeezed {selector} stays on the same line"
            );
        }
    }
}
