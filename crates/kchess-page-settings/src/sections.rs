use super::*;

impl SettingsPage {
    pub(super) fn gameplay(
        &self,
        settings: &SettingsFields,
        window: &Window,
        palette: &Palette,
    ) -> Div {
        let frontend = &settings.frontend;
        let levels = settings.core.engine_levels.clone();
        let ladder_ids: Vec<EngineLevel> = self.ladder.iter().map(|rung| rung.id).collect();
        let (count, width) = columns(self.inner_width(window), px(192.), px(24.));
        let checkboxes = h_flex()
            .flex_wrap()
            .gap_x(space::XXL)
            .gap_y(space::M)
            .children(self.ladder.iter().map(|rung| {
                let on = levels.contains(&rung.id);
                let id = rung.id;
                let ladder_ids = ladder_ids.clone();
                Checkbox::new(SharedString::from(format!("level-{}", rung.label)))
                    .w(width - px(0.01) * count as f32)
                    .checked(on)
                    .disabled(on && levels.len() == 1)
                    .label(rung.label.clone())
                    .child(widgets::caption(
                        match rung.elo {
                            Some(elo) if elo != 0. => format!("~{elo}"),
                            _ => text::FULL_STRENGTH.into(),
                        },
                        palette,
                    ))
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        let ladder_ids = ladder_ids.clone();
                        crate::settings::change(cx, move |s| {
                            if let Some(levels) = levels_in_ladder_order_keeping_one(
                                &ladder_ids,
                                &s.core.engine_levels,
                                id,
                                checked,
                            ) {
                                s.core.engine_levels = levels;
                            }
                        });
                    })
            }));
        let mut rows = self
            .rows()
            .switch("legal-moves", settings, true, palette)
            .switch("premove", settings, true, palette)
            .switch("confirm-move", settings, true, palette)
            .row(
                text::settings::PAWN_PROMOTION,
                None,
                choice(
                    "promotion",
                    &items(&PROMOTIONS),
                    frontend.promotion,
                    |s, value| s.frontend.promotion = value,
                    palette,
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::Promotion,
                    settings,
                    |d| name_of(&PROMOTIONS, d.frontend.promotion),
                )),
                palette,
            )
            .stacked(
                text::settings::COMPUTER_LEVELS.as_str(),
                Some(text::settings::APPROXIMATE_ENGINE_RATINGS.as_str()),
                checkboxes,
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::EngineLevels,
                    settings,
                    |d| text::settings::levels(d.core.engine_levels.len()).into(),
                )),
                palette,
            );
        for id in ["opening-names", "blindfold", "zen-mode", "puzzle-next"] {
            rows = rows.switch(id, settings, true, palette);
        }
        rows.card(palette)
    }

    pub(super) fn gestures(&self, settings: &SettingsFields, palette: &Palette) -> Div {
        let frontend = &settings.frontend;
        self.rows()
            .switch("swipe-navigation", settings, true, palette)
            .switch(
                "swipe-indicator",
                settings,
                frontend.swipe_navigation,
                palette,
            )
            .card(palette)
    }

    pub(super) fn online(&self, settings: &SettingsFields, palette: &Palette) -> Div {
        self.rows()
            .switch("receive-challenges", settings, true, palette)
            .switch("online-chat", settings, true, palette)
            .row(
                text::settings::CHECK_CORRESPONDENCE_GAMES,
                Some(text::settings::ONLY_WHILE_KCHESS_IS_OPEN.into()),
                widgets::setting_field(
                    Select::new(&self.poll)
                        .accessibility_label(text::settings::CHECK_CORRESPONDENCE_GAMES),
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::CorrespondencePoll,
                    settings,
                    |d| name_of(&POLL_MINUTES, d.core.correspondence_poll),
                )),
                palette,
            )
            .card(palette)
    }

    pub(super) fn analysis(&self, settings: &SettingsFields, palette: &Palette) -> Div {
        self.rows()
            .switch("cloud-eval", settings, true, palette)
            .card(palette)
    }

    pub(super) fn sound(&self, settings: &SettingsFields, palette: &Palette, cx: &App) -> Div {
        let frontend = &settings.frontend;
        let speaks = frontend.speak_moves != kchess_contracts::types::SpeakMoves::Off;
        let rows = self
            .rows()
            .switch("sound", settings, true, palette)
            .row(
                text::settings::SOUND_THEME,
                None,
                widgets::setting_field(
                    Select::new(&self.sound_theme)
                        .disabled(!frontend.sound_enabled)
                        .accessibility_label(text::settings::SOUND_THEME),
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::SoundTheme,
                    settings,
                    |d| name_of(&SOUND_THEMES, d.frontend.sound_theme),
                )),
                palette,
            )
            .row(
                text::settings::VOLUME,
                Some(format!("{}%", (frontend.sound_volume * 100.).round()).into()),
                widgets::setting_field(
                    Slider::new(&self.volume)
                        .disabled(!frontend.sound_enabled && !speaks)
                        .accessibility_label(text::settings::VOLUME),
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::SoundVolume,
                    settings,
                    |d| format!("{}%", (d.frontend.sound_volume * 100.).round()).into(),
                )),
                palette,
            );
        self.speech
            .rows(rows, settings, palette, cx)
            .switch("speak-results", settings, speaks, palette)
            .card(palette)
    }

    pub(super) fn send_test(&mut self, cx: &mut Context<Self>) {
        const DELAY: u64 = 5;
        self.test_pending = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            for left in (1..=DELAY).rev() {
                this.update(cx, |this, cx| {
                    this.test_note =
                        Some(text::settings::switch_to_another_app_now_sending(left).into());
                    cx.notify();
                })
                .ok();
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
            }
            this.update(cx, |this, cx| {
                let outcome = kchess_ui_app::notifications::announce(
                    kchess_ui_app::notifications::Announcement {
                        kind: kchess_contracts::types::NotificationKind::Test,
                        title: text::settings::KCHESS_NOTIFICATIONS.into(),
                        body: text::settings::THIS_IS_HOW_GAME_ALERTS_WILL.into(),
                        link: kchess_contracts::types::NotificationLink::None,
                        key: None,
                    },
                    cx,
                );
                use kchess_ui_app::notifications::Outcome;
                this.test_note = Some(
                    match outcome {
                        Outcome::InApp => text::settings::SHOWN_INSIDE_KCHESS_SWITCH_TO_ANOTHER,
                        Outcome::System => text::settings::SENT_IF_NOTHING_APPEARED_CHECK_KCHESS,
                        Outcome::Disabled => text::settings::NOTIFICATIONS_ARE_TURNED_OFF,
                        Outcome::CategoryOff => text::settings::THAT_KIND_OF_NOTIFICATION_IS_TURNED,
                        Outcome::WindowState | Outcome::Redundant => {
                            text::settings::ALERTS_ARE_OFF_FOR_THE_CURRENT
                        }
                    }
                    .into(),
                );
                this.test_pending = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn background(&self, settings: &SettingsFields, palette: &Palette, cx: &App) -> Div {
        let frontend = &settings.frontend;
        let shown = kchess_ui_app::background::chosen(frontend.close_action);
        let hint = (shown == CloseAction::Background
            && !kchess_ui_app::background::keeps_running_with(
                frontend.close_action,
                crate::host::tray_shown(cx),
            ))
        .then(|| {
            if crate::host::tray_unavailable(cx).is_some() {
                text::settings::NO_SYSTEM_TRAY_WAS_FOUND_SO.text()
            } else {
                text::settings::QUITS_WHILE_THE_TRAY_ICON_IS.text()
            }
        });
        let mut rows = self
            .rows()
            .row(
                text::settings::WHEN_YOU_CLOSE_THE_WINDOW,
                hint,
                choice(
                    "close-action",
                    &items(&CLOSES),
                    shown,
                    |s, value| {
                        s.frontend.close_action =
                            if kchess_ui_app::background::chosen(CloseAction::Default) == value {
                                CloseAction::Default
                            } else {
                                value
                            };
                    },
                    palette,
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::CloseAction,
                    settings,
                    |d| {
                        name_of(
                            &CLOSES,
                            kchess_ui_app::background::chosen(d.frontend.close_action),
                        )
                    },
                )),
                palette,
            )
            .switch("show-tray", settings, true, palette);
        if kchess_ui_app::background::opens_at_login_here() {
            rows = rows.switch("open-at-login", settings, true, palette);
        }
        rows.card(palette)
    }

    pub(super) fn notifications(
        &self,
        settings: &SettingsFields,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let frontend = &settings.frontend;
        let enabled = frontend.notifications_enabled;
        let mut rows = self.rows().switch("notifications", settings, true, palette);
        for id in [
            "notify-active",
            "notify-background",
            "notify-opponent",
            "notify-low-time",
            "notify-games",
            "notify-computer",
            "notify-challenges",
            "notify-following",
            "notify-sound",
        ] {
            rows = rows.switch(id, settings, enabled, palette);
        }
        rows.row(
            text::settings::TRY_IT,
            Some(
                self.test_note
                    .clone()
                    .unwrap_or_else(|| text::settings::SENDS_A_SAMPLE_IN_5_SECONDS.into()),
            ),
            h_flex()
                .gap(space::S)
                .child(
                    Button::new("notify-system")
                        .ghost()
                        .icon(icon("settings-2"))
                        .label(text::settings::SYSTEM_SETTINGS)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let url = if cfg!(target_os = "macos") {
                                Some("x-apple.systempreferences:com.apple.Notifications-Settings.extension")
                            } else if cfg!(target_os = "windows") {
                                Some("ms-settings:notifications")
                            } else {
                                None
                            };
                            match url {
                                Some(url) => cx.open_url(url),
                                None => {
                                    this.test_note = Some(
                                        text::settings::OPEN_YOUR_SYSTEM_NOTIFICATION_SETTINGS_AND.into(),
                                    );
                                    cx.notify();
                                }
                            }
                        })),
                )
                .child(
                    Button::new("notify-test")
                        .outline()
                        .icon(icon("bell-ring"))
                        .label(text::settings::SEND_TEST)
                        .disabled(self.test_pending)
                        .on_click(cx.listener(|this, _, _, cx| this.send_test(cx))),
                ),
            None,
            palette,
        )
        .card(palette)
    }
}
