//! The status bar along the window's foot. `[status_bar]` chooses which of
//! its items show and how compactly, so a crowded bar can give room back.
// i18n: migrated

mod hosts;

use super::SheprdWindow;
use crate::direction::Logical;
use crate::i18n::{Localize, fl};
use crate::{
    APP_VERSION,
    config::status_bar::{AwakeScope, Button, Overflow},
    device_tags::Status,
    state::ConnectionStatus,
};
use gpui::{prelude::*, *};
use overflow::{Item, Items, Slot, Spacing};
use std::time::Duration;

/// The status bar's 24-unit SVG icons pad their artwork, so they are drawn at
/// this size to look as large as the 12px ring of the report-issue button.
const STATUS_GLYPH: f32 = 16.;

/// The space between the bar's children, and at its two ends.
const BAR_GAP: f32 = 6.;
const BAR_PADDING: f32 = 12.;

/// The least the connection message keeps while it has something to say,
/// before items leave for the shelf.
const MESSAGE_ROOM: f32 = 160.;

/// The widest the focused agent's model gets, so a long name cannot crowd out
/// the usage after it.
const MODEL_WIDTH: f32 = 160.;

pub(crate) mod overflow;
mod shelf;

impl SheprdWindow {
    /// The bar's height, which grows with the UI font.
    pub(crate) fn status_bar_height(&self) -> f32 {
        (self.config.ui.size * 1.5 + 4.).max(22.)
    }

    /// Whether the selected host's herdr-core answers, so it runs the
    /// window's terminals whether or not the host has a Herdr 1.
    fn selected_core_answers(&self) -> bool {
        self.sessions(self.selected_endpoint).core_answers
    }

    /// The connection message the status bar shows, in the classic window
    /// and in Moonframe's alike. A host with no Herdr 1 at all runs its
    /// terminals in herdr-core, so its Herdr 1 is never connected and saying
    /// so would ask the user to install one the window does not need.
    pub(crate) fn connection_message(&self) -> Option<String> {
        self.live
            .connection_message(self.local_error.as_deref(), self.selected_core_answers())
    }

    pub(crate) fn render_status_bar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let reports = self.live.reports_herdr_1(self.selected_core_answers());
        let status = self.connection_message();
        let operation = status
            .is_none()
            .then(|| self.script_slot_status())
            .flatten();
        let has_message = status.is_some() || operation.is_some();
        let shelf = self.config.status_bar.overflow == Overflow::Shelf;
        let height = px(self.status_bar_height());
        let movable: Vec<(Item, AnyElement)> = Item::BAR
            .into_iter()
            .filter_map(|item| Some((item, self.status_item(item, shelf, cx)?)))
            .collect();
        let present: Items = movable.iter().map(|(item, _)| *item).collect();
        let hidden = if shelf {
            self.status_overflow.hidden(present)
        } else {
            Items::default()
        };
        let mut shelved = Vec::new();
        let (mut lead, mut trail) = (Vec::new(), Vec::new());
        for (item, element) in movable {
            if hidden.contains(item) {
                shelved.push((item, element));
            } else if item.leads() {
                lead.push((Slot::Item(item), element));
            } else {
                trail.push((Slot::Item(item), element));
            }
        }
        let usage = self.render_usage(cx).map(IntoElement::into_any_element);
        let has_usage = usage.is_some();

        let mut children: Vec<(Slot, AnyElement)> = Vec::new();
        let mut push = |slot: Slot, element: Option<AnyElement>| {
            children.extend(element.map(|element| (slot, element)));
        };
        push(
            Slot::Absolute,
            self.status_bar_probe().map(IntoElement::into_any_element),
        );
        push(
            Slot::Frame,
            shelf.then(|| div().absolute().inset_0().into_any_element()),
        );
        push(
            Slot::Fixed,
            self.render_agent_model(cx)
                .map(IntoElement::into_any_element),
        );
        push(Slot::Elastic(self.usage_room()), usage);
        for (slot, element) in lead {
            push(slot, Some(element));
        }
        push(
            Slot::Fixed,
            self.render_tailscale_status()
                .map(IntoElement::into_any_element),
        );
        push(
            Slot::Fixed,
            self.prefix_armed
                .then(|| self.keymap().prefix_label())
                .flatten()
                .map(|prefix| {
                    div()
                        .debug_selector(|| "prefix-armed".into())
                        .flex_none()
                        .px(px(6.))
                        .rounded(px(crate::config::corners::SMALL))
                        .bg(rgb(self.theme.active))
                        .child(prefix)
                        .into_any_element()
                }),
        );
        // The mode has no control on screen, so it says how it works.
        push(
            Slot::Fixed,
            self.resize_mode.then(|| {
                div()
                    .debug_selector(|| "resize-mode".into())
                    .flex_none()
                    .px(px(6.))
                    .rounded(px(crate::config::corners::SMALL))
                    .bg(rgb(self.theme.active))
                    .child(fl!("status-bar-resize"))
                    .into_any_element()
            }),
        );
        push(
            Slot::Fixed,
            self.resize_mode.then(|| {
                div()
                    .flex_none()
                    .text_color(rgb(self.theme.muted))
                    .child(fl!("status-bar-resize-keys"))
                    .into_any_element()
            }),
        );
        push(
            Slot::Fixed,
            (reports && !self.live.status.is_connected()).then(|| self.connection_dot()),
        );
        push(
            Slot::Elastic(px(if has_message { MESSAGE_ROOM } else { 0. })),
            Some(
                self.render_connection_message(status, operation, !has_usage || has_message)
                    .into_any_element(),
            ),
        );
        for (slot, element) in trail {
            push(slot, Some(element));
        }
        let kinds: Vec<Item> = shelved.iter().map(|(item, _)| *item).collect();
        let (on_shelf, probed) = if self.status_overflow.is_open() {
            (shelved, Vec::new())
        } else {
            (Vec::new(), shelved)
        };
        push(
            Slot::Absolute,
            (!probed.is_empty()).then(|| self.render_overflow_probe(probed)),
        );
        push(
            Slot::Chip,
            (!kinds.is_empty())
                .then(|| self.render_overflow_chip(&kinds, on_shelf, height, window, cx)),
        );
        push(
            Slot::Fixed,
            self.render_suggestions_chip(window, cx)
                .map(IntoElement::into_any_element),
        );
        push(
            Slot::Fixed,
            Some(self.render_version(cx).into_any_element()),
        );

        let slots: Vec<Slot> = children.iter().map(|(slot, _)| *slot).collect();
        let measure = self.status_overflow.measurer(
            slots,
            present,
            Spacing {
                gap: px(BAR_GAP),
                padding: px(BAR_PADDING),
            },
        );
        div()
            .when(shelf, |bar| bar.on_children_prepainted(measure))
            .id("connection-status")
            .debug_selector(|| "connection-status".into())
            .role(Role::Status)
            .aria_label(fl!("status-bar-label"))
            // Windows pages draw above the bar's tooltips, so those under
            // where a tooltip shows hide while the pointer is over the bar.
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.hover_status_bar(*hovered, cx);
            }))
            .relative()
            .row()
            .flex_none()
            .h(height)
            .overflow_hidden()
            .items_center()
            .gap(px(BAR_GAP))
            .px(px(BAR_PADDING))
            .bg(self.fill().panel(self.theme.surface))
            .text_color(rgb(self.theme.foreground))
            .children(children.into_iter().map(|(_, element)| element))
    }

    /// What usage keeps before items leave for the shelf: about one
    /// service's segment, as it wraps the others away by itself.
    fn usage_room(&self) -> Pixels {
        px(match self.config.status_bar.usage {
            crate::config::status_bar::Detail::Detailed => 200.,
            crate::config::status_bar::Detail::Compact => 70.,
        })
    }

    /// The connection message, or the tab operation holding the daemon's
    /// slot; it takes what room the bar has left when `grow` is set.
    fn render_connection_message(
        &self,
        status: Option<String>,
        operation: Option<String>,
        grow: bool,
    ) -> Div {
        div()
            .when(grow, |row| row.flex_1())
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .when_some(status, |row, status| {
                let tooltip = crate::truncate::one_line(&status, 300);
                row.child(
                    div()
                        .id("connection-message")
                        .debug_selector(|| "connection-message".into())
                        .role(Role::Label)
                        .aria_value(status.clone())
                        .min_w_0()
                        .truncate()
                        .tooltip(self.hint(tooltip))
                        .child(status),
                )
            })
            .when_some(operation, |row, operation| {
                row.child(
                    div()
                        .id("tab-operation-status")
                        .debug_selector(|| "tab-operation-status".into())
                        .role(Role::Label)
                        .aria_value(operation.clone())
                        .row()
                        .min_w_0()
                        .items_center()
                        .gap(px(5.))
                        .text_color(rgb(self.theme.subtext()))
                        .child(
                            div()
                                .flex_none()
                                .size(px(6.))
                                .rounded_full()
                                .bg(rgb(self.theme.primary())),
                        )
                        .child(div().min_w_0().truncate().child(operation)),
                )
            })
    }

    /// The app's version, or that an update waits.
    fn render_version(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("status-version")
            .debug_selector(|| "status-version".into())
            .map(|control| {
                self.chrome_stop(crate::window::chrome_focus::Region::StatusBar, control)
            })
            .role(Role::Button)
            .aria_label(if self.updater.update_available() {
                fl!("status-bar-update-available")
            } else {
                fl!("status-bar-version", version = APP_VERSION)
            })
            .flex_none()
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(self.theme.active)))
            // A waiting update is the one status here worth
            // interrupting for, so it takes the accent color
            // the rest of the chrome reserves for chosen rows.
            .text_color(rgb(if self.updater.update_available() {
                self.theme.primary()
            } else {
                self.theme.muted
            }))
            .child(if self.updater.update_available() {
                fl!("status-bar-update-available")
            } else {
                APP_VERSION.to_owned()
            })
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_app_update(false, window, cx);
            }))
    }

    /// The focused agent's model, from the `model` and `effort` tokens its
    /// integration reports. For Claude, clicking it opens Claude's own model
    /// picker; other agents show the model only.
    /// How tags stand with the phones, once something is tagged and a phone
    /// is paired to read them.
    fn render_device_tags_status(&self, cx: &Context<Self>) -> Option<Div> {
        let status = crate::device_tags::DeviceTags::status(cx)?;
        let phones = crate::remote::Supervisor::devices(cx)?.len();
        if phones == 0 {
            return None;
        }
        let theme = &self.theme;
        let (color, text) = match status {
            Status::Synced => (theme.palette[2], fl!("device-tags-synced", count = phones)),
            Status::Waiting(count) => (theme.palette[3], fl!("device-tags-waiting", count = count)),
        };
        Some(
            div()
                .debug_selector(|| "device-tags-status".into())
                .row()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .text_color(rgb(theme.subtext()))
                .child(glyph("icons/phone.svg", theme.ink(color)))
                .child(text),
        )
    }

    /// A Tailscale SSH check this connection is waiting on, wherever it came
    /// from: adding the device, or connecting to one already saved. The bar has
    /// no room for an address, so the item names what waits, carries the whole
    /// address as its tooltip, and hands it to a browser when clicked, which is
    /// the only way the check can be finished. The app never opens it by itself.
    ///
    /// Which check is pending is the endpoint's answer, the same one the prompt
    /// and the dialog read: the transport reports `PermissionDenied`, so a
    /// refusal usually reaches the window as a sentence rather than as a typed
    /// failure, and a gate on the failure alone showed nothing for it.
    fn render_tailscale_status(&self) -> Option<Stateful<Div>> {
        let url = self.endpoints[self.selected_endpoint]
            .tailscale_check()?
            .url()?
            .to_owned();
        let theme = &self.theme;
        Some(
            div()
                .id("status-tailscale")
                .debug_selector(|| "status-tailscale".into())
                .row()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .cursor_pointer()
                .hover(|item| item.underline())
                .tooltip(self.hint(url.clone()))
                .on_click(move |_, _, cx| crate::tailscale::open_and_copy(&url, cx))
                .text_color(rgb(theme.ink(theme.palette[3])))
                .child(glyph("icons/shield.svg", theme.ink(theme.palette[3])))
                .child(fl!("status-bar-tailscale")),
        )
    }

    fn render_agent_model(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let agent = self.focused_agent()?;
        let label = model_label(agent)?;
        let picker = has_model_picker(agent);
        let segment = div()
            .id("agent-model")
            .debug_selector(|| "agent-model".into())
            .map(|segment| {
                // A label's name is its value, a button's its label.
                let spoken = fl!("status-bar-model", model = label.as_str());
                if picker {
                    self.chrome_stop(
                        crate::window::chrome_focus::Region::StatusBar,
                        segment.role(Role::Button).aria_label(spoken),
                    )
                } else {
                    segment.role(Role::Label).aria_value(spoken)
                }
            })
            .flex_none()
            .max_w(px(MODEL_WIDTH))
            .truncate()
            .px(px(6.))
            .rounded(px(crate::config::corners::CONTROL))
            .text_color(rgb(self.theme.muted))
            .child(label);
        if !picker {
            return Some(segment);
        }
        Some(
            segment
                .cursor_pointer()
                .hover(|s| s.bg(rgb(self.theme.active)))
                .tooltip(self.hint(fl!("status-bar-change-model")))
                .on_click(cx.listener(|this, _, _, cx| this.open_agent_model_picker(cx))),
        )
    }

    fn focused_agent(&self) -> Option<&sheprd_client::protocol::ClientShellAgent> {
        let snapshot = self.live.snapshot.as_ref()?;
        snapshot.agents.iter().find(|agent| agent.focused)
    }

    /// Types `/model` into the focused agent and focuses its pane, so the
    /// agent's own picker, with its full list and effort control, takes over.
    fn open_agent_model_picker(&mut self, cx: &mut Context<Self>) {
        let Some(pane) = self
            .focused_agent()
            .filter(|agent| has_model_picker(agent))
            .map(|agent| agent.pane_id.clone())
        else {
            return;
        };
        let Some(boot) = self.live.snapshot.as_ref().map(|s| s.boot_id.clone()) else {
            return;
        };
        let endpoint = self.endpoints[self.selected_endpoint].id.clone();
        let typed = self.endpoints[self.selected_endpoint]
            .connection
            .handle
            .as_ref()
            .ok_or(crate::Error::NotConnected)
            .and_then(|handle| Ok(handle.send_input(&boot, &pane, model_picker_input())?));
        if let Err(error) = typed {
            tracing::warn!(%error, "Could not open the agent's model picker");
            return;
        }
        self.navigate_endpoint(&endpoint, crate::NavigationTarget::Pane(&pane), cx);
    }

    fn connection_dot(&self) -> AnyElement {
        if matches!(self.live.status, ConnectionStatus::StartingDaemon) {
            div()
                .size(px(8.))
                .flex_none()
                .rounded_full()
                .bg(rgb(self.theme.ink(self.theme.palette[3])))
                .with_animation(
                    "daemon-starting-loader",
                    Animation::new(crate::motion::duration(Duration::from_secs(1))).repeat(),
                    |dot, delta| dot.opacity(0.3 + 0.7 * (delta * std::f32::consts::PI).sin()),
                )
                .into_any_element()
        } else {
            div()
                .size(px(6.))
                .flex_none()
                .rounded_full()
                .bg(rgb(self.theme.ink(self.theme.palette[1])))
                .into_any_element()
        }
    }

    /// Lets an `UntilAgentsFinish` hold go once no window's agents work.
    pub(crate) fn observe_agent_work(&self, window: &Window, cx: &mut Context<Self>) {
        let endpoints = self
            .endpoints
            .iter()
            .filter(|endpoint| endpoint.enabled)
            .map(|endpoint| {
                let snapshot = endpoint
                    .live
                    .snapshot
                    .as_deref()
                    .filter(|_| endpoint.live.status.is_connected());
                (endpoint.id.as_str(), crate::caffeine::Work::of(snapshot))
            });
        let report = Self::caffeine_report(cx);
        crate::caffeine::observe(window.window_handle().window_id(), endpoints, cx, report);
    }

    /// Shows a keep-awake failure in this window, if it is still open.
    fn caffeine_report(cx: &Context<Self>) -> impl FnOnce(crate::Error, &mut App) + 'static {
        let view = cx.entity().downgrade();
        move |error, cx| {
            let flash = super::Flash::warning(error.localize());
            let _ = view.update(cx, |this, cx| this.show_flash(flash, cx));
        }
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn machines_status(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        self.render_machines_status(cx)
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    fn machines_status(&self, _: &mut Context<Self>) -> Option<Stateful<Div>> {
        None
    }

    /// Hidden by `keep_awake = false` only while off: the cup is the one
    /// way to let the display sleep again. A click holds until clicked again;
    /// a right-click holds until every agent finishes.
    fn caffeine_button(&self, shown: bool, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        use crate::caffeine::{Cup, Mode};
        let cup = crate::caffeine::cup(cx);
        if !shown && cup == Cup::Off {
            return None;
        }
        let (icon, color) = match cup {
            Cup::On(_) => ("icons/coffee-full.svg", self.theme.primary()),
            Cup::Pending => ("icons/coffee.svg", self.theme.muted),
            Cup::Off => ("icons/coffee.svg", self.theme.foreground),
        };
        let button = div()
            .id("status-caffeine")
            .debug_selector(|| "status-caffeine".into())
            .role(Role::Switch)
            .map(|control| {
                self.chrome_stop(crate::window::chrome_focus::Region::StatusBar, control)
            })
            .aria_label(match crate::caffeine::scope(cx) {
                AwakeScope::Display => fl!("status-bar-awake-display"),
                AwakeScope::System => fl!("status-bar-awake-system"),
            })
            .aria_toggled(match cup {
                Cup::On(_) => Toggled::True,
                Cup::Pending => Toggled::Mixed,
                Cup::Off => Toggled::False,
            })
            .when(cup == Cup::On(Mode::UntilAgentsFinish), |button| {
                button.aria_description(fl!("status-bar-awake-until-agents"))
            })
            .flex_none()
            .row()
            .items_center()
            .px(px(8.))
            .h_full()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(self.theme.active)))
            .child(div().relative().row().child(glyph(icon, color)).when(
                cup == Cup::On(Mode::UntilAgentsFinish),
                // The dot marks a hold that ends on its own.
                |cup| {
                    cup.child(
                        div()
                            .id("status-caffeine-until-agents")
                            .debug_selector(|| "status-caffeine-until-agents".into())
                            .absolute()
                            .inset_e(px(-1.))
                            .bottom(px(0.))
                            .size(px(6.))
                            .rounded_full()
                            .border_1()
                            .border_color(rgb(self.theme.surface))
                            .bg(rgb(color)),
                    )
                },
            ))
            .tooltip(self.hint(match (cup, crate::caffeine::scope(cx)) {
                (Cup::On(Mode::UntilAgentsFinish), AwakeScope::Display) => {
                    fl!("status-bar-awake-display-until-agents")
                }
                (Cup::On(Mode::UntilAgentsFinish), AwakeScope::System) => {
                    fl!("status-bar-awake-system-until-agents")
                }
                (Cup::On(Mode::Indefinite), AwakeScope::Display) => {
                    fl!("status-bar-awake-display-on")
                }
                (Cup::On(Mode::Indefinite), AwakeScope::System) => {
                    fl!("status-bar-awake-system-on")
                }
                (Cup::Off | Cup::Pending, AwakeScope::Display) => {
                    fl!("status-bar-awake-display-off")
                }
                (Cup::Off | Cup::Pending, AwakeScope::System) => {
                    fl!("status-bar-awake-system-off")
                }
            }))
            .on_click(cx.listener(|_, _, _, cx| {
                let report = Self::caffeine_report(cx);
                crate::caffeine::toggle(cx, report);
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|_, _, _, cx| {
                    cx.stop_propagation();
                    let report = Self::caffeine_report(cx);
                    crate::caffeine::toggle_until_agents_finish(cx, report);
                }),
            );
        Some(button)
    }

    /// The report-issue button's ring, drawn rather than an SVG.
    fn issue_ring(&self) -> AnyElement {
        div()
            .size(px(12.))
            .flex_none()
            .row()
            .items_center()
            .justify_center()
            .rounded_full()
            .border_1()
            .border_color(rgb(self.theme.foreground))
            .child(
                div()
                    .size(px(3.))
                    .rounded_full()
                    .bg(rgb(self.theme.foreground)),
            )
            .into_any_element()
    }

    /// A button with its name beside the icon, or the icon alone with the
    /// name in a tooltip. Labelled buttons yield their text to a crowded bar.
    fn status_button(
        &self,
        id: &'static str,
        icon: impl IntoElement,
        label: String,
        style: Button,
    ) -> Stateful<Div> {
        let label = SharedString::from(label);
        let button = div()
            .id(id)
            .debug_selector(move || id.into())
            .role(Role::Button)
            .aria_label(label.clone())
            .map(|control| {
                self.chrome_stop(crate::window::chrome_focus::Region::StatusBar, control)
            })
            .row()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(self.theme.active)))
            .child(icon);
        match style {
            Button::Label => button
                .flex_shrink_1()
                .min_w(px(33.))
                .child(div().min_w_0().truncate().child(label)),
            Button::Icon | Button::Hidden => button.flex_none().h_full().tooltip(self.hint(label)),
        }
    }

    fn hint(
        &self,
        text: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text = text.into();
        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
        move |_, cx| {
            cx.new(|_| crate::usage::Hint {
                text: text.clone(),
                foreground,
                surface,
            })
            .into()
        }
    }
}

/// The agent's reported model, followed by its effort level when one is
/// reported too, or `None` when no model is reported.
pub(super) fn model_label(agent: &sheprd_client::protocol::ClientShellAgent) -> Option<String> {
    let token = |key: &str| {
        agent
            .tokens
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    };
    let model = token("model")?;
    Some(match token("effort") {
        Some(effort) => format!("{model} \u{b7} {effort}"),
        None => model.to_owned(),
    })
}

/// Whether typing `/model` in the agent opens its model picker. Only Claude's
/// is known; in another agent the text could be sent as a prompt.
pub(super) fn has_model_picker(agent: &sheprd_client::protocol::ClientShellAgent) -> bool {
    agent.agent.as_deref() == Some("claude")
}

/// `/model` and Enter, which open Claude's full picker. The text goes after
/// an unsent prompt, if there is one. Alt+P keeps that prompt, but its picker
/// hides the effort control in a pane of fewer than about 40 rows.
fn model_picker_input() -> [sheprd_client::protocol::ClientPaneInputEvent; 2] {
    [
        sheprd_client::protocol::ClientPaneInputEvent::TextCommit("/model".into()),
        crate::menu::enter_key(),
    ]
}

fn glyph(path: &'static str, color: u32) -> Svg {
    svg()
        .path(path)
        .size(px(STATUS_GLYPH))
        .flex_none()
        .text_color(rgb(color))
}
