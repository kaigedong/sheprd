//! Interactive GPUI display surface for a local Linux KVM VM backed by RFB.
//!
//! Renders the latest BGRA `RenderImage` from [`crate::machine::backend::kvm::RfbSession`]
//! with `ObjectFit::Contain` letterbox mapping for pointer coordinates, scroll
//! wheel events, and `QEMU Extended Key Event` keyboard scancodes.

use super::{Store, Tab, TabId};
use crate::{
    SheprdWindow,
    i18n::fl,
    machine::{
        Name,
        backend::kvm::{RfbInput, RfbSession},
        picture::{self, LivePicture},
        readiness::{self, Readiness},
    },
};
use gpui::{prelude::*, *};
use std::collections::HashMap;

struct TabDisplay {
    focus: FocusHandle,
    bounds: Option<Bounds<Pixels>>,
    buttons: u8,
    capture_keys: bool,
    modifiers: Modifiers,
    pressed_keys: Vec<(u32, Option<u32>)>,
    /// The guest's screen, which frees the textures of frames gone by.
    picture: LivePicture,
}

#[derive(Default)]
struct LocalMachineDisplays {
    tabs: HashMap<TabId, TabDisplay>,
}

impl Global for LocalMachineDisplays {}

impl SheprdWindow {
    /// Renders a running Linux KVM VM's live framebuffer with interactive mouse
    /// and keyboard forwarding.
    pub(super) fn render_kvm_display(
        &self,
        tab: &Tab,
        name: &Name,
        session: RfbSession,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let focus_new = cx.focus_handle();
        session.mark_drawn();
        let frame = session.frame();
        let (focus, capture_keys, retired) = {
            let displays = cx.default_global::<LocalMachineDisplays>();
            let entry = displays.tabs.entry(id).or_insert_with(|| TabDisplay {
                focus: focus_new,
                bounds: None,
                buttons: 0,
                capture_keys: false,
                modifiers: Modifiers::none(),
                pressed_keys: Vec::new(),
                picture: LivePicture::default(),
            });
            let retired = frame
                .as_ref()
                .and_then(|frame| entry.picture.show(frame.image.clone()));
            (entry.focus.clone(), entry.capture_keys, retired)
        };
        picture::release(retired, cx);

        let resolution = frame
            .as_ref()
            .map(|f| (f.width, f.height))
            .unwrap_or((1280, 800));
        let theme = &self.theme;

        let has_frame = frame.is_some();
        let picture = div().size_full().relative();
        let picture = if has_frame {
            picture.debug_selector(|| "kvm-display-frame".into())
        } else {
            picture
                .debug_selector(|| "kvm-display-connecting".into())
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(theme.muted))
                .child(fl!("machine-display-connecting", name = name.as_str()))
        };

        // The provisioned Wayland desktop paints a software cursor into
        // the framebuffer. Keep the host pointer during boot and on other
        // guests, where the frame may have no cursor at all.
        let guest_cursor = readiness::state(name) == Readiness::Ready;
        let s_move = session.clone();
        let s_scroll = session.clone();
        let s_mods = session.clone();
        let s_keydown = session.clone();
        let s_keyup = session.clone();
        let s_blur = session.clone();

        let badge_label = if capture_keys {
            fl!(
                "machine-display-keys-captured",
                width = resolution.0,
                height = resolution.1
            )
        } else {
            fl!(
                "machine-display-capture-keys",
                width = resolution.0,
                height = resolution.1
            )
        };

        let mut display = div()
            .id(("kvm-display", u64::from(id)))
            .debug_selector(|| "kvm-display".into())
            .size_full()
            .relative()
            .bg(rgb(0x000000))
            .track_focus(&focus)
            .on_modifiers_changed(cx.listener(
                move |_, event: &ModifiersChangedEvent, window, cx| {
                    let displays = cx.default_global::<LocalMachineDisplays>();
                    let Some(entry) = displays.tabs.get_mut(&id) else {
                        return;
                    };
                    if !entry.focus.is_focused(window) {
                        return;
                    }
                    sync_modifiers(&mut entry.modifiers, event.modifiers, &mut |input| {
                        s_mods.send_input(input);
                    });
                },
            ))
            .on_key_down(cx.listener(move |_, event: &KeyDownEvent, _, cx| {
                let mapped = {
                    let displays = cx.default_global::<LocalMachineDisplays>();
                    let Some(entry) = displays.tabs.get_mut(&id) else {
                        return;
                    };
                    if !entry.capture_keys && is_host_app_shortcut(&event.keystroke) {
                        release_all_keys(entry, &mut |input| s_keydown.send_input(input));
                        return;
                    }
                    sync_modifiers(
                        &mut entry.modifiers,
                        event.keystroke.modifiers,
                        &mut |input| s_keydown.send_input(input),
                    );
                    let mapped = map_keystroke(&event.keystroke);
                    if let Some((keysym, scancode)) = mapped
                        && !entry.pressed_keys.contains(&(keysym, scancode))
                    {
                        entry.pressed_keys.push((keysym, scancode));
                    }
                    mapped
                };
                if let Some((keysym, scancode)) = mapped {
                    cx.stop_propagation();
                    s_keydown.send_input(RfbInput::Key {
                        keysym,
                        xt_scancode: scancode,
                        down: true,
                    });
                }
            }))
            .on_key_up(cx.listener(move |_, event: &KeyUpEvent, _, cx| {
                if let Some((keysym, scancode)) = map_keystroke(&event.keystroke) {
                    cx.stop_propagation();
                    if let Some(entry) = cx
                        .default_global::<LocalMachineDisplays>()
                        .tabs
                        .get_mut(&id)
                    {
                        entry.pressed_keys.retain(|&(ks, sc)| {
                            ks != keysym && (scancode.is_none() || sc != scancode)
                        });
                    }
                    s_keyup.send_input(RfbInput::Key {
                        keysym,
                        xt_scancode: scancode,
                        down: false,
                    });
                }
            }))
            .on_mouse_move(cx.listener(move |_, event: &MouseMoveEvent, _, cx| {
                let Some((x, y, mask)) = pointer_coords(id, event.position, resolution, cx) else {
                    return;
                };
                if guest_cursor {
                    crate::composition::hide_cursor_until_mouse_moves();
                }
                s_move.send_input(RfbInput::Pointer {
                    x,
                    y,
                    button_mask: mask,
                });
            }))
            .on_scroll(cx.listener(move |_, event: &ScrollEvent, _, cx| {
                let Some((x, y, mask)) = pointer_coords(id, event.position, resolution, cx) else {
                    return;
                };
                let delta = event.delta.pixel_delta(px(16.));
                let wheel_bit = if f32::from(delta.y) > 0.0 {
                    8u8 // wheel up
                } else if f32::from(delta.y) < 0.0 {
                    16u8 // wheel down
                } else {
                    return;
                };
                s_scroll.send_input(RfbInput::Pointer {
                    x,
                    y,
                    button_mask: mask | wheel_bit,
                });
                s_scroll.send_input(RfbInput::Pointer {
                    x,
                    y,
                    button_mask: mask,
                });
            }))
            // A nested img can grow taller than a wide, short tab. Paint
            // and hit-test the very same fitted rectangle instead.
            .child(
                picture.child(
                    canvas(
                        move |bounds, window, cx| {
                            let fitted = if has_frame {
                                frame_bounds(bounds, resolution)
                            } else {
                                None
                            };
                            if let Some(entry) = cx
                                .default_global::<LocalMachineDisplays>()
                                .tabs
                                .get_mut(&id)
                            {
                                entry.bounds = fitted;
                                if !entry.focus.is_focused(window)
                                    && (!entry.pressed_keys.is_empty()
                                        || entry.modifiers.modified())
                                {
                                    release_all_keys(entry, &mut |input| s_blur.send_input(input));
                                }
                            }
                            fitted
                        },
                        move |bounds, fitted, window, _| {
                            if let (Some(frame), Some(fitted)) = (frame, fitted)
                                && let Err(error) = window.paint_image(
                                    bounds,
                                    fitted,
                                    Corners::default(),
                                    frame.image,
                                    0,
                                    false,
                                )
                            {
                                tracing::debug!(%error, "Could not paint the VM display");
                            }
                        },
                    )
                    .absolute()
                    .inset_0(),
                ),
            )
            .child(
                div()
                    .id(("kvm-capture-toggle", u64::from(id)))
                    .occlude()
                    .absolute()
                    .top(px(8.))
                    .right(px(8.))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(6.))
                    .bg(rgb(theme.background))
                    .border_1()
                    .border_color(rgb(if capture_keys {
                        theme.primary()
                    } else {
                        theme.active
                    }))
                    .text_xs()
                    .text_color(rgb(theme.foreground))
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if let Some(entry) = cx
                            .default_global::<LocalMachineDisplays>()
                            .tabs
                            .get_mut(&id)
                        {
                            entry.capture_keys = !entry.capture_keys;
                        }
                        cx.notify();
                    }))
                    .child(badge_label),
            );
        for (button, bit) in [
            (MouseButton::Left, 1),
            (MouseButton::Middle, 2),
            (MouseButton::Right, 4),
        ] {
            let focus = focus.clone();
            let down = session.clone();
            let up = session.clone();
            let release = move |_: &mut Self,
                                event: &MouseUpEvent,
                                _: &mut Window,
                                cx: &mut Context<Self>| {
                send_button(id, event.position, resolution, bit, false, &up, cx);
            };
            display = display
                .on_mouse_down(
                    button,
                    cx.listener(move |_, event: &MouseDownEvent, window, cx| {
                        window.focus(&focus, cx);
                        send_button(id, event.position, resolution, bit, true, &down, cx);
                    }),
                )
                .on_mouse_up(button, cx.listener(release.clone()))
                .on_mouse_up_out(button, cx.listener(release));
        }
        if crate::machine::custom_unbootable_hint(name) {
            let source = cx.entity().downgrade();
            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(("kvm-custom-iso-hint", u64::from(id)))
                        .debug_selector(|| "kvm-custom-iso-hint".into())
                        .w_full()
                        .px_3()
                        .py(px(6.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .bg(rgb(theme.surface))
                        .border_b_1()
                        .border_color(rgb(theme.active))
                        .text_xs()
                        .text_color(rgb(theme.foreground))
                        .child(fl!("machine-display-custom-no-iso"))
                        .child(
                            div()
                                .id(("kvm-custom-open-settings", u64::from(id)))
                                .debug_selector(|| "kvm-custom-open-settings".into())
                                .flex_none()
                                .px_2()
                                .py(px(2.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(theme.active))
                                .cursor_pointer()
                                .hover(|style| style.bg(rgb(theme.active)))
                                .on_click(move |_, _, cx| {
                                    crate::settings_window::open_machines(source.clone(), None, cx);
                                })
                                .child(fl!("machine-display-open-settings")),
                        ),
                )
                .child(div().flex_1().min_h_0().w_full().child(display))
                .into_any_element();
        }
        display.into_any_element()
    }
}

/// Drops what the tabs the app no longer has kept, and frees their pictures.
pub(super) fn forget_closed(cx: &mut App) {
    let Some(displays) = cx.try_global::<LocalMachineDisplays>() else {
        return;
    };
    let store = cx.try_global::<Store>();
    let closed: Vec<TabId> = displays
        .tabs
        .keys()
        .filter(|id| store.is_some_and(|store| store.get(**id).is_none()))
        .copied()
        .collect();
    for id in closed {
        let gone = cx.global_mut::<LocalMachineDisplays>().tabs.remove(&id);
        if let Some(display) = gone {
            picture::release(display.picture.into_textures(), cx);
        }
    }
}

fn send_button(
    id: TabId,
    pos: Point<Pixels>,
    resolution: (u16, u16),
    bit: u8,
    pressed: bool,
    session: &RfbSession,
    cx: &mut Context<SheprdWindow>,
) {
    let displays = cx.default_global::<LocalMachineDisplays>();
    let Some(entry) = displays.tabs.get_mut(&id) else {
        return;
    };
    // Ignore presses in the black bars, but always finish an existing drag
    // at the nearest edge, even if the release is outside the display.
    if !pressed && entry.buttons & bit == 0 {
        return;
    }
    let point = entry
        .bounds
        .and_then(|bounds| frame_point(bounds, pos, resolution, !pressed));
    if pressed && point.is_some() {
        entry.buttons |= bit;
    } else {
        entry.buttons &= !bit;
    }
    if let Some((x, y)) = point {
        session.send_input(RfbInput::Pointer {
            x,
            y,
            button_mask: entry.buttons,
        });
    }
}

fn pointer_coords(
    id: TabId,
    pos: Point<Pixels>,
    resolution: (u16, u16),
    cx: &mut Context<SheprdWindow>,
) -> Option<(u16, u16, u8)> {
    let displays = cx.default_global::<LocalMachineDisplays>();
    let entry = displays.tabs.get(&id)?;
    let (x, y) = frame_point(entry.bounds?, pos, resolution, entry.buttons != 0)?;
    Some((x, y, entry.buttons))
}

/// Use the same letterboxing as GPUI's image painter, in window coordinates.
fn frame_bounds(bounds: Bounds<Pixels>, (width, height): (u16, u16)) -> Option<Bounds<Pixels>> {
    if bounds.size.width <= px(0.) || bounds.size.height <= px(0.) || width == 0 || height == 0 {
        return None;
    }
    let image = size(
        DevicePixels(i32::from(width)),
        DevicePixels(i32::from(height)),
    );
    Some(ObjectFit::Contain.get_bounds(bounds, image))
}

fn frame_point(
    bounds: Bounds<Pixels>,
    pos: Point<Pixels>,
    (width, height): (u16, u16),
    dragging: bool,
) -> Option<(u16, u16)> {
    if !dragging && !bounds.contains(&pos) {
        return None;
    }
    let offset = pos - bounds.origin;
    let pixel = |fraction: f32, length: u16| {
        (fraction.clamp(0., 1.) * f32::from(length - 1)).round() as u16
    };
    Some((
        pixel(offset.x / bounds.size.width, width),
        pixel(offset.y / bounds.size.height, height),
    ))
}

fn is_host_app_shortcut(key: &Keystroke) -> bool {
    // Keep Sheprd's Ctrl+Shift+* tab/window shortcuts on the host unless
    // the user toggles "Capture keys".
    key.modifiers.control && key.modifiers.shift
}

/// Diffs modifier state and emits RFB key press/release events for Control,
/// Shift, Alt, and Super/Platform so guest shortcuts and uppercase letters work.
fn sync_modifiers(current: &mut Modifiers, target: Modifiers, emit: &mut impl FnMut(RfbInput)) {
    type ModifierSpec = (fn(&Modifiers) -> bool, u32, u32);
    const MODS: [ModifierSpec; 4] = [
        (|m| m.control, 0xFFE3, 0x1D),    // Control_L
        (|m| m.shift, 0xFFE1, 0x2A),      // Shift_L
        (|m| m.alt, 0xFFE9, 0x38),        // Alt_L
        (|m| m.platform, 0xFFEB, 0xE05B), // Super_L
    ];
    for (get, keysym, scancode) in MODS {
        let was = get(current);
        let now = get(&target);
        if was != now {
            emit(RfbInput::Key {
                keysym,
                xt_scancode: Some(scancode),
                down: now,
            });
        }
    }
    *current = target;
}

/// Releases all held keys and modifiers on the guest when focus leaves the VM.
fn release_all_keys(entry: &mut TabDisplay, emit: &mut impl FnMut(RfbInput)) {
    for (keysym, scancode) in entry.pressed_keys.drain(..) {
        emit(RfbInput::Key {
            keysym,
            xt_scancode: scancode,
            down: false,
        });
    }
    sync_modifiers(&mut entry.modifiers, Modifiers::none(), emit);
}

/// Maps a GPUI keystroke to an X11 keysym and optional XT Set-1 scancode for
/// QEMU's Extended Key Event encoding.
pub(crate) fn map_keystroke(key: &Keystroke) -> Option<(u32, Option<u32>)> {
    let named = match key.key.as_str() {
        "enter" => Some((0xFF0D, Some(0x1C))),
        "tab" => Some((0xFF09, Some(0x0F))),
        "backspace" => Some((0xFF08, Some(0x0E))),
        "escape" => Some((0xFF1B, Some(0x01))),
        "capslock" => Some((0xFFE5, Some(0x3A))),
        "space" => Some((0x0020, Some(0x39))),
        "delete" => Some((0xFFFF, Some(0xE053))),
        "insert" => Some((0xFF63, Some(0xE052))),
        "home" => Some((0xFF50, Some(0xE047))),
        "end" => Some((0xFF57, Some(0xE04F))),
        "pageup" => Some((0xFF55, Some(0xE049))),
        "pagedown" => Some((0xFF56, Some(0xE051))),
        "left" => Some((0xFF51, Some(0xE04B))),
        "up" => Some((0xFF52, Some(0xE048))),
        "right" => Some((0xFF53, Some(0xE04D))),
        "down" => Some((0xFF54, Some(0xE050))),
        "f1" => Some((0xFFBE, Some(0x3B))),
        "f2" => Some((0xFFBF, Some(0x3C))),
        "f3" => Some((0xFFC0, Some(0x3D))),
        "f4" => Some((0xFFC1, Some(0x3E))),
        "f5" => Some((0xFFC2, Some(0x3F))),
        "f6" => Some((0xFFC3, Some(0x40))),
        "f7" => Some((0xFFC4, Some(0x41))),
        "f8" => Some((0xFFC5, Some(0x42))),
        "f9" => Some((0xFFC6, Some(0x43))),
        "f10" => Some((0xFFC7, Some(0x44))),
        "f11" => Some((0xFFC8, Some(0x57))),
        "f12" => Some((0xFFC9, Some(0x58))),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let ch = key
        .key_char
        .as_deref()
        .and_then(|s| s.chars().next())
        .or_else(|| {
            let mut chars = key.key.chars();
            let first = chars.next()?;
            chars.next().is_none().then_some(first)
        })?;
    let keysym = if (ch as u32) < 0x100 {
        ch as u32
    } else {
        0x0100_0000 | (ch as u32)
    };
    Some((keysym, ascii_xt_scancode(ch.to_ascii_lowercase())))
}

fn ascii_xt_scancode(ch: char) -> Option<u32> {
    Some(match ch {
        '1' | '!' => 0x02,
        '2' | '@' => 0x03,
        '3' | '#' => 0x04,
        '4' | '$' => 0x05,
        '5' | '%' => 0x06,
        '6' | '^' => 0x07,
        '7' | '&' => 0x08,
        '8' | '*' => 0x09,
        '9' | '(' => 0x0A,
        '0' | ')' => 0x0B,
        '-' | '_' => 0x0C,
        '=' | '+' => 0x0D,
        'q' => 0x10,
        'w' => 0x11,
        'e' => 0x12,
        'r' => 0x13,
        't' => 0x14,
        'y' => 0x15,
        'u' => 0x16,
        'i' => 0x17,
        'o' => 0x18,
        'p' => 0x19,
        '[' | '{' => 0x1A,
        ']' | '}' => 0x1B,
        'a' => 0x1E,
        's' => 0x1F,
        'd' => 0x20,
        'f' => 0x21,
        'g' => 0x22,
        'h' => 0x23,
        'j' => 0x24,
        'k' => 0x25,
        'l' => 0x26,
        ';' | ':' => 0x27,
        '\'' | '"' => 0x28,
        '`' | '~' => 0x29,
        '\\' | '|' => 0x2B,
        'z' => 0x2C,
        'x' => 0x2D,
        'c' => 0x2E,
        'v' => 0x2F,
        'b' => 0x30,
        'n' => 0x31,
        'm' => 0x32,
        ',' | '<' => 0x33,
        '.' | '>' => 0x34,
        '/' | '?' => 0x35,
        _ => return None,
    })
}

#[cfg(test)]
mod tests;
