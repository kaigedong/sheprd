//! Notifications: delivery, in-app toasts, and sound.
// i18n: migrated
use super::{SettingsWindow, TOAST_POSITIONS, on_value, position_name, position_names, ui};
use crate::settings_window::inputs::{DropdownField, NumberField};
use crate::{
    config::{NotificationDelivery, QuietHours, preferences::Preference},
    herdr_settings::Edit,
    i18n::fl,
};
use gpui::{prelude::*, *};

impl SettingsWindow {
    pub(in crate::settings_window) fn render_notifications(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let ready = self.controls_shared_ready();
        let shared = self.shared.as_ref();
        let overrides = self.config.notification_overrides;
        let delivery = overrides.delivery();
        let when_closed = overrides.when_closed();
        let position = overrides
            .position()
            .and_then(|p| TOAST_POSITIONS.iter().position(|(c, _)| *c == p));
        let position_names = position_names(&TOAST_POSITIONS);
        let base_position = crate::config::NotificationConfig::default().position;
        let base_position = position_name(&TOAST_POSITIONS, &base_position);
        let sound = shared.is_some_and(|shared| shared.sound_enabled);
        let finished = self.config.notifications.finished;
        let delivery_card = ui::card(theme)
            .child(
                ui::row(theme, "notif-delivery", fl!("settings-notif-delivery"))
                    .description(fl!("settings-notif-delivery-description"))
                    .stacked()
                    .control(ui::segmented(
                        theme,
                        "notif-delivery-control",
                        &[
                            (
                                NotificationDelivery::Off,
                                fl!("settings-notifications-delivery-off"),
                            ),
                            (
                                NotificationDelivery::App,
                                fl!("settings-notifications-delivery-herdr"),
                            ),
                            (
                                NotificationDelivery::System,
                                fl!("settings-notifications-delivery-system"),
                            ),
                        ],
                        Some(delivery),
                        true,
                        on_value(cx, |this, mode, _, cx| {
                            this.save_preference(Preference::NotificationDelivery(Some(mode)), cx)
                        }),
                    )),
            )
            .child(
                self.when_closed_status(
                    ui::row(
                        theme,
                        "notif-when-closed",
                        fl!("settings-notif-when-closed"),
                    ),
                    delivery == NotificationDelivery::System && when_closed,
                    cx,
                )
                .switch(
                    ui::toggle(
                        theme,
                        "notif-when-closed-toggle",
                        when_closed && delivery == NotificationDelivery::System,
                        delivery == NotificationDelivery::System,
                    )
                    .when(delivery == NotificationDelivery::System, |toggle| {
                        toggle.on_click(cx.listener(move |this, _, _, cx| {
                            this.save_preference(
                                Preference::NotificationWhenClosed(!when_closed),
                                cx,
                            )
                        }))
                    }),
                ),
            )
            .child(
                ui::row(theme, "notif-finished", fl!("settings-notif-finished"))
                    .tag(ui::Source::Sheprd)
                    .description(fl!("settings-notifications-finished-description"))
                    .switch(self.preference_toggle(
                        "notif-finished-toggle",
                        finished,
                        Preference::NotificationFinished(!finished),
                        cx,
                    )),
            )
            .child(self.quiet_hours_row(cx).last());

        let toasts_card = ui::card(theme).child(self.delay_row(cx)).child(
            ui::row(theme, "notif-position", fl!("settings-notif-position"))
                .description(fl!("settings-notifications-position-description"))
                .last()
                .control(self.override_dropdown(
                    DropdownField::ToastPosition,
                    &base_position,
                    &position_names,
                    position,
                    cx,
                )),
        );

        let sound_card =
            ui::card(theme).child(
                self.gate_shared(
                    ui::row(theme, "notif-sound", fl!("settings-notif-sound"))
                        .tag(ui::Source::Herdr)
                        .description(fl!("settings-notif-sound-description"))
                        .last(),
                )
                .control(
                    ui::button(
                        theme,
                        "notif-open-sound",
                        fl!("settings-section-sound"),
                        true,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.select_section(crate::settings_window::Section::Sound, window, cx)
                    })),
                )
                .switch(
                    ui::toggle(theme, "notif-sound-toggle", sound, ready).when(ready, |toggle| {
                        toggle.on_click(cx.listener(move |this, _, _, cx| {
                            this.save_shared(Edit::Sound(!sound), cx)
                        }))
                    }),
                ),
            );

        div()
            .flex()
            .flex_col()
            .child(ui::section(
                theme,
                &fl!("settings-notifications-section-delivery"),
                Some(ui::Source::Sheprd),
            ))
            .child(delivery_card)
            .child(ui::section(
                theme,
                &fl!("settings-notifications-section-toasts"),
                Some(ui::Source::Sheprd),
            ))
            .child(toasts_card)
            .child(ui::section(
                theme,
                &fl!("settings-notifications-section-sound"),
                None,
            ))
            .child(sound_card)
            .children(self.suggestions_settings(cx))
    }

    /// The "when closed" row's description, with what the service last
    /// said while it should run, and a dot for how it is doing.
    fn when_closed_status(&self, row: ui::Row, wanted: bool, cx: &Context<Self>) -> ui::Row {
        use crate::window::system_notifications::{ServiceState, service_state};
        let base = fl!("settings-notif-when-closed-description");
        let state = wanted.then(|| service_state(cx)).flatten();
        let (status, color) = match state {
            None => return row.description(base),
            Some(ServiceState::Running) => (
                fl!("settings-notif-when-closed-running"),
                self.theme.palette[2],
            ),
            Some(ServiceState::Stopped) => (
                fl!("settings-notif-when-closed-stopped"),
                self.theme.palette[3],
            ),
            Some(ServiceState::Missing) => (
                fl!("settings-notif-when-closed-missing"),
                self.theme.palette[3],
            ),
            Some(ServiceState::Failed(error)) => (
                fl!("settings-notif-when-closed-failed", error = error),
                self.theme.palette[1],
            ),
        };
        row.description(format!("{base} {status}"))
            .dot(self.theme.ink(color))
    }

    /// The quiet hours, from common windows. One set by hand in the config
    /// file stays on offer.
    fn quiet_hours_row(&self, cx: &mut Context<Self>) -> ui::Row {
        const FIELD: DropdownField = DropdownField::QuietHours;
        let configured = self.config.notifications.quiet_hours;
        let choices = quiet_hours_choices(configured);
        let selected = choices
            .iter()
            .position(|choice| *choice == configured)
            .unwrap_or(0);
        let options: Vec<SharedString> = choices
            .iter()
            .map(|choice| {
                SharedString::from(choice.map_or_else(
                    || fl!("settings-notifications-quiet-off"),
                    |hours| hours.to_string(),
                ))
            })
            .collect();
        self.dropdown_row(
            cx,
            FIELD,
            "notif-quiet-hours",
            fl!("settings-notif-quiet-hours"),
            fl!("settings-notif-quiet-hours-description"),
            options,
            selected,
            true,
        )
        .tag(ui::Source::Sheprd)
    }

    /// The delay in seconds: a typed field with steppers, and a reset when the
    /// local file overrides Herdr's delay.
    fn delay_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let overridden = self.config.notification_overrides.delay_seconds().is_some();
        let on_change = on_value(cx, |this, change, _, cx| {
            this.commit_number(NumberField::ToastDelay, change, cx)
        });
        let value = self.config.notifications.delay_seconds as f32;
        let view = cx.entity().downgrade();
        ui::row(&self.theme, "notif-delay", fl!("settings-notif-delay"))
            .description(fl!("settings-notifications-delay-description"))
            .control(ui::number(
                &self.theme,
                ui::Number {
                    id: NumberField::ToastDelay.selector(),
                    value,
                    range: NumberField::ToastDelay.range(),
                    unit: ui::Unit::Seconds,
                    look: ui::Look::Steppers,
                    enabled: true,
                },
                self.number_edit_for(NumberField::ToastDelay),
                on_change,
                move |window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.begin_number_edit(NumberField::ToastDelay, value, window, cx)
                    });
                },
            ))
            .when(overridden, |row| {
                row.control(
                    ui::button(
                        &self.theme,
                        "notif-delay-reset",
                        fl!("settings-notifications-delay-reset"),
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.save_preference(Preference::NotificationDelay(None), cx)
                    })),
                )
            })
    }
}

/// What the quiet hours row offers: off, the common windows, and `configured`
/// when it is none of them.
pub(in crate::settings_window) fn quiet_hours_choices(
    configured: Option<QuietHours>,
) -> Vec<Option<QuietHours>> {
    let mut choices = vec![
        None,
        Some(QuietHours::at_hours(20, 8)),
        Some(QuietHours::at_hours(21, 7)),
        Some(QuietHours::at_hours(22, 7)),
        Some(QuietHours::at_hours(22, 8)),
        Some(QuietHours::at_hours(23, 7)),
    ];
    if !choices.contains(&configured) {
        choices.push(configured);
    }
    choices
}
