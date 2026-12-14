//! Native captures of the return hint and the suggestions list with
//! made-up suggestions; never reads or saves a person's own.
use crate::SheprdWindow;
use crate::suggestions::{Action, Kind, Suggestion, usage};
use anyhow::Result;
use gpui::{AnyWindowHandle, AsyncApp, WindowHandle, px, size};
use std::time::{Duration, SystemTime};

pub(crate) fn start(handle: WindowHandle<SheprdWindow>, cx: &mut gpui::App) {
    cx.spawn(async move |cx| match run(handle, cx).await {
        Ok(()) => {
            eprintln!("SUGGESTIONS native PASS");
            std::process::exit(0);
        }
        Err(error) => {
            eprintln!("SUGGESTIONS native FAIL: {error:#}");
            std::process::exit(1);
        }
    })
    .detach();
}

fn samples(now: SystemTime) -> Vec<Suggestion> {
    vec![
        crate::suggestions::view::away(
            Duration::from_secs(9 * 3600),
            crate::i18n::fl!("suggestions-away-prompt"),
            now,
        ),
        usage::suggestion(3.2, 0, now),
        Suggestion {
            key: "ci".into(),
            kind: Kind::Command,
            title: "Fix the failing checks on #2172".into(), // i18n: data
            reason: "CI failed overnight on two of your pull requests".into(), // i18n: data
            action: Action::Chat {
                agent: Some("codex".into()),
                prompt: "Look at the failing CI on #2172 and fix it".into(), // i18n: data
            },
            at: now,
            hidden_until: None,
        },
    ]
}

async fn run(handle: WindowHandle<SheprdWindow>, cx: &mut AsyncApp) -> Result<()> {
    handle.update(cx, |view, _, cx| {
        view.offer_suggestions(samples(SystemTime::now()), cx);
    })?;
    // i18n: data
    for (theme, light) in [("Catppuccin Mocha", false), ("Catppuccin Latte", true)] {
        handle.update(cx, |view, window, cx| -> Result<()> {
            view.config.theme = theme.into();
            view.theme = view.config.theme(light)?;
            window.resize(size(px(1280.), px(800.)));
            view.suggestions.returned = Some(crate::motion::now());
            cx.notify();
            Ok(())
        })??;
        capture(handle, if light { "bulb-light" } else { "bulb-dark" }, cx).await?;
    }
    handle.update(cx, |view, _, cx| view.open_suggestions(cx))?;
    capture(handle, "list", cx).await
}

async fn capture(handle: WindowHandle<SheprdWindow>, label: &str, cx: &mut AsyncApp) -> Result<()> {
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    AnyWindowHandle::from(handle).update(cx, |_, window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    })?;
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    #[cfg(feature = "mockup")]
    if let Some(dir) = std::env::var_os("HERDR_TEST_SUGGESTIONS_CAPTURE") {
        use anyhow::{Context as _, ensure};
        let path = std::path::PathBuf::from(dir).join(format!("suggestions-{label}.png"));
        ensure!(path.is_absolute(), "capture destination must be absolute");
        let image =
            AnyWindowHandle::from(handle).update(cx, |_, window, _| window.render_to_image())??;
        image
            .save(&path)
            .with_context(|| format!("save native suggestions capture {}", path.display()))?;
    }
    #[cfg(not(feature = "mockup"))]
    let _ = label;
    Ok(())
}
