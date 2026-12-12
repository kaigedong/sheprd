use super::*;
use crate::{config::RemoteConfig, sidebar::layout_tests::fixture_window};
use core::prelude::v1::test;
use gpui::{Entity, TestAppContext, VisualTestContext};
use sheprd_remote_control::control::{
    self, RelayState, RelayStatus, Request, Response, Status,
    sharing::{
        PreviewEntry, PreviewRole, ShareCard, ShareCreated, ShareHistory, ShareLink, ShareMode,
        SharePreview, ShareSummary,
    },
};
use std::path::Path;
use uuid::Uuid;

const PUBLIC_RELAY: &str = "https://public.relay.test";
const PRIVATE_RELAY: &str = "https://private.relay.test";
const UNSUPPORTED_RELAY: &str = "https://old.relay.test";

fn multi_relay_status() -> Status {
    let mut relays = BTreeMap::new();
    let mut public = RelayStatus::from(RelayState::Listening { rtt_ms: Some(15) });
    public.static_share_max_secs = Some(3600);
    relays.insert(PUBLIC_RELAY.into(), public);

    // Private relay has not cached static_share_max_secs yet, so the dialog
    // must probe it via Request::ShareRelayInfo.
    let mut private = RelayStatus::from(RelayState::Listening { rtt_ms: Some(10) });
    private.token = true;
    relays.insert(PRIVATE_RELAY.into(), private);

    relays.insert(
        UNSUPPORTED_RELAY.into(),
        RelayStatus::from(RelayState::Listening { rtt_ms: Some(25) }),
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
        relays,
        web: None,
    }
}

fn mock_static_daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    match request {
        Request::ShareList => Ok(Response::Shares { shares: Vec::new() }),
        Request::ShareRelayInfo { relay } => {
            let relay = relay.clone().unwrap_or_else(|| PUBLIC_RELAY.into());
            let static_share_max_secs = match relay.as_str() {
                PUBLIC_RELAY => Some(3600),
                PRIVATE_RELAY => Some(24 * 3600),
                _ => None,
            };
            Ok(Response::ShareRelayInfo {
                relay,
                static_share_max_secs,
            })
        }
        Request::SharePreview {
            pane,
            mode,
            history,
            include_tools,
            ..
        } => {
            let mut entries = Vec::new();
            if pane != "empty:pane" && (*mode == ShareMode::Static || *history == ShareHistory::All)
            {
                entries.push(PreviewEntry {
                    role: PreviewRole::User,
                    text: "Summarize the fix".into(),
                });
                if *include_tools {
                    entries.push(PreviewEntry {
                        role: PreviewRole::Tool,
                        text: "cargo test".into(),
                    });
                }
                entries.push(PreviewEntry {
                    role: PreviewRole::Agent,
                    text: "All tests pass.".into(),
                });
            }
            let total_entries = entries.len();
            Ok(Response::SharePreview(SharePreview {
                entries,
                truncated: false,
                total_entries,
                card: None,
            }))
        }
        Request::ShareCreate {
            pane,
            mode,
            history,
            include_tools,
            lifetime_secs,
            relay,
            ..
        } => {
            let relay = relay.clone().unwrap_or_else(|| PUBLIC_RELAY.into());
            let share_id = Uuid::new_v4();
            let link = if *mode == ShareMode::Static {
                format!("{relay}/share/#s.mocksecret")
            } else {
                format!("{relay}/share/#mocklive")
            };
            Ok(Response::ShareCreated(ShareCreated {
                share: ShareSummary {
                    share: share_id,
                    pane: pane.clone(),
                    mode: *mode,
                    history: if *mode == ShareMode::Static {
                        ShareHistory::All
                    } else {
                        *history
                    },
                    include_tools: *include_tools,
                    created_ms: 1_000,
                    expires_ms: 1_000 + lifetime_secs * 1_000,
                    grants: usize::from(*mode == ShareMode::Live),
                    relay,
                    card: ShareCard::None,
                    viewers: 0,
                },
                grant: Uuid::new_v4(),
                link: ShareLink::new(link),
            }))
        }
        Request::ShareRevoke { .. } => Ok(Response::Done),
        _ => Ok(Response::Done),
    }
}

fn static_window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (view, cx) = cx.add_window_view(fixture_window);
    let config = RemoteConfig {
        enabled: true,
        ..RemoteConfig::default()
    };
    cx.update(|_, cx| {
        Supervisor::fixture(cx, config.clone(), mock_static_daemon);
        Supervisor::set_health(
            cx,
            Health::Running(Box::new(multi_relay_status())),
            Some(Vec::new()),
        );
    });
    view.update(cx, |view, _| view.config.remote = config);
    (view, cx)
}

#[test]
fn static_presets_and_stepper_adapt_to_public_and_private_relay_caps() {
    use expiry::{length, static_presets, stepped_within};
    assert_eq!(
        static_presets(3600),
        vec![5 * 60, 15 * 60, 30 * 60, 60 * 60]
    );
    assert_eq!(
        static_presets(24 * 3600),
        vec![15 * 60, 60 * 60, 6 * 3600, 24 * 3600]
    );
    assert_eq!(static_presets(20 * 60), vec![5 * 60, 15 * 60, 20 * 60]);
    assert_eq!(stepped_within(3600, false, 3600), 55 * 60);
    assert_eq!(stepped_within(5 * 60, false, 3600), 5 * 60);
    assert_eq!(stepped_within(24 * 3600, true, 24 * 3600), 24 * 3600);
    let words = |secs| length(secs).replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(words(24 * 3600), "1 day");
    assert_eq!(words(3 * 24 * 3600), "3 days");
}

#[gpui::test]
fn static_snapshot_mode_respects_relay_limits_allows_shorter_times_and_deletes(
    cx: &mut TestAppContext,
) {
    let (view, cx) = static_window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session("w1:p1".into(), "Claude".into(), window, cx)
        })
    });
    cx.run_until_parked();

    // Start in Live mode with 6 hours, then switch to Static mode.
    // BTreeMap sorts relays: old.relay.test, private.relay.test, public.relay.test.
    view.update(cx, |view, cx| {
        view.pick_share_lifetime(Some(6 * 3600), cx);
        view.set_share_mode(ShareMode::Static, cx);
    });
    cx.run_until_parked();

    // First relay is UNSUPPORTED_RELAY -> cannot create static snapshot.
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert_eq!(dialog.selected_relay(), Some(UNSUPPORTED_RELAY));
        assert_eq!(dialog.selected_relay_static_max(), Some(None));
        assert!(!dialog.can_create());
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));

    // Cycle to PRIVATE_RELAY (24h max): probes via ShareRelayInfo, allows 24h or less.
    view.update(cx, |view, cx| view.cycle_share_relay(cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert_eq!(dialog.selected_relay(), Some(PRIVATE_RELAY));
        assert_eq!(dialog.selected_relay_static_max(), Some(Some(24 * 3600)));
        assert_eq!(dialog.max_lifetime_secs(), 24 * 3600);
        assert!(dialog.can_create());
    });

    view.update(cx, |view, cx| {
        view.pick_share_lifetime(Some(24 * 3600), cx);
    });
    assert_eq!(
        view.read_with(cx, |view, _| view
            .menu
            .remote_share
            .as_ref()
            .unwrap()
            .lifetime_secs),
        24 * 3600
    );

    // Cycle to PUBLIC_RELAY (1h max): 24h is automatically clamped down to 1h.
    view.update(cx, |view, cx| view.cycle_share_relay(cx));
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert_eq!(dialog.selected_relay(), Some(PUBLIC_RELAY));
        assert_eq!(dialog.max_lifetime_secs(), 3600);
        assert_eq!(dialog.lifetime_secs, 3600);
        assert!(dialog.can_create());
    });

    // Owner picks a shorter duration (15 min) and creates the static snapshot.
    view.update(cx, |view, cx| view.pick_share_lifetime(Some(15 * 60), cx));
    // The card shows the new expiry, so Create waits for its redraw.
    cx.run_until_parked();
    view.update(cx, |view, cx| view.create_share_link(cx));
    cx.run_until_parked();
    let share_id = view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        let created = dialog.created.as_ref().unwrap();
        assert_eq!(created.share.mode, ShareMode::Static);
        assert_eq!(
            created.share.expires_ms - created.share.created_ms,
            15 * 60 * 1000
        );
        assert!(created.link.expose().contains("#s."));
        assert!(Supervisor::is_pane_shared("w1:p1", cx));
        created.share.share
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));

    // Delete the snapshot early.
    view.update(cx, |view, cx| view.stop_share(share_id, cx));
    cx.run_until_parked();
    view.read_with(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.active.is_empty());
        assert!(!Supervisor::is_pane_shared("w1:p1", cx));
    });
}

#[gpui::test]
fn static_snapshot_refuses_empty_conversation(cx: &mut TestAppContext) {
    let (view, cx) = static_window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_share_session("empty:pane".into(), "Claude".into(), window, cx)
        })
    });
    cx.run_until_parked();

    view.update(cx, |view, cx| {
        view.cycle_share_relay(cx); // PRIVATE_RELAY
        view.set_share_mode(ShareMode::Static, cx);
    });
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        let dialog = view.menu.remote_share.as_ref().unwrap();
        assert!(dialog.mode_ready());
        assert!(
            !dialog.can_create(),
            "empty snapshot must not be uploadable"
        );
    });
}
