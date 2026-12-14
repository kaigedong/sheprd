//! Drawing browser tabs: their entries in a group's strip, and the page with
//! its toolbar where the terminal would be.

use super::{store, tab_label};
use crate::{
    SheprdWindow,
    browser::{
        Location, Store, Tab, TabId, WebUrl,
        groups::{GroupId, Pick, Slot},
    },
    listening_ports::Link,
    tab_layout::{Mark, Probe, TabContext, TabFace},
    window::Flash,
};
use crate::{direction::Logical as _, i18n::fl};
use gpui::{prelude::*, *};

/// What a page's tab shows until the page reports an icon of its own.
const GLOBE: &str = "icons/globe.svg";

impl SheprdWindow {
    /// A page, filling the space it is given. The page records where it
    /// draws as it lays out.
    pub(in crate::browser) fn page_area(&self, page: impl IntoElement) -> Div {
        div().flex_1().min_h_0().child(page)
    }

    /// The workspace's browser tabs, after its Herdr tabs in a group's strip.
    pub(crate) fn browser_tab_entries(
        &self,
        slot: Slot,
        shown: Option<TabId>,
        faces: &TabContext<'_>,
        cx: &mut Context<Self>,
    ) -> Vec<(TabId, Stateful<Div>)> {
        let (Some((scope, workspace)), Some(store)) = (self.browser_key(), store(cx)) else {
            return Vec::new();
        };
        let tabs: Vec<Tab> = store
            .in_workspace(&scope, &workspace)
            .filter(|tab| self.group_lists(slot.id, &Pick::Page(tab.id)))
            .cloned()
            .collect();
        let layout = self.tab_layout();
        tabs.into_iter()
            .map(|tab| {
                let id = tab.id;
                // The VS Code tab bears its mark; a review tab shows a diff,
                // a code tab a file, and the overview devices, not a page.
                let icon = match (tab.place.editor(), &tab.location) {
                    (Some(editor), _) => editor.icon(),
                    (_, Some(Location::Review { .. })) => "icons/diff-unified.svg",
                    (_, Some(Location::Code { .. })) => "icons/code.svg",
                    (_, Some(Location::Orchestrator { .. })) => "icons/pulse.svg",
                    (_, Some(Location::Devices)) => "icons/devices.svg",
                    (_, Some(Location::DemoJournal)) => "icons/pulse.svg",
                    (_, Some(Location::CoreTerminal { .. })) => "icons/terminal.svg",
                    (_, Some(Location::Machine { .. })) => "icons/computer.svg",
                    _ => GLOBE,
                };
                // A terminal tab running an agent shows how it is doing and
                // which agent, as a Herdr tab does; a page's own icon stands
                // in for the globe.
                let mut core = self.core_face(&tab, cx);
                let mark = match (
                    core.as_mut().and_then(|core| core.mark.take()),
                    self.tab_favicon(id).filter(|_| icon == GLOBE),
                ) {
                    (Some(mark), _) => mark,
                    (None, Some(favicon)) => Mark::Favicon(favicon),
                    (None, None) => Mark::Icon(icon),
                };
                let base = div()
                    .id(SharedString::from(format!("browser-tab-{id}")))
                    .debug_selector(move || slot.selector(&format!("browser-tab-{id}")));
                let (zoomed, muted) = core
                    .as_ref()
                    .map_or((false, false), |core| (core.zoomed, core.muted));
                let core = core.is_some();
                let label = tab_label(&tab.label());
                #[cfg(target_os = "macos")]
                let label = crate::browser::live::tab_label(id, label, cx);
                let lock = self.core_tab_lock_badge(&tab, label.as_ref(), cx);
                let face = TabFace {
                    label,
                    mark,
                    zoomed,
                    muted,
                    lock,
                    probe: Probe::Page(id),
                    // Split, the page closes in its group alone.
                    close: Box::new(cx.listener(move |this, _, window, cx| {
                        this.close_strip_tab(Pick::Page(id), window, cx);
                    })),
                };
                let tab = layout
                    .tab(
                        base,
                        face,
                        self.tab_state(shown == Some(id), slot.id),
                        faces,
                    )
                    .map(|tab| self.grow_tab(tab, slot.id, &Pick::Page(id)))
                    // A Herdr 2 terminal tab has a menu as a Herdr tab does.
                    .when(core, |tab| {
                        tab.on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.open_core_menu(
                                    crate::core_terminals::menu::Target::Tab(id),
                                    event.position,
                                    window,
                                    cx,
                                );
                                this.menu.opening_right_click =
                                    this.menu.page == Some(crate::menu::Page::CoreMenu);
                            }),
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_browser_tab_in(Some(slot.id), id, window, cx);
                    }));
                (id, tab)
            })
            .collect()
    }

    fn toolbar_button(
        &self,
        slot: Slot,
        id: &'static str,
        icon: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
        action: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> Stateful<Div> {
        let color = if enabled {
            self.theme.foreground
        } else {
            self.theme.muted
        };
        div()
            .id(id)
            .debug_selector(move || slot.selector(id))
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(crate::config::corners::CONTROL))
            .when(enabled, |button| {
                button
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(self.theme.active)))
                    .on_click(cx.listener(move |this, _, window, cx| action(this, window, cx)))
            })
            .child(svg().path(icon).size(px(14.)).text_color(rgb(color)))
    }

    /// The page with its toolbar, drawn in a group where the terminal would
    /// be. `keyboard` marks the one element holding the window's focus
    /// handle when no terminal is drawn to hold it.
    pub(crate) fn render_browser(
        &mut self,
        slot: Slot,
        tab: &Tab,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = tab.id;
        let code = tab.place.is_editor();
        let loaded = tab.location.is_some();
        let attachment = match &tab.location {
            Some(Location::Local { file }) => file.attachment().map(ToOwned::to_owned),
            _ => None,
        };
        let external = match &tab.location {
            Some(Location::Web { url }) => Some(url.clone()),
            _ => None,
        };
        #[cfg(not(any(target_os = "macos", windows)))]
        let external_local = match &tab.location {
            Some(Location::Local { file }) => {
                Some((file.clone(), tab.scope.clone(), tab.origin.clone()))
            }
            _ => None,
        };
        #[cfg(any(target_os = "macos", windows))]
        let external_enabled = attachment.is_some() || external.is_some();
        #[cfg(not(any(target_os = "macos", windows)))]
        let external_enabled =
            attachment.is_some() || external.is_some() || external_local.is_some();
        let (annotate_button, panel) = if crate::browser::embedded() {
            let annotating = self.browser.annotations.armed(id);
            // The panel slides open and closed beside the page: its content
            // keeps its width and the edge moves.
            let shown = self
                .browser
                .annotations
                .panel_shown(id, crate::motion::now());
            let panel = (shown > 0.).then(|| {
                div()
                    .flex_none()
                    .h_full()
                    .w(px(self.notes_panel_width() * shown))
                    .overflow_hidden()
                    .child(self.render_annotations(tab, cx))
                    .into_any_element()
            });
            let button = {
                // Annotating needs the page itself, so a blank tab has nothing
                // to annotate.
                let enabled = loaded && crate::browser::embedded();
                let color = if annotating {
                    self.theme.text_on(self.theme.primary_wash())
                } else if enabled {
                    self.theme.foreground
                } else {
                    self.theme.muted
                };
                div()
                    .id("browser-annotate")
                    .debug_selector(move || slot.selector("browser-annotate"))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(24.))
                    .px(px(6.))
                    .rounded(px(crate::config::corners::CONTROL))
                    .when(annotating, |button| {
                        button.bg(rgb(self.theme.primary_wash()))
                    })
                    .text_color(rgb(color))
                    .child(
                        svg()
                            .path("icons/pencil.svg")
                            .size(px(13.))
                            .text_color(rgb(color)),
                    )
                    .child(fl!("browser-annotate"))
                    .when(enabled, |button| {
                        button
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(self.theme.active)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.toggle_annotating(id, window, cx);
                            }))
                    })
            };
            (Some(button), panel)
        } else {
            (None, None)
        };
        #[cfg(target_os = "macos")]
        let sharing = self.live_banner(id, cx);
        #[cfg(not(target_os = "macos"))]
        let sharing: Option<Div> = None;
        #[cfg(target_os = "macos")]
        if crate::browser::live::controlled(id, cx) {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .children(sharing)
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(fl!("browser-phone-in-use")),
                )
                .into_any_element();
        }
        let page = self.browser.pages.element(id);
        let failure = self.browser.failed.get(&id).cloned();
        let placeholder: SharedString = match (&failure, loaded) {
            (Some(message), _) => fl!("browser-page-failed", error = message.to_string()).into(),
            (None, false) => fl!("browser-page-empty").into(),
            (None, true) if !crate::browser::embedded() => self
                .xwayland_hint(cx)
                .unwrap_or_else(|| fl!("browser-page-unsupported").into()),
            (None, true) => fl!("browser-page-loading").into(),
        };
        let toolbar = div()
            .debug_selector(move || slot.selector("browser-toolbar"))
            .flex()
            .row()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(6.))
            .py(px(4.))
            .bg(rgb(self.theme.surface))
            .border_b_1()
            .border_color(rgb(self.theme.active))
            .child(self.toolbar_button(
                slot,
                "browser-back",
                crate::direction::icon("icons/arrow-left.svg"),
                loaded,
                cx,
                move |this, _, _| {
                    this.browser.pages.back(id);
                },
            ))
            .child(self.toolbar_button(
                slot,
                "browser-forward",
                crate::direction::icon("icons/arrow-right.svg"),
                loaded,
                cx,
                move |this, _, _| {
                    this.browser.pages.forward(id);
                },
            ))
            .child(self.toolbar_button(
                slot,
                "browser-reload",
                "icons/refresh.svg",
                loaded,
                cx,
                move |this, _, _| {
                    this.browser.pages.reload(id);
                },
            ))
            .child(
                div()
                    .id("browser-address")
                    .debug_selector(move || slot.selector("browser-address"))
                    .flex_1()
                    .min_w_0()
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        match event.keystroke.key.as_str() {
                            "enter" => this.submit_address(slot.id, id, window, cx),
                            "escape" => {
                                let tab = store(cx).and_then(|store| store.get(id)).cloned();
                                this.sync_address(slot.id, tab.as_ref(), true, window, cx);
                                window.focus(&this.focus, cx);
                            }
                            _ => return,
                        }
                        cx.stop_propagation();
                    }))
                    .child(self.group_address(slot.id, cx)),
            )
            // A split shows the window's flash once, in the group in use.
            .children(self.inline_flash_shown(slot).map(|(flash, shown)| {
                div()
                    .flex_none()
                    .opacity(shown)
                    .max_w(px(240.))
                    .truncate()
                    .text_color(rgb(flash.accent(&self.theme)))
                    .child(flash.text.clone())
            }))
            .children(self.zoom_chip(slot, tab, cx))
            .children(annotate_button)
            .child(self.toolbar_button(
                slot,
                "browser-external",
                "icons/external.svg",
                external_enabled,
                cx,
                move |this, window, cx| {
                    if let Some(path) = &attachment {
                        this.open_in_system_app(path.clone(), cx);
                        return;
                    }
                    if let Some(url) = &external {
                        cx.open_url(url.as_str());
                        return;
                    }
                    #[cfg(not(any(target_os = "macos", windows)))]
                    if let Some((file, scope, origin)) = &external_local {
                        let page = crate::browser::loopback::ServedPage {
                            file: file.clone(),
                            recipient: origin.clone().map(|pane_id| crate::browser::FeedbackKey {
                                scope: scope.clone(),
                                pane_id,
                            }),
                            daemon: None,
                            window: Some(window.window_handle().window_id().as_u64()),
                        };
                        let theme = this.theme.clone();
                        let url = {
                            let loopback =
                                cx.default_global::<crate::browser::loopback::Loopback>();
                            loopback.set_theme(&theme);
                            loopback.register(page)
                        };
                        match url {
                            Ok(url) => cx.open_url(&url),
                            Err(error) => {
                                tracing::warn!(%error, "Could not serve local page over loopback");
                            }
                        }
                    }
                    #[cfg(any(target_os = "macos", windows))]
                    let _ = (this, window);
                },
            ));
        let content = match (page, &failure, tab.place.editor()) {
            (Some(page), None, _) => self.page_area(page).into_any_element(),
            (_, _, Some(editor)) => self.render_editor_status(editor, failure.clone(), cx),
            _ => div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .flex_col()
                .gap(px(10.))
                .px_4()
                .text_color(rgb(self.theme.muted))
                .child(
                    div()
                        .debug_selector(move || slot.selector("browser-placeholder"))
                        .child(placeholder),
                )
                .children(
                    (failure.is_none() && !loaded)
                        .then(|| self.render_blank_ports(slot, id, cx))
                        .flatten(),
                )
                .into_any_element(),
        };
        let browser = div()
            .id(SharedString::from(slot.selector("browser")))
            .debug_selector(move || slot.selector("browser"))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            // Keeps window shortcuts reachable while the page does not hold
            // the keyboard; nothing here types into a terminal. A focus
            // handle belongs to one element, so a drawn terminal keeps it.
            .when(keyboard, |browser| browser.track_focus(&self.focus))
            // VS Code fills its tab: it is an editor, not a page to browse,
            // so it has no address, navigation, or notes of a browser's.
            .when(!code, |browser| browser.child(toolbar))
            .children(sharing)
            // A sticky flash wants a full read and a close button, which the
            // toolbar's one line has no room for.
            .when(!code, |browser| {
                browser.children(self.render_sticky_flash(slot, cx))
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(div().flex().flex_col().flex_1().min_w_0().child(content))
                    .children(panel.filter(|_| !code)),
            );
        self.with_ground(browser, rgb(self.theme.background))
    }

    /// The workspace's listening ports under a blank tab's prompt, each
    /// opening its page in this tab; None while it listens on none.
    fn render_blank_ports(&self, slot: Slot, id: TabId, cx: &mut Context<Self>) -> Option<Div> {
        let (_, _, listed) = self.focused_listening_ports()?;
        let theme = &self.theme;
        let chips = listed.ports.iter().filter_map(|port| {
            let link = port.link(listed.origin)?;
            let selector = slot.selector(&format!("blank-port-{}", port.number));
            Some(
                div()
                    .id(SharedString::from(selector.clone()))
                    .debug_selector(move || selector.clone())
                    .flex()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(2.))
                    .rounded(px(crate::config::corners::CONTROL))
                    .border_1()
                    .border_color(rgb(theme.active))
                    .cursor_pointer()
                    .hover(|chip| chip.bg(rgb(theme.active)))
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(theme.foreground))
                            .child(link.label()),
                    )
                    // A long process name gives way; the address stays whole.
                    .when(!port.process.is_empty(), |chip| {
                        chip.child(div().max_w(px(160.)).truncate().child(port.process.clone()))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_blank_port(slot.id, id, &link, window, cx);
                    })),
            )
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(6.))
                .children(chips),
        )
    }

    /// A port picked on a blank tab loads in that tab. A port behind an SSH
    /// tunnel opens as its status bar number does, once the tunnel is up.
    fn open_blank_port(
        &mut self,
        group: GroupId,
        id: TabId,
        link: &Link,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match link {
            Link::Page(url) => {
                self.visit(group, id, Location::Web { url: url.clone() }, window, cx);
            }
            Link::Tunnel(_) => {
                let Some((endpoint, workspace)) = self
                    .focused_listening_ports()
                    .map(|(endpoint, workspace, _)| (endpoint.to_owned(), workspace.to_owned()))
                else {
                    return;
                };
                self.open_port_link(&endpoint, &workspace, link, true, window, cx);
            }
        }
    }

    fn submit_address(
        &mut self,
        group: GroupId,
        id: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.group_address(group, cx).read(cx).text().to_owned();
        let Ok(url) = WebUrl::from_typed(&text) else {
            self.show_flash(Flash::warning(fl!("browser-address-invalid")), cx);
            return;
        };
        self.visit(group, id, Location::Web { url }, window, cx);
    }

    /// Loads `location` in tab `id`, shown in `group`.
    fn visit(
        &mut self,
        group: GroupId,
        id: TabId,
        location: Location,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        Store::update(cx, |store| store.visited(id, Some(location.clone()), None));
        if crate::browser::embedded() {
            // A page still being built goes there once built.
            self.browser.pages.load(id, &location);
            self.browser.pages.focus(id);
        }
        self.show_browser_tab_in(Some(group), id, window, cx);
    }
}
