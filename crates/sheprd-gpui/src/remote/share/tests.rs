use super::*;
use crate::{config::RemoteConfig, sidebar::layout_tests::fixture_window};
use core::prelude::v1::test;
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_remote_control::control::{
    self, RelayState, RelayStatus, Request, Response, Status,
    sharing::{
        CardImage, PreviewEntry, PreviewRole, ShareCard, ShareCreated, ShareHistory, ShareLink,
        SharePreview, ShareSummary,
    },
};
use std::path::Path;
use uuid::Uuid;

fn fixture_status() -> Status {
    let mut relays = BTreeMap::new();
    relays.insert(
        "https://relay.example.test".into(),
        RelayStatus::from(RelayState::Listening { rtt_ms: Some(12) }),
    );
    Status {
        boot_id: String::new(),
        address_details: Default::default(),
        version: "0.1.0".into(),
        port: 7443,
        port_held_by: None,
        addresses: vec!["https://127.0.0.1:7443".into()],
        fingerprint: "AA:BB".into(),
        computer: "Studio".into(),
        herdr: true,
        chats: 1,
        devices: 0,
        connected: 0,
        github_asks: 0,
        voice_asks: 0,
        shares: Default::default(),
        web: None,
        relays,
    }
}

/// A card as a host sends it: a PNG in standard base64.
fn fixture_card() -> CardImage {
    use base64::{Engine, engine::general_purpose::STANDARD};
    CardImage {
        png: STANDARD.encode(b"\x89PNG\r\n\x1a\nfixture"),
        width: 1200,
        height: 630,
        token: "fixture-token".into(),
    }
}

fn mock_daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    match request {
        Request::ShareList => Ok(Response::Shares { shares: Vec::new() }),
        Request::SharePreview {
            history,
            include_tools,
            card,
            lifetime_secs,
            ..
        } => {
            let mut entries = Vec::new();
            if *history == ShareHistory::All {
                entries.push(PreviewEntry {
                    role: PreviewRole::User,
                    text: "Fix session reconnects".into(),
                });
                if *include_tools {
                    entries.push(PreviewEntry {
                        role: PreviewRole::Tool,
                        text: "Read stream.rs".into(),
                    });
                }
                entries.push(PreviewEntry {
                    role: PreviewRole::Agent,
                    text: "Moved the cursor guard ahead of the update.".into(),
                });
            }
            let total_entries = entries.len();
            Ok(Response::SharePreview(SharePreview {
                entries,
                truncated: false,
                total_entries,
                // A card says when the link expires, so it needs the lifetime.
                card: (*card != ShareCard::None && lifetime_secs.is_some()).then(fixture_card),
            }))
        }
        Request::ShareCreate {
            pane,
            mode,
            history,
            include_tools,
            card,
            card_token,
            lifetime_secs,
            relay,
            ..
        } => {
            let share_id = Uuid::new_v4();
            Ok(Response::ShareCreated(ShareCreated {
                share: ShareSummary {
                    share: share_id,
                    pane: pane.clone(),
                    mode: *mode,
                    history: *history,
                    include_tools: *include_tools,
                    created_ms: 1_000,
                    expires_ms: 1_000 + lifetime_secs * 1_000,
                    grants: 1,
                    relay: relay
                        .clone()
                        .unwrap_or_else(|| "https://relay.example.test".into()),
                    // Only the previewed card, named by its token, is published.
                    card: if card_token.as_deref() == Some("fixture-token") {
                        *card
                    } else {
                        ShareCard::None
                    },
                    viewers: 0,
                },
                grant: Uuid::new_v4(),
                link: ShareLink::new("https://relay.example.test/share/#encoded-fragment".into()),
            }))
        }
        Request::ShareRevoke { .. } => Ok(Response::Done),
        _ => Ok(Response::Done),
    }
}

fn window(
    cx: &mut TestAppContext,
    enabled: bool,
) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (view, cx) = cx.add_window_view(fixture_window);
    let config = RemoteConfig {
        enabled,
        ..RemoteConfig::default()
    };
    cx.update(|_, cx| {
        Supervisor::fixture(cx, config.clone(), mock_daemon);
        if enabled {
            Supervisor::set_health(
                cx,
                Health::Running(Box::new(fixture_status())),
                Some(Vec::new()),
            );
        }
    });
    view.update(cx, |view, _| view.config.remote = config);
    (view, cx)
}

#[gpui::test]
fn share_dialog_uses_d5_defaults_previews_creates_and_stops(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, true);
    let opened = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session("w1:p1".into(), "Codex".into(), window, cx)
        })
    });
    assert!(opened);
    cx.run_until_parked();

    // D5 defaults: FromNow, tools excluded, 1 hour, empty FromNow preview.
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::ShareSession));
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert_eq!(dialog.history, ShareHistory::FromNow);
        assert!(!dialog.include_tools);
        assert_eq!(dialog.lifetime_secs, 3600);
        assert_eq!(dialog.selected_relay(), Some("https://relay.example.test"));
        match &dialog.preview {
            PreviewState::Ready(preview) => assert_eq!(preview.total_entries, 0),
            other => panic!("expected Ready preview, got {other:?}"),
        }
    });

    // Switching to Entire conversation + Include tool text refreshes preview.
    view.update(cx, |view, cx| view.set_share_history(ShareHistory::All, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        match &dialog.preview {
            PreviewState::Ready(preview) => assert_eq!(preview.total_entries, 2),
            other => panic!("expected 2-entry preview, got {other:?}"),
        }
    });

    view.update(cx, |view, cx| view.set_share_tools(true, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        match &dialog.preview {
            PreviewState::Ready(preview) => assert_eq!(preview.total_entries, 3),
            other => panic!("expected 3-entry preview, got {other:?}"),
        }
    });

    // A command may have opened this dialog while its owner was typing.
    view.update(cx, |view, cx| {
        view.menu.opened_without_user_gesture = true;
        cx.notify();
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    cx.simulate_keystrokes("tab enter");
    view.read_with(cx, |view, cx| {
        assert!(!Supervisor::is_pane_shared("w1:p1", cx));
        assert!(view.menu.remote_share.as_ref().unwrap().created.is_none());
    });
    cx.simulate_keystrokes("f6");
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    crate::sidebar::layout_tests::press_enter(cx);
    cx.run_until_parked();
    let share_id = view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.created.is_some());
        assert_eq!(dialog.active.len(), 1);
        assert!(Supervisor::is_pane_shared("w1:p1", cx));
        dialog.active[0].share
    });

    // Stopping the share clears the active entry and header indicator.
    view.update(cx, |view, cx| view.stop_share(share_id, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.created.is_none());
        assert!(dialog.active.is_empty());
        assert!(!Supervisor::is_pane_shared("w1:p1", cx));
    });
}

#[gpui::test]
fn share_dialog_explains_when_remote_control_is_off(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    let opened = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session("w1:p1".into(), "Claude".into(), window, cx)
        })
    });
    assert!(opened);
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::ShareSession));
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(!dialog.enabled);
    });
}

#[test]
fn remote_share_cli_parses_shares_and_share_pane() {
    use crate::cli::{
        LaunchMode, LaunchOptions,
        control::{ControlCommand, RemoteCommand},
    };
    let shares = LaunchOptions::parse(["remote", "shares"]).unwrap();
    assert!(matches!(
        shares.mode,
        LaunchMode::Control(c) if matches!(c.command, ControlCommand::Remote(RemoteCommand::Shares))
    ));
    let share = LaunchOptions::parse(["remote", "share", "--pane", "w1:p2"]).unwrap();
    assert!(matches!(
        share.mode,
        LaunchMode::Control(c)
            if matches!(
                c.command,
                ControlCommand::Remote(RemoteCommand::Share { pane: Some(ref p) }) if p == "w1:p2"
            )
    ));
}

fn remote_ssh_target() -> RemoteTarget {
    use crate::chat::{Route, Surface};
    let target = chat::Target {
        endpoint: EndpointId::random(),
        existing: None,
        pane_id: "w1:p1".into(),
        route: Route::Ssh("m4max".into()),
        surface: Surface::Herdr,
    };
    RemoteTarget::from_chat(
        &target,
        "m4max".into(),
        ConnectTarget::Ssh {
            target: "m4max".into(),
            session: String::new(),
        },
    )
}

fn mock_host_delegated(
    _: &ConnectTarget,
    request: &HostRequest,
    _: &AtomicBool,
) -> Result<Option<HostResponse>, host::Error> {
    match request {
        HostRequest::Probe { pane, endpoint, .. } => {
            assert_eq!(pane, "w1:p1");
            assert!(endpoint.is_some());
            Ok(Some(HostResponse::Probe {
                relays: vec!["https://m4max-relay.example.test".into()],
                relay_static_max: BTreeMap::new(),
                active: Vec::new(),
                preview: Some(SharePreview {
                    entries: Vec::new(),
                    truncated: false,
                    total_entries: 0,
                    card: None,
                }),
                preview_error: None,
            }))
        }
        // Like a host from before link-preview cards: it draws none.
        HostRequest::Preview {
            endpoint,
            history,
            include_tools,
            ..
        } => {
            assert!(endpoint.is_some());
            let mut entries = Vec::new();
            if *history == ShareHistory::All {
                entries.push(PreviewEntry {
                    role: PreviewRole::User,
                    text: "Remote prompt".into(),
                });
                if *include_tools {
                    entries.push(PreviewEntry {
                        role: PreviewRole::Tool,
                        text: "Remote tool".into(),
                    });
                }
            }
            let total_entries = entries.len();
            Ok(Some(HostResponse::Preview(SharePreview {
                entries,
                truncated: false,
                total_entries,
                card: None,
            })))
        }
        HostRequest::Create {
            pane,
            endpoint,
            mode,
            history,
            include_tools,
            lifetime_secs,
            relay,
            ..
        } => {
            assert!(endpoint.is_some());
            Ok(Some(HostResponse::Created(ShareCreated {
                share: ShareSummary {
                    share: Uuid::new_v4(),
                    pane: pane.clone(),
                    mode: *mode,
                    history: *history,
                    include_tools: *include_tools,
                    created_ms: 2_000,
                    expires_ms: 2_000 + lifetime_secs * 1_000,
                    grants: 1,
                    relay: relay
                        .clone()
                        .unwrap_or_else(|| "https://m4max-relay.example.test".into()),
                    card: ShareCard::None,
                    viewers: 0,
                },
                grant: Uuid::new_v4(),
                link: ShareLink::new("https://m4max-relay.example.test/share/#remote".into()),
            })))
        }
        HostRequest::Revoke { .. } => Ok(Some(HostResponse::Done)),
        HostRequest::List => Ok(Some(HostResponse::List { shares: Vec::new() })),
    }
}

fn mock_host_unavailable(
    _: &ConnectTarget,
    _: &HostRequest,
    _: &AtomicBool,
) -> Result<Option<HostResponse>, host::Error> {
    Ok(None)
}

#[gpui::test]
fn remote_share_delegates_to_remote_host_even_when_local_remote_is_off(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    let remote = remote_ssh_target();
    let share_key = remote.share_key.clone();
    let opened = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session_with(
                "w1:p1".into(),
                "Claude".into(),
                Some(remote),
                mock_host_delegated,
                window,
                cx,
            )
        })
    });
    assert!(opened);
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.enabled);
        assert!(matches!(dialog.backend, ShareBackend::Delegated { .. }));
        assert_eq!(
            dialog.selected_relay(),
            Some("https://m4max-relay.example.test")
        );
    });

    view.update(cx, |view, cx| view.set_share_history(ShareHistory::All, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        match &dialog.preview {
            PreviewState::Ready(preview) => assert_eq!(preview.total_entries, 1),
            other => panic!("expected Ready preview, got {other:?}"),
        }
    });

    view.update(cx, |view, cx| view.create_share_link(cx));
    cx.run_until_parked();
    let share_id = view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert_eq!(
            dialog.created.as_ref().unwrap().link.expose(),
            "https://m4max-relay.example.test/share/#remote"
        );
        assert!(Supervisor::is_pane_shared(&share_key, cx));
        assert!(!Supervisor::is_pane_shared("w1:p1", cx));
        dialog.active[0].share
    });

    view.update(cx, |view, cx| view.stop_share(share_id, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.active.is_empty());
        assert!(!Supervisor::is_pane_shared(&share_key, cx));
    });
}

#[gpui::test]
fn remote_share_falls_back_to_local_daemon_when_remote_host_cannot_host(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, true);
    let remote = remote_ssh_target();
    let share_key = remote.share_key.clone();
    let opened = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session_with(
                "w1:p1".into(),
                "Codex".into(),
                Some(remote),
                mock_host_unavailable,
                window,
                cx,
            )
        })
    });
    assert!(opened);
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.enabled);
        assert!(matches!(dialog.backend, ShareBackend::Relayed { .. }));
        assert_eq!(dialog.selected_relay(), Some("https://relay.example.test"));
        assert!(matches!(dialog.preview, PreviewState::Ready(_)));
    });

    view.update(cx, |view, cx| view.create_share_link(cx));
    cx.run_until_parked();
    let share_id = view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert_eq!(dialog.active.len(), 1);
        assert_eq!(dialog.active[0].pane, share_key);
        assert!(Supervisor::is_pane_shared(&share_key, cx));
        assert!(!Supervisor::is_pane_shared("w1:p1", cx));
        dialog.active[0].share
    });

    view.update(cx, |view, cx| view.stop_share(share_id, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.active.is_empty());
        assert!(!Supervisor::is_pane_shared(&share_key, cx));
    });
}

const FALLBACK_SHARE_ID: Uuid = Uuid::from_u128(0x1111_2222_3333_4444_5555_6666_7777_8888);
const DELEGATED_SHARE_ID: Uuid = Uuid::from_u128(0x9999_aaaa_bbbb_cccc_dddd_eeee_ffff_0000);

fn mock_local_with_fallback_share(_: &Path, request: &Request) -> Result<Response, control::Error> {
    match request {
        Request::ShareList => Ok(Response::Shares {
            shares: vec![ShareSummary {
                share: FALLBACK_SHARE_ID,
                pane: "ssh:m4max/w1:p1".into(),
                mode: ShareMode::Live,
                history: ShareHistory::FromNow,
                include_tools: false,
                created_ms: 1_000,
                expires_ms: 4_600_000,
                grants: 1,
                relay: "https://relay.example.test".into(),
                card: ShareCard::None,
                viewers: 0,
            }],
        }),
        Request::ShareRevoke { share, .. } => {
            assert_eq!(
                *share, FALLBACK_SHARE_ID,
                "only local fallback shares should be revoked on the local daemon"
            );
            Ok(Response::Done)
        }
        other => mock_daemon(Path::new(""), other),
    }
}

fn mock_host_delegated_strict(
    _: &ConnectTarget,
    request: &HostRequest,
    _: &AtomicBool,
) -> Result<Option<HostResponse>, host::Error> {
    match request {
        HostRequest::Probe { .. } => Ok(Some(HostResponse::Probe {
            relays: vec!["https://m4max-relay.example.test".into()],
            relay_static_max: BTreeMap::new(),
            active: vec![ShareSummary {
                share: DELEGATED_SHARE_ID,
                pane: "w1:p1".into(),
                mode: ShareMode::Live,
                history: ShareHistory::FromNow,
                include_tools: false,
                created_ms: 2_000,
                expires_ms: 4_602_000,
                grants: 1,
                relay: "https://m4max-relay.example.test".into(),
                card: ShareCard::None,
                viewers: 0,
            }],
            preview: Some(SharePreview {
                entries: Vec::new(),
                truncated: false,
                total_entries: 0,
                card: None,
            }),
            preview_error: None,
        })),
        HostRequest::Revoke { share, .. } => {
            assert_eq!(
                *share, DELEGATED_SHARE_ID,
                "only remote-hosted shares should be revoked on the remote host"
            );
            Ok(Some(HostResponse::Done))
        }
        other => mock_host_delegated(&ConnectTarget::Local, other, &AtomicBool::new(false)),
    }
}

#[gpui::test]
fn delegated_dialog_keeps_existing_local_fallback_shares_and_routes_each_stop(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| {
        Supervisor::fixture(
            cx,
            RemoteConfig {
                enabled: true,
                ..RemoteConfig::default()
            },
            mock_local_with_fallback_share,
        );
        Supervisor::set_health(
            cx,
            Health::Running(Box::new(fixture_status())),
            Some(Vec::new()),
        );
    });
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        view.config.remote.enabled = true;
    });

    let remote = remote_ssh_target();
    let share_key = remote.share_key.clone();
    let opened = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session_with(
                "w1:p1".into(),
                "Claude".into(),
                Some(remote),
                mock_host_delegated_strict,
                window,
                cx,
            )
        })
    });
    assert!(opened);
    cx.run_until_parked();

    view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(matches!(dialog.backend, ShareBackend::Delegated { .. }));
        let ids: Vec<Uuid> = dialog.active.iter().map(|entry| entry.share).collect();
        assert_eq!(ids, vec![DELEGATED_SHARE_ID, FALLBACK_SHARE_ID]);
        assert!(Supervisor::is_pane_shared(&share_key, cx));
    });

    // Stopping the local fallback share routes to the local daemon and keeps
    // the remote-hosted share active.
    view.update(cx, |view, cx| view.stop_share(FALLBACK_SHARE_ID, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        let ids: Vec<Uuid> = dialog.active.iter().map(|entry| entry.share).collect();
        assert_eq!(ids, vec![DELEGATED_SHARE_ID]);
        assert!(Supervisor::is_pane_shared(&share_key, cx));
    });

    // Stopping the remote-hosted share routes to the remote host and clears
    // the indicator once no shares remain.
    view.update(cx, |view, cx| view.stop_share(DELEGATED_SHARE_ID, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.active.is_empty());
        assert!(!Supervisor::is_pane_shared(&share_key, cx));
    });
}

#[gpui::test]
fn share_dialog_card_choice_draws_its_preview_and_goes_with_the_link(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, true);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session("w1:p1".into(), "Claude".into(), window, cx)
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        // A link asks for the transcript card unless the owner picks another.
        assert_eq!(dialog.card, ShareCard::Transcript);
        assert!(dialog.card_image.is_some(), "the default card is drawn");
    });

    // Create waits for the chosen card's preview: sent now, the link would
    // go out without its image.
    view.update(cx, |view, cx| {
        view.set_share_card(ShareCard::Activity, cx);
        assert!(!view.menu.remote_share.as_ref().unwrap().card_ready());
        view.create_share_link(cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.created.is_none(), "nothing created while drawing");
        assert!(dialog.card_ready());
        assert!(dialog.card_image.is_some(), "the host's card is decoded");
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));

    view.update(cx, |view, cx| view.create_share_link(cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        let created = dialog.created.as_ref().unwrap();
        assert_eq!(created.share.card, ShareCard::Activity);
        assert_eq!(
            card::created_note(dialog, created),
            Some(crate::i18n::fl!(
                "remote-share-card-created",
                card = crate::i18n::fl!("remote-share-card-activity")
            ))
        );
    });
}

#[gpui::test]
fn a_host_without_cards_shows_none_and_says_why(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session_with(
                "w1:p1".into(),
                "Claude".into(),
                Some(remote_ssh_target()),
                mock_host_delegated,
                window,
                cx,
            )
        })
    });
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.set_share_card(ShareCard::Transcript, cx)
    });
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(matches!(dialog.preview, PreviewState::Ready(_)));
        assert!(dialog.card_image.is_none());
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));

    view.update(cx, |view, cx| view.create_share_link(cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        let created = dialog.created.as_ref().unwrap();
        assert_eq!(created.share.card, ShareCard::None);
        // The preview already said this host draws none; no card was sent,
        // so the relay is not blamed for leaving it out.
        assert_eq!(card::created_note(dialog, created), None);
    });
}

#[test]
fn only_a_png_card_decodes() {
    let mut preview = SharePreview {
        entries: Vec::new(),
        truncated: false,
        total_entries: 0,
        card: Some(fixture_card()),
    };
    assert!(card::decode(&preview).is_some());
    preview.card = Some(CardImage {
        png: "bm90IGEgcG5n".into(),
        width: 1200,
        height: 630,
        token: String::new(),
    });
    assert!(card::decode(&preview).is_none());
    preview.card = None;
    assert!(card::decode(&preview).is_none());
}

#[test]
fn every_expiry_has_its_own_words_and_the_longest_is_twelve_hours() {
    let labels: std::collections::BTreeSet<_> = expiry::LIFETIMES
        .iter()
        .map(|(secs, _)| expiry::length(*secs))
        .collect();
    assert_eq!(labels.len(), expiry::LIFETIMES.len());
    assert_eq!(
        expiry::LIFETIMES
            .iter()
            .map(|(secs, _)| secs / 60)
            .collect::<Vec<_>>(),
        [15, 60, 6 * 60, 12 * 60]
    );
}

#[test]
fn a_custom_length_steps_by_quarter_hours_within_bounds_and_reads_naturally() {
    use expiry::{MAX, length, stepped};
    assert_eq!(stepped(60 * 60, true), 75 * 60);
    assert_eq!(stepped(60 * 60, false), 45 * 60);
    // Off a step, it lands on the next one either way.
    assert_eq!(stepped(70 * 60, false), 60 * 60);
    assert_eq!(stepped(70 * 60, true), 75 * 60);
    assert_eq!(stepped(15 * 60, false), 15 * 60, "never below 15 min");
    assert_eq!(stepped(MAX, true), MAX, "never past 12 hours");
    // Fluent isolates its numbers; the words are what matter here.
    let words = |secs| length(secs).replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(words(45 * 60), "45 min");
    assert_eq!(words(60 * 60), "1 hour");
    assert_eq!(words(6 * 60 * 60), "6 hours");
    assert_eq!(words(150 * 60), "2 h 30 min");
}

#[gpui::test]
fn a_custom_length_is_kept_until_a_preset_is_picked(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, true);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session("w1:p1".into(), "Claude".into(), window, cx)
        })
    });
    cx.run_until_parked();
    let read = |view: &Entity<SheprdWindow>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| {
            let dialog = view.menu.remote_share.as_ref().unwrap();
            (dialog.lifetime_secs, dialog.custom_lifetime())
        })
    };
    assert_eq!(read(&view, cx), (60 * 60, false));
    view.update(cx, |view, cx| {
        view.pick_share_lifetime(None, cx);
        view.step_share_lifetime(true, cx);
        view.step_share_lifetime(true, cx);
    });
    assert_eq!(read(&view, cx), (90 * 60, true));
    // Stepping onto a preset's length stays custom while the stepper shows.
    view.update(cx, |view, cx| {
        view.step_share_lifetime(false, cx);
        view.step_share_lifetime(false, cx);
    });
    assert_eq!(read(&view, cx), (60 * 60, true));
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    view.update(cx, |view, cx| {
        view.pick_share_lifetime(Some(6 * 60 * 60), cx)
    });
    assert_eq!(read(&view, cx), (6 * 60 * 60, false));
    // The link asks for what was chosen, once its card is redrawn.
    cx.run_until_parked();
    view.update(cx, |view, cx| view.create_share_link(cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let created = view
            .menu
            .remote_share
            .as_ref()
            .unwrap()
            .created
            .as_ref()
            .unwrap();
        assert_eq!(
            created.share.expires_ms - created.share.created_ms,
            6 * 60 * 60 * 1000
        );
    });
}
