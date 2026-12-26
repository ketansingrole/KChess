use crate::log::ResultExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::{
    EngineStatus, ReviewAuto, ReviewPause, ReviewStatus, SettingsFields,
};
use kchess_ui::direction::h_flex;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;

use super::{SettingsPage, choice};
use crate::core::AppCore;
use crate::reviews::ReviewHandle;
use crate::theme::Palette;
use crate::widgets::{self, Look};
use kchess_ui::icon;

const ENGINE_TAKES: u64 = 200 * 1024 * 1024;

const REVIEW_AUTO: [(ReviewAuto, kchess_ui::text::Message); 3] = [
    (ReviewAuto::Off, text::settings::OFF),
    (ReviewAuto::Recent, text::settings::LAST_30_DAYS),
    (ReviewAuto::All, text::settings::ALL),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Bundled,
    Downloaded,
    Custom,
}

fn source(settings: &SettingsFields, status: Option<&EngineStatus>) -> Source {
    let path = &settings.core.engine_path;
    if path.is_empty() {
        Source::Bundled
    } else if status.is_some_and(|status| *path == status.managed.path) {
        Source::Downloaded
    } else {
        Source::Custom
    }
}

pub(crate) fn engine_name(status: Option<&EngineStatus>) -> String {
    let Some(status) = status.filter(|status| status.ready) else {
        return String::new();
    };
    if status.bundled {
        text::settings::BUNDLED_STOCKFISH.into()
    } else if status.path == status.managed.path {
        match &status.managed.version {
            Some(version) => text::settings::downloaded_stockfish(version),
            None => text::settings::DOWNLOADED_STOCKFISH_2.into(),
        }
    } else {
        text::settings::YOUR_STOCKFISH.into()
    }
}

fn review_text(status: &ReviewStatus, auto: ReviewAuto) -> String {
    let waiting = status.waiting;
    if let Some(current) = &status.current {
        let more = if waiting > 0 {
            text::settings::more_waiting(waiting)
        } else {
            String::new()
        };
        return text::settings::reviewing_a_game_of_positions(current.done, current.total, &more);
    }
    match status.paused {
        Some(ReviewPause::Battery) => text::settings::PAUSED_WHILE_ON_BATTERY_POWER.into(),
        Some(ReviewPause::Engine) => text::settings::PAUSED_WHILE_THE_ENGINE_IS_IN.into(),
        Some(ReviewPause::Online) => text::settings::PAUSED_DURING_YOUR_ONLINE_GAME.into(),
        Some(ReviewPause::Off) => text::settings::GAMES_ARE_REVIEWED_WHEN_YOU_ASK.into(),
        _ if auto == ReviewAuto::Off => text::settings::GAMES_ARE_REVIEWED_WHEN_YOU_ASK.into(),
        _ if waiting > 0 => {
            text::settings::waiting(text::games_count(text::Count::of(waiting as f64)))
        }
        _ => text::settings::ALL_CAUGHT_UP.into(),
    }
}

impl SettingsPage {
    pub(super) fn refresh_engine(&mut self, cx: &mut Context<Self>) {
        let read = self.engine_reads.start();
        let status = cx
            .global::<AppCore>()
            .lookup(calls::EngineStatus { variant: None });
        let task = cx.spawn(async move |this, cx| {
            let status = status.await;
            this.update(cx, |this, cx| {
                if !this.engine_reads.is_current(read) {
                    return;
                }
                this.engine = status.warn_on_err();
                cx.notify();
            })
            .ok();
        });
        self.engine_reads.hold(task);
    }

    pub(crate) fn set_engine_path(
        &mut self,
        path: String,
        chosen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::settings::change(cx, move |settings| settings.core.engine_path = path);
        let saved = crate::settings::flush(cx);
        cx.spawn_in(window, async move |this, cx| {
            let _ = saved.await;
            let status = this
                .update(cx, |this, cx| {
                    let read = this.engine_reads.start();
                    let status = cx
                        .global::<AppCore>()
                        .request(calls::EngineStatus { variant: None });
                    (read, status)
                })
                .ok();
            let Some((read, status)) = status else { return };
            let status: Option<EngineStatus> = status.await.warn_on_err();
            this.update_in(cx, |this, window, cx| {
                if !this.engine_reads.is_current(read) {
                    return;
                }
                let ready = status.as_ref().is_some_and(|status| status.ready);
                this.engine = status;
                if chosen && !ready {
                    window.push_notice(text::settings::THAT_FILE_DID_NOT_START_AS, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn choose_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = kchess_ui_app::file_prompt::choose_file(text::settings::CHOOSE, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = chosen.await.map(|path| path.to_string_lossy().to_string()) else {
                return;
            };
            let trusted = this
                .update(cx, |_, cx| {
                    cx.global::<AppCore>()
                        .request(calls::TrustEnginePath { path: path.clone() })
                })
                .ok();
            if let Some(trusted) = trusted {
                trusted.await.log_err();
            }
            this.update_in(cx, |this, window, cx| {
                this.set_engine_path(path, true, window, cx)
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn install_engine_with_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.engine_busy {
            return;
        }
        let this = cx.entity().downgrade();
        crate::room::with_room(
            Some(ENGINE_TAKES),
            text::settings::DOWNLOAD_ANYWAY.as_str(),
            window,
            cx,
            move |window, cx| {
                this.update(cx, |this, cx| this.install_engine(window, cx))
                    .ok();
            },
        );
    }

    fn install_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.engine_busy {
            return;
        }
        let had_download = self
            .engine
            .as_ref()
            .is_some_and(|status| status.managed.installed);
        self.engine_busy = true;
        self.downloads
            .update(cx, |downloads, cx| downloads.stockfish_started(cx));
        cx.notify();
        let install = cx.global::<AppCore>().request(calls::InstallEngine {});
        cx.spawn_in(window, async move |this, cx| {
            let result = install.await;
            this.update_in(cx, |this, window, cx| {
                this.engine_busy = false;
                this.downloads
                    .update(cx, |downloads, cx| downloads.stockfish_ended(cx));
                let result = match result {
                    Ok(result) => result,
                    Err(cause) => {
                        kchess_ui_app::notifications::error(
                            Some(text::settings::COULD_NOT_DOWNLOAD_STOCKFISH.as_str()),
                            kchess_ui_app::loading::failure("engine", &cause),
                            window,
                            cx,
                        );
                        cx.notify();
                        return;
                    }
                };
                let version = result.version;
                if !result.updated {
                    window.push_notice(
                        SharedString::from(text::settings::you_already_have_the_latest_stockfish(
                            &version,
                        )),
                        cx,
                    );
                    this.refresh_engine(cx);
                } else if had_download {
                    window.push_notice(
                        SharedString::from(text::settings::stockfish_updated_to(&version)),
                        cx,
                    );
                    this.refresh_engine(cx);
                } else {
                    window.push_notice(
                        SharedString::from(text::settings::stockfish_downloaded(&version)),
                        cx,
                    );
                    this.set_engine_path(result.path, false, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn ask_delete_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            text::settings::DELETE_DOWNLOADED_STOCKFISH,
            text::settings::THIS_REMOVES_THE_COPY_KCHESS_DOWNLOADED,
            text::settings::DELETE,
            move |window, cx| {
                page.update(cx, |page, cx| page.delete_engine(window, cx))
                    .ok();
            },
        );
    }

    fn delete_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let managed = self
            .engine
            .as_ref()
            .map(|status| status.managed.path.clone())
            .unwrap_or_default();
        self.engine_busy = true;
        cx.notify();
        let delete = cx.global::<AppCore>().request(calls::DeleteEngine {});
        cx.spawn_in(window, async move |this, cx| {
            let result = delete.await;
            this.update_in(cx, |this, window, cx| {
                this.engine_busy = false;
                if let Err(cause) = result {
                    kchess_ui_app::notifications::error(
                        Some(text::settings::COULD_NOT_DELETE_STOCKFISH.as_str()),
                        kchess_ui_app::loading::failure("engine", &cause),
                        window,
                        cx,
                    );
                    cx.notify();
                    return;
                }
                let in_use = cx
                    .global::<crate::settings::SettingsHandle>()
                    .0
                    .read(cx)
                    .settings
                    .core
                    .engine_path
                    == managed;
                if in_use {
                    this.set_engine_path(String::new(), false, window, cx);
                } else {
                    this.refresh_engine(cx);
                }
                window.push_notice(text::settings::DOWNLOADED_STOCKFISH_DELETED, cx);
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn engine_option(
        &self,
        title: impl Into<SharedString>,
        description: String,
        badge: Option<&'static str>,
        buttons: Vec<AnyElement>,
        palette: &Palette,
    ) -> AnyElement {
        let head = v_flex()
            .min_w_0()
            .gap(space::XS)
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        div()
                            .text_label()
                            .text_color(palette.highlighted)
                            .truncate()
                            .child(title.into()),
                    )
                    .when_some(badge, |head, badge| {
                        head.child(widgets::badge(badge, Look::Primary, palette))
                    }),
            )
            .child(widgets::caption(description, palette));
        let controls = h_flex().flex_wrap().gap(space::S).children(buttons);
        if self.narrow() {
            v_flex()
                .gap(space::S)
                .child(head)
                .child(controls)
                .into_any_element()
        } else {
            crate::widgets::resettable_row(head.min_w(px(200.)), controls, None).into_any_element()
        }
    }

    fn use_button(&self, id: &'static str, path: String, cx: &Context<Self>) -> AnyElement {
        let busy = self.engine_busy;
        Button::new(id)
            .outline()
            .small()
            .label(text::settings::USE)
            .disabled(busy)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_engine_path(path.clone(), false, window, cx)
            }))
            .into_any_element()
    }

    fn downloaded_buttons(
        &self,
        managed: Option<&kchess_contracts::types::EngineManaged>,
        source: Source,
        can_download: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let busy = self.engine_busy;
        let installed = managed.is_some_and(|managed| managed.installed);
        let mut downloaded_buttons = Vec::new();
        if installed && source != Source::Downloaded {
            let path = managed
                .map(|managed| managed.path.clone())
                .unwrap_or_default();
            downloaded_buttons.push(self.use_button("engine-use-downloaded", path, cx));
        }
        if can_download {
            downloaded_buttons.push(
                Button::new("engine-download")
                    .outline()
                    .small()
                    .icon(icon("download"))
                    .label(if installed {
                        text::settings::CHECK_FOR_UPDATE
                    } else {
                        text::settings::DOWNLOAD
                    })
                    .loading(busy)
                    .disabled(busy)
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.install_engine_with_room(window, cx)
                        }),
                    )
                    .into_any_element(),
            );
        }
        if installed {
            downloaded_buttons.push(
                Button::new("engine-delete")
                    .ghost()
                    .small()
                    .icon(icon("trash-2"))
                    .label(text::settings::DELETE)
                    .text_color(palette.error)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.ask_delete_engine(window, cx)))
                    .into_any_element(),
            );
        }
        downloaded_buttons
    }

    fn review_card(
        &self,
        settings: &SettingsFields,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let review = cx.global::<ReviewHandle>().0.read(cx).status.clone();
        let auto = settings.core.review_auto;
        let review_rows = self
            .rows()
            .row(
                text::settings::REVIEW_MY_GAMES_AUTOMATICALLY,
                Some(text::settings::RUNS_IN_THE_BACKGROUND_AFTER_SYNCING.into()),
                choice(
                    "review-auto",
                    &super::items(&REVIEW_AUTO),
                    auto,
                    |s, value| s.core.review_auto = value,
                    palette,
                ),
                Some(super::defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::ReviewAuto,
                    settings,
                    |d| super::name_of(&REVIEW_AUTO, d.core.review_auto),
                )),
                palette,
            )
            .switch("review-battery", settings, auto != ReviewAuto::Off, palette);
        review_rows
            .card_under(
                Some(
                    widgets::setting_info(
                        text::settings::GAME_REVIEW,
                        Some(review_text(&review, auto).into()),
                        palette,
                    )
                    .into_any_element(),
                ),
                palette,
            )
            .into_any_element()
    }

    pub(super) fn engine(
        &self,
        settings: &SettingsFields,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let status = self.engine.as_ref();
        let ready = status.is_some_and(|status| status.ready);
        let name = engine_name(status);
        let source = source(settings, status);
        let busy = self.engine_busy;
        let managed = status.map(|status| status.managed.clone());
        let can_download = status.is_some_and(|status| status.can_download);
        let downloaded = match &managed {
            Some(managed) if managed.installed => managed.version.as_ref().map_or_else(
                || text::settings::INSTALLED.to_string(),
                text::settings::version,
            ),
            _ if status.is_some() && !can_download => {
                text::settings::NO_OFFICIAL_DOWNLOAD_IS_AVAILABLE_FOR.into()
            }
            _ => text::settings::OFFICIAL_NATIVE_BUILD.into(),
        };
        let custom = if source == Source::Custom {
            settings.core.engine_path.clone()
        } else {
            text::settings::STOCKFISH_EXECUTABLE.into()
        };
        let mut bundled_buttons = Vec::new();
        if source != Source::Bundled {
            bundled_buttons.push(self.use_button("engine-use-bundled", String::new(), cx));
        }
        let downloaded_buttons =
            self.downloaded_buttons(managed.as_ref(), source, can_download, palette, cx);
        let custom_buttons = vec![
            Button::new("engine-choose")
                .outline()
                .small()
                .icon(icon("folder-open"))
                .label(text::settings::CHOOSE_FILE)
                .disabled(busy)
                .on_click(cx.listener(|this, _, window, cx| this.choose_engine(window, cx)))
                .into_any_element(),
        ];
        let status_badge = if ready {
            widgets::badge(text::settings::READY, Look::Success, palette)
                .child(icon("circle-check").size(icon_size::SMALL))
        } else {
            widgets::badge(text::settings::NOT_FOUND, Look::Warning, palette)
                .child(icon("triangle-alert").size(icon_size::SMALL))
        };
        let mut rows = self.rows().row(
            text::settings::STATUS,
            Some(if ready && !name.is_empty() {
                name.into()
            } else {
                text::settings::CHOOSE_AN_AVAILABLE_ENGINE_BELOW.into()
            }),
            h_flex().child(status_badge),
            None,
            palette,
        );
        rows.rows.push(self.engine_option(
            text::settings::BUNDLED_STOCKFISH_19_LITE,
            text::settings::INCLUDED.into(),
            (source == Source::Bundled).then_some(text::settings::IN_USE.as_str()),
            bundled_buttons,
            palette,
        ));
        if !kchess_host::app_store() {
            rows.rows.push(self.engine_option(
                text::settings::DOWNLOADED_STOCKFISH_2,
                downloaded,
                (source == Source::Downloaded).then_some(text::settings::IN_USE.as_str()),
                downloaded_buttons,
                palette,
            ));
            rows.rows.push(self.engine_option(
                text::settings::YOUR_OWN_EXECUTABLE,
                custom,
                (source == Source::Custom).then_some(text::settings::IN_USE.as_str()),
                custom_buttons,
                palette,
            ));
        }
        v_flex()
            .gap(space::L)
            .child(rows.card(palette))
            .children(self.lichess_engines(cx, palette))
            .child(self.review_card(settings, palette, cx))
    }
}
