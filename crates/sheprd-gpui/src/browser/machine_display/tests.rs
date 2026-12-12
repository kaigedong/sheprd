#![allow(clippy::unwrap_used)]

use super::{
    LocalMachineDisplays, RfbInput, RfbSession, frame_bounds, frame_point, map_keystroke,
    sync_modifiers,
};
use crate::{
    SheprdWindow,
    browser::{Location, Scope, Store, Tab},
    machine::Name,
    sidebar::layout_tests::{fixture_window, full_draw},
};
use gpui::{
    AppContext as _, Bounds, Context, Entity, IntoElement, Keystroke, Modifiers, MouseButton,
    Render, TestAppContext, Window, point, px, size,
};
use gpui::{ParentElement as _, Styled as _};
use std::{
    io::{Read as _, Write as _},
    os::unix::net::UnixListener,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[test]
fn pointer_uses_the_painted_image_and_ignores_black_bars() {
    let res = (1280, 800);
    for (width, height) in [(2000., 800.), (640., 900.)] {
        let bounds = Bounds::new(point(px(275.), px(68.)), size(px(width), px(height)));
        let image = frame_bounds(bounds, res).unwrap();
        assert_eq!(
            frame_point(image, bounds.center(), res, false),
            Some((640, 400))
        );
        assert_eq!(frame_point(image, image.origin, res, false), Some((0, 0)));
        assert_eq!(frame_point(image, bounds.origin, res, false), None);
        assert_eq!(
            frame_point(image, bounds.bottom_right(), res, true),
            Some((1279, 799))
        );
    }
}

#[test]
fn maps_special_and_unicode_keysyms() {
    let enter = Keystroke::parse("enter").ok();
    assert_eq!(
        enter.as_ref().and_then(map_keystroke),
        Some((0xFF0D, Some(0x1C)))
    );
    let a = Keystroke::parse("a").ok();
    assert_eq!(
        a.as_ref().and_then(map_keystroke),
        Some((b'a' as u32, Some(0x1E)))
    );
    let bang = Keystroke::parse("!").ok();
    assert_eq!(
        bang.as_ref().and_then(map_keystroke),
        Some((b'!' as u32, Some(0x02)))
    );
}

#[test]
fn sync_modifiers_emits_press_and_release_transitions() {
    let mut current = Modifiers::none();
    let mut events = Vec::new();
    let target = Modifiers {
        control: true,
        shift: true,
        ..Modifiers::none()
    };
    sync_modifiers(&mut current, target, &mut |ev| events.push(ev));
    assert_eq!(events.len(), 2);
    assert!(matches!(
        events[0],
        RfbInput::Key {
            keysym: 0xFFE3,
            xt_scancode: Some(0x1D),
            down: true
        }
    ));
    assert!(matches!(
        events[1],
        RfbInput::Key {
            keysym: 0xFFE1,
            xt_scancode: Some(0x2A),
            down: true
        }
    ));

    events.clear();
    sync_modifiers(&mut current, Modifiers::none(), &mut |ev| events.push(ev));
    assert_eq!(events.len(), 2);
    assert!(matches!(
        events[0],
        RfbInput::Key {
            keysym: 0xFFE3,
            down: false,
            ..
        }
    ));
    assert!(matches!(
        events[1],
        RfbInput::Key {
            keysym: 0xFFE1,
            down: false,
            ..
        }
    ));
}

struct DisplayHarness {
    window: Entity<SheprdWindow>,
    tab: Tab,
    name: Name,
    session: RfbSession,
}

impl Render for DisplayHarness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.tab.clone();
        let name = self.name.clone();
        let session = self.session.clone();
        // As in the app, a closed tab is no longer drawn.
        let open = cx.global::<Store>().get(tab.id).is_some();
        gpui::div().size_full().children(open.then(|| {
            self.window.update(cx, |view, cx| {
                view.render_kvm_display(&tab, &name, session, cx)
                    .into_any_element()
            })
        }))
    }
}

/// End-to-end GPUI test exercising `render_kvm_display` against a live Unix-socket
/// `RfbSession`: verifies the display starts in `"Connecting..."` even after QEMU's
/// initial `ENC_QEMU_EXTENDED_KEY (-258)` pseudo-rectangle, then transitions to
/// rendering the actual framebuffer (`kvm-display-frame`) once `ENC_RAW` arrives.
#[gpui::test]
fn render_kvm_display_transitions_from_connecting_to_frame_after_qemu_pseudo_rect(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("display-gpui.sock");
    let listener = UnixListener::bind(&sock).unwrap();

    let (second_req_tx, second_req_rx) = mpsc::channel::<bool>();
    let (send_pixels_tx, send_pixels_rx) = mpsc::channel::<()>();

    let server = thread::spawn(move || {
        let Ok((mut s, _)) = listener.accept() else {
            return;
        };
        let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = s.write_all(b"RFB 003.008\n");
        let mut client_ver = [0u8; 12];
        if s.read_exact(&mut client_ver).is_err() {
            return;
        }
        let _ = s.write_all(&[1, 1]);
        let mut chosen = [0u8; 1];
        if s.read_exact(&mut chosen).is_err() {
            return;
        }
        let _ = s.write_all(&0u32.to_be_bytes());
        let mut shared = [0u8; 1];
        if s.read_exact(&mut shared).is_err() {
            return;
        }

        // ServerInit: 4x4 screen, name "vm"
        let mut init = vec![0u8; 26];
        init[0..2].copy_from_slice(&4u16.to_be_bytes());
        init[2..4].copy_from_slice(&4u16.to_be_bytes());
        init[20..24].copy_from_slice(&2u32.to_be_bytes());
        init[24..26].copy_from_slice(b"vm");
        let _ = s.write_all(&init);
        let _ = s.flush();

        // SetPixelFormat (20) + SetEncodings (20) + 1st FramebufferUpdateRequest (10).
        let mut setup = [0u8; 50];
        if s.read_exact(&mut setup).is_err() {
            return;
        }
        assert_eq!(setup[40], 3);
        assert_eq!(setup[41], 0, "first request must be non-incremental");

        // Reply with QEMU's ENC_QEMU_EXTENDED_KEY (-258) pseudo-rect only (0 pixels).
        let mut pseudo = Vec::with_capacity(16);
        pseudo.push(0);
        pseudo.push(0);
        pseudo.extend_from_slice(&1u16.to_be_bytes());
        pseudo.extend_from_slice(&0u16.to_be_bytes());
        pseudo.extend_from_slice(&0u16.to_be_bytes());
        pseudo.extend_from_slice(&0u16.to_be_bytes());
        pseudo.extend_from_slice(&0u16.to_be_bytes());
        pseudo.extend_from_slice(&(-258i32).to_be_bytes());
        if s.write_all(&pseudo).is_err() || s.flush().is_err() {
            return;
        }

        // 2nd FramebufferUpdateRequest must still be non-incremental.
        let mut req2 = [0u8; 10];
        if s.read_exact(&mut req2).is_err() {
            return;
        }
        let _ = second_req_tx.send(req2[0] == 3 && req2[1] == 0);

        // Wait until the test verifies the connecting state, then send real
        // pixels each time it asks.
        let mut raw = Vec::with_capacity(16 + 4 * 4 * 4);
        raw.push(0);
        raw.push(0);
        raw.extend_from_slice(&1u16.to_be_bytes());
        raw.extend_from_slice(&0u16.to_be_bytes());
        raw.extend_from_slice(&0u16.to_be_bytes());
        raw.extend_from_slice(&4u16.to_be_bytes());
        raw.extend_from_slice(&4u16.to_be_bytes());
        raw.extend_from_slice(&0i32.to_be_bytes()); // ENC_RAW
        for _ in 0..16 {
            raw.extend_from_slice(&[0x20, 0x80, 0xE0, 0x00]);
        }
        while send_pixels_rx.recv_timeout(Duration::from_secs(5)).is_ok() {
            let _ = s.write_all(&raw);
            let _ = s.flush();
        }
    });

    let notified = Arc::new(AtomicBool::new(false));
    let notified_cb = notified.clone();
    let session = RfbSession::start(sock, move || {
        notified_cb.store(true, Ordering::Relaxed);
    })
    .unwrap();

    let name = Name::try_from("rfb-e2e".to_owned()).unwrap();
    let tab = cx.update(|cx| {
        let id = Store::update(cx, |store| {
            store.open(
                Scope::local(std::path::Path::new("/tmp/sheprd-rfb-test.sock")),
                "w0",
                Some(Location::Machine { name: name.clone() }),
                None,
            )
        })
        .unwrap();
        cx.global::<Store>().get(id).cloned().unwrap()
    });
    let tab_id = tab.id;
    let session_for_view = session.clone();
    let (_harness, visual) = cx.add_window_view(move |window, cx| DisplayHarness {
        window: cx.new(|cx| fixture_window(window, cx)),
        tab,
        name,
        session: session_for_view,
    });

    // First draw stamps `mark_drawn()` and renders the connecting placeholder.
    visual.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(visual.debug_bounds("kvm-display").is_some());
    assert!(visual.debug_bounds("kvm-display-connecting").is_some());
    assert!(visual.debug_bounds("kvm-display-frame").is_none());

    // Confirm server received the follow-up non-incremental request after `-258`,
    // and that the UI is STILL cleanly in the connecting state (no blank frame).
    assert_eq!(second_req_rx.recv_timeout(Duration::from_secs(3)), Ok(true));
    assert!(!notified.load(Ordering::Relaxed));
    assert!(session.frame().is_none());

    // Now deliver real pixels and confirm GPUI transitions to the rendered image.
    send_pixels_tx.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !notified.load(Ordering::Relaxed) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert!(notified.load(Ordering::Relaxed));
    assert!(session.frame().is_some());

    visual.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(visual.debug_bounds("kvm-display").is_some());
    assert!(visual.debug_bounds("kvm-display-frame").is_some());
    assert!(visual.debug_bounds("kvm-display-connecting").is_none());

    // The canvas must cover the picture, not start a display-height below
    // it. Check the actual laid-out bounds, including after a resize.
    for (w, h) in [(1000., 500.), (500., 800.)] {
        visual.simulate_resize(size(px(w), px(h)));
        visual.update(|window, cx| full_draw(window, cx).clear(cx));
        let picture = visual.debug_bounds("kvm-display-frame").unwrap();
        assert_eq!(Some(picture), visual.debug_bounds("kvm-display"));
        let frame = visual.update(|_, cx| cx.global::<LocalMachineDisplays>().tabs[&tab_id].bounds);
        assert_eq!(frame, frame_bounds(picture, (4, 4)));
        let buttons = |visual: &mut gpui::VisualTestContext| {
            visual.update(|_, cx| cx.global::<LocalMachineDisplays>().tabs[&tab_id].buttons)
        };
        let outside = picture.origin + point(px(2.), px(2.));
        visual.simulate_mouse_down(outside, MouseButton::Left, Modifiers::none());
        assert_eq!(buttons(visual), 0);
        visual.simulate_mouse_up(outside, MouseButton::Left, Modifiers::none());
        visual.simulate_mouse_down(picture.center(), MouseButton::Left, Modifiers::none());
        assert_eq!(buttons(visual), 1);
        visual.simulate_mouse_up(
            picture.bottom_right() + point(px(10.), px(10.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        assert_eq!(buttons(visual), 0);
    }

    // Later frames free the textures of those gone by.
    let mut shown = vec![session.frame().unwrap().image];
    for _ in 0..2 {
        notified.store(false, Ordering::Relaxed);
        send_pixels_tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !notified.load(Ordering::Relaxed) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        shown.push(session.frame().unwrap().image);
        visual.update(|window, cx| full_draw(window, cx).clear(cx));
    }
    let uploaded = |visual: &mut gpui::VisualTestContext| -> Vec<bool> {
        visual.update(|window, _| {
            shown
                .iter()
                .map(|image| window.has_image_atlas_entry(image))
                .collect()
        })
    };
    assert_eq!(uploaded(visual), [false, true, true]);

    // An open tab keeps its picture; a closed one frees it all.
    visual.update(|_, cx| super::forget_closed(cx));
    assert_eq!(uploaded(visual), [false, true, true]);
    visual.update(|_, cx| Store::update(cx, |store| store.close(tab_id)));
    visual.update(|_, cx| super::forget_closed(cx));
    // The last frame on screen goes once another is drawn without it.
    visual.update(|window, cx| full_draw(window, cx).clear(cx));
    assert_eq!(uploaded(visual), [false, false, false]);

    drop(send_pixels_tx);
    session.close();
    let _ = server.join();
}
