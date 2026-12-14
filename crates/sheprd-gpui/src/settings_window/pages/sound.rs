//! Desktop alert sounds and opt-in theme previews.
// i18n: migrated
use super::{SettingsWindow, on_value, ui};
use crate::{
    config::{SoundTheme, preferences::Preference},
    i18n::fl,
    settings_window::inputs::NumberField,
};
use gpui::{prelude::*, *};
use sheprd_client::protocol::SemanticNotificationSound as Sound;

impl SettingsWindow {
    pub(in crate::settings_window) fn render_sound(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let enabled = self.config.sound.enabled;
        let mut toggle = ui::row(theme, "sound-enabled", fl!("settings-sound-enabled"))
            .description(fl!("settings-sound-enabled-description"));
        if enabled && self.shared.as_ref().is_some_and(|s| !s.sound_enabled) {
            toggle = toggle
                .description(fl!("settings-sound-shared-off"))
                .control(
                    ui::button(
                        theme,
                        "sound-open-notifications",
                        fl!("settings-section-notifications"),
                        true,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.select_section(
                            crate::settings_window::Section::Notifications,
                            window,
                            cx,
                        )
                    })),
                );
        }
        let playback = ui::card(theme)
            .child(toggle.switch(self.preference_toggle(
                "sound-enabled-toggle",
                enabled,
                Preference::SoundEnabled(!enabled),
                cx,
            )))
            .child(self.volume_row(cx));
        let previews = self.source.upgrade().is_some()
            && self.config.sound.volume > 0
            && !crate::sound::muted();
        let mut rows = vec![
            ui::row(theme, "sound-theme", fl!("settings-sound-theme")).description(if previews {
                fl!("settings-sound-theme-description")
            } else {
                fl!("settings-sound-no-preview")
            }),
        ];
        for &choice in SoundTheme::ALL {
            rows.push(self.sound_choice(choice, previews, cx));
        }
        div()
            .flex()
            .flex_col()
            .child(playback)
            .child(ui::section(
                theme,
                &fl!("settings-sound-themes"),
                Some(ui::Source::Sheprd),
            ))
            .child(ui::rows_card(theme, rows))
    }

    fn sound_choice(&self, choice: SoundTheme, previews: bool, cx: &mut Context<Self>) -> ui::Row {
        let theme = &self.theme;
        let (title, description) = match choice {
            SoundTheme::Classic => (
                fl!("settings-sound-classic"),
                fl!("settings-sound-classic-description"),
            ),
            SoundTheme::Orc => (
                fl!("settings-sound-orc"),
                fl!("settings-sound-orc-description"),
            ),
            SoundTheme::Duck => (
                fl!("settings-sound-duck"),
                fl!("settings-sound-duck-description"),
            ),
            SoundTheme::Arcade => (
                fl!("settings-sound-arcade"),
                fl!("settings-sound-arcade-description"),
            ),
        };
        let selected = self.config.sound.theme == choice;
        let id = format!("sound-{}", choice.as_str());
        let pick = format!("{id}-select");
        let select = if selected {
            ui::primary_button(theme, pick, fl!("settings-sound-selected"), true).cursor_default()
        } else {
            ui::button(theme, pick, fl!("settings-sound-use"), true).on_click(cx.listener(
                move |this, _, _, cx| this.save_preference(Preference::SoundTheme(choice), cx),
            ))
        }
        .role(Role::RadioButton)
        .aria_label(title.clone())
        .aria_toggled(if selected {
            Toggled::True
        } else {
            Toggled::False
        });
        let mut row = ui::row(theme, id.clone(), title).description(description);
        if self.viewport_width - self.navigation_width.width(self.viewport_width) < 600. {
            row = row.stacked();
        }
        for (sound, key, label) in [
            (Sound::Done, "done", fl!("settings-sound-done")),
            (Sound::Request, "request", fl!("settings-sound-request")),
        ] {
            row = row.control(
                ui::button(theme, format!("{id}-{key}"), label, previews).when(
                    previews,
                    |button| {
                        button
                            .active(|s| {
                                s.bg(rgb(theme.primary()))
                                    .text_color(rgb(theme.text_on(theme.primary())))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let queued = this
                                    .source
                                    .upgrade()
                                    .is_some_and(|s| s.read(cx).sound.audition(sound, choice));
                                this.status = (!queued).then(|| fl!("settings-sound-busy"));
                                cx.notify();
                            }))
                    },
                ),
            );
        }
        row.control(select)
    }

    /// The local sound volume: a slider and a typed percentage, editable
    /// even where Herdr's shared sound settings are read-only, since it lives
    /// in this app's own file.
    fn volume_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let on_change = on_value(cx, |this, change, _, cx| {
            this.commit_number(NumberField::SoundVolume, change, cx)
        });
        let value = self.number_value(
            NumberField::SoundVolume,
            f32::from(self.config.sound.volume),
        );
        let view = cx.entity().downgrade();
        ui::row(&self.theme, "notif-volume", fl!("settings-notif-volume"))
            .last()
            .description(fl!("settings-notif-volume-description"))
            .control(ui::number(
                &self.theme,
                ui::Number {
                    id: NumberField::SoundVolume.selector(),
                    value,
                    range: NumberField::SoundVolume.range(),
                    unit: ui::Unit::Percent,
                    look: ui::Look::Slider,
                    enabled: true,
                },
                self.number_edit_for(NumberField::SoundVolume),
                on_change,
                move |window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.begin_number_edit(NumberField::SoundVolume, value, window, cx)
                    });
                },
            ))
    }
}
