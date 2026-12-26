use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

use super::{Section, SettingsPage};
use crate::core::AppCore;
use crate::log::ResultExt as _;
use crate::theme::Palette;
use crate::widgets::{self, DownloadRow, format_bytes};
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_app::accounts::StorageShown;
use kchess_ui_nav::page::Page;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Measured {
    pub app: Option<u64>,
    pub profile: Option<u64>,
    pub databases: u64,
    pub puzzles: u64,
    pub own: u64,
    pub speech: u64,
    pub engine: u64,
    pub tablebases: u64,
    pub human_model: u64,
    pub leftovers: u64,
}

impl Measured {
    fn named(&self) -> u64 {
        [
            self.databases,
            self.puzzles,
            self.own,
            self.speech,
            self.engine,
            self.tablebases,
            self.human_model,
            self.leftovers,
        ]
        .into_iter()
        .fold(0u64, u64::saturating_add)
    }

    pub(crate) fn other(&self) -> u64 {
        self.profile
            .map_or(0, |profile| profile.saturating_sub(self.named()))
    }

    pub(crate) fn total(&self) -> u64 {
        self.app
            .unwrap_or(0)
            .saturating_add(self.named())
            .saturating_add(self.other())
    }
}

pub(crate) fn headline(total: u64) -> String {
    text::settings::kchess_uses(format_bytes(total as f64))
}

pub(crate) fn largest_first<T>(mut rows: Vec<(u64, T)>) -> Vec<(u64, T)> {
    rows.sort_by_key(|row| std::cmp::Reverse(row.0));
    rows
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    App,
    Leftovers,
    Own,
    Engine,
    Puzzles,
    Databases,
    Tablebases,
    HumanModel,
    Speech,
    Other,
}

impl Kind {
    pub(crate) fn title(self) -> kchess_ui::text::Message {
        match self {
            Kind::App => text::settings::KCHESS_APP,
            Kind::Leftovers => text::settings::FILES_FROM_EARLIER_VERSIONS,
            Kind::Own => text::settings::YOUR_GAMES_AND_STUDIES,
            Kind::Engine => text::settings::STOCKFISH,
            Kind::Puzzles => text::PAGE_PUZZLES,
            Kind::Databases => text::settings::GAME_DATABASES,
            Kind::Tablebases => text::settings::ENDGAME_TABLEBASES,
            Kind::HumanModel => text::settings::HUMAN_PLAY,
            Kind::Speech => text::settings::VOICE_INPUT,
            Kind::Other => text::settings::LOGS_AND_OTHER_FILES,
        }
    }

    pub(crate) fn color(self, palette: &Palette) -> Hsla {
        let slot = match self {
            Kind::App => 1,
            Kind::Leftovers => 2,
            Kind::Own => 3,
            Kind::Engine => 4,
            Kind::Puzzles => 5,
            Kind::Databases => 6,
            Kind::Tablebases | Kind::HumanModel => 7,
            Kind::Speech => 8,
            Kind::Other => return palette.toned,
        };
        kchess_ui::theme::categorical(slot, palette.dark)
    }
}

fn kept_list(headline: String, kept: Vec<(u64, (Kind, DownloadRow))>, palette: &Palette) -> Div {
    let bar = usage_bar(&kept, palette);
    let rows = kept
        .into_iter()
        .map(|(_, (kind, row))| row.tint(kind.color(palette)))
        .collect();
    widgets::card(palette)
        .gap(space::XS)
        .child(
            div()
                .id("storage-total")
                .test_support()
                .aria_label(headline.clone())
                .pb(space::XS)
                .text_heading()
                .child(headline),
        )
        .child(div().pb(space::XS).child(bar))
        .children(separated(rows, palette))
}

fn usage_bar(kept: &[(u64, (Kind, DownloadRow))], palette: &Palette) -> Div {
    let filled = kept
        .iter()
        .fold(0u64, |total, (bytes, _)| total.saturating_add(*bytes))
        .max(1);
    h_flex()
        .h(px(10.))
        .w_full()
        .rounded_full()
        .overflow_hidden()
        .bg(palette.accented)
        .children(
            kept.iter()
                .enumerate()
                .filter(|(_, (bytes, _))| *bytes > 0)
                .map(|(index, (bytes, (kind, _)))| {
                    div()
                        .id(("storage-segment", index))
                        .test_support()
                        .aria_label(kind.title())
                        .h_full()
                        .w(relative(*bytes as f32 / filled as f32))
                        .bg(kind.color(palette))
                }),
        )
}

#[derive(Default)]
pub(super) struct AccountSizes {
    on_screen: bool,
    shown: Option<StorageShown>,
}

impl SettingsPage {
    pub(super) fn put_on_screen(&mut self, on_screen: bool, cx: &mut Context<Self>) {
        self.account_sizes.on_screen = on_screen;
        self.follow_account_sizes(cx);
    }

    pub(super) fn follow_account_sizes(&mut self, cx: &mut Context<Self>) {
        let section_shows_them = matches!(self.section, Section::Accounts | Section::Storage);
        if !self.account_sizes.on_screen || !section_shows_them {
            self.account_sizes.shown = None;
        } else if self.account_sizes.shown.is_none() {
            let accounts = kchess_ui_app::accounts::handle(cx);
            self.account_sizes.shown =
                Some(accounts.update(cx, |accounts, cx| accounts.show_storage(cx)));
        }
    }

    pub(super) fn refresh_free_space(&mut self, cx: &mut Context<Self>) {
        let read = self.size_reads.start();
        let free = cx.global::<AppCore>().lookup(calls::FreeSpace {});
        let profile = cx.global::<AppCore>().lookup(calls::ProfileSize {});
        let leftovers = cx.global::<AppCore>().lookup(calls::LeftoverSize {});
        let install_path = crate::host::install_path(cx);
        let app = cx.background_spawn(async move {
            let install = install_path()?;
            let service = crate::core::service_folder();
            Some(kchess_host::disk::folder_bytes(&install).saturating_add(
                service.map_or(0, |folder| kchess_host::disk::folder_bytes(&folder)),
            ))
        });
        let task = cx.spawn(async move |this, cx| {
            let free = free.await.warn_on_err().flatten();
            let profile = profile.await.warn_on_err();
            let leftovers = leftovers.await.warn_on_err();
            let app = app.await;
            this.update(cx, |this, cx| {
                if !this.size_reads.is_current(read) {
                    return;
                }
                this.free_space = free;
                this.profile_bytes = profile;
                this.leftover_bytes = leftovers;
                this.app_bytes = app;
                cx.notify();
            })
            .ok();
        });
        self.size_reads.hold(task);
    }

    fn measured(&self, cx: &App) -> Measured {
        let databases = {
            let db = cx.global::<crate::game_db::GameDbHandle>().0.read(cx);
            crate::game_db::total_bytes(db.databases(cx))
        };
        let puzzles = {
            let db = cx.global::<crate::puzzle_db::PuzzleDbHandle>().0.read(cx);
            if db.installed(cx) {
                db.status(cx).bytes.max(0) as u64
            } else {
                0
            }
        };
        let own = kchess_ui_app::accounts::handle(cx).read(cx).usage.db_bytes;
        let speech = self
            .voice_model
            .as_ref()
            .filter(|status| status.installed)
            .map_or(0, |status| status.bytes);
        let engine = self
            .engine
            .as_ref()
            .filter(|status| status.managed.installed)
            .map_or(0, |status| status.managed.bytes);
        Measured {
            app: self.app_bytes,
            profile: self.profile_bytes,
            databases,
            puzzles,
            own,
            speech,
            engine,
            tablebases: self.tablebase_bytes(cx),
            human_model: self.human_model_bytes(cx),
            leftovers: self.leftover_bytes.unwrap_or(0),
        }
    }

    fn leftovers_row(&self, bytes: u64, cx: &mut Context<Self>) -> DownloadRow {
        let busy = self.leftovers_busy;
        DownloadRow::new(
            "storage-leftovers",
            icon("history"),
            Kind::Leftovers.title(),
            format_bytes(bytes as f64),
        )
        .error(
            "storage-leftovers-error",
            self.leftovers_error
                .as_ref()
                .map(|error| text::said(error).into()),
        )
        .action(
            Button::new("storage-leftovers-remove")
                .outline()
                .small()
                .icon(icon("trash-2"))
                .label(text::settings::CLEAN_UP)
                .accessibility_label(text::settings::CLEAN_UP_FILES_FROM_EARLIER_VERSIONS)
                .loading(busy)
                .disabled(busy)
                .on_click(cx.listener(|this, _, window, cx| this.ask_remove_leftovers(window, cx))),
        )
    }

    fn ask_remove_leftovers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::settings::CLEAN_UP_FILES_FROM_EARLIER_VERSIONS_2,
            text::settings::KCHESS_NO_LONGER_USES_THEM,
            text::settings::CLEAN_UP,
            move |_, cx| {
                this.update(cx, |this, cx| this.remove_leftovers(cx)).ok();
            },
        );
    }

    fn remove_leftovers(&mut self, cx: &mut Context<Self>) {
        self.leftovers_busy = true;
        self.leftovers_error = None;
        cx.notify();
        let remove = cx.global::<AppCore>().request(calls::RemoveLeftovers {});
        cx.spawn(async move |this, cx| {
            let removed = remove.await;
            this.update(cx, |this, cx| {
                this.leftovers_busy = false;
                if let Err(cause) = removed {
                    this.leftovers_error =
                        Some(kchess_ui_app::loading::failed("leftovers", &cause));
                }
                this.refresh_free_space(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn size_row(id: &'static str, glyph: &'static str, kind: Kind, bytes: u64) -> DownloadRow {
        DownloadRow::new(id, icon(glyph), kind.title(), format_bytes(bytes as f64))
    }

    fn downloads_card(&self, offered: Vec<DownloadRow>, palette: &Palette) -> Option<Div> {
        let free = self
            .free_space
            .map(|free| text::settings::free_on_this_disk(format_bytes(free as f64)));
        (!offered.is_empty()).then(|| {
            widgets::card(palette)
                .gap(space::XS)
                .child(
                    v_flex()
                        .gap(space::XXS)
                        .child(widgets::heading(text::settings::DOWNLOADS, palette))
                        .children(free.map(|free| {
                            div()
                                .id("storage-free")
                                .test_support()
                                .aria_label(free.clone())
                                .text_size(font::SMALL)
                                .text_color(palette.text_muted)
                                .child(free)
                        })),
                )
                .children(separated(offered, palette))
        })
    }

    fn storage_lists(&self, cx: &mut Context<Self>, palette: &Palette) -> (Div, Option<Div>) {
        let measured = self.measured(cx);
        let mut kept: Vec<(u64, (Kind, DownloadRow))> = Vec::new();
        let mut offered: Vec<DownloadRow> = Vec::new();
        if let Some(app) = measured.app {
            kept.push((
                app,
                (
                    Kind::App,
                    Self::size_row("storage-app", "monitor", Kind::App, app),
                ),
            ));
        }
        let databases = cx
            .global::<crate::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .len();
        if databases > 0 {
            kept.push((
                measured.databases,
                (Kind::Databases, self.databases_row(cx)),
            ));
        } else {
            offered.push(self.databases_row(cx));
        }
        let puzzles = crate::puzzle_db::row(cx);
        if measured.puzzles > 0 {
            kept.push((measured.puzzles, (Kind::Puzzles, puzzles)));
        } else {
            offered.push(puzzles);
        }
        let voice = self.voice_model_row(cx);
        if measured.speech > 0 {
            kept.push((measured.speech, (Kind::Speech, voice)));
        } else {
            offered.push(voice);
        }
        if let Some(engine) = self.engine_row(cx) {
            if measured.engine > 0 {
                kept.push((measured.engine, (Kind::Engine, engine)));
            } else {
                offered.push(engine);
            }
        }
        let tablebases = self.tablebase_row(cx);
        let downloading = self.downloads.read(cx).tablebases().is_some()
            || self.tablebase_status(cx).is_some_and(|status| status.busy);
        if measured.tablebases > 0 && !downloading {
            kept.push((measured.tablebases, (Kind::Tablebases, tablebases)));
        } else {
            offered.push(tablebases);
        }
        let human_model = self.human_model_row(cx);
        if measured.human_model > 0 {
            kept.push((measured.human_model, (Kind::HumanModel, human_model)));
        } else {
            offered.push(human_model);
        }
        if measured.own > 0 {
            kept.push((
                measured.own,
                (
                    Kind::Own,
                    Self::size_row("storage-own", "library-big", Kind::Own, measured.own),
                ),
            ));
        }
        if measured.leftovers > 0 || self.leftovers_error.is_some() {
            kept.push((
                measured.leftovers,
                (Kind::Leftovers, self.leftovers_row(measured.leftovers, cx)),
            ));
        }
        let other = measured.other();
        if other > 0 {
            kept.push((
                other,
                (
                    Kind::Other,
                    Self::size_row("storage-other", "file-text", Kind::Other, other),
                ),
            ));
        }
        let headline = headline(measured.total());
        let kept = largest_first(kept);
        let list = kept_list(headline, kept, palette);
        let downloads = self.downloads_card(offered, palette);
        (list, downloads)
    }

    fn databases_row(&self, cx: &App) -> DownloadRow {
        let db = cx.global::<crate::game_db::GameDbHandle>().0.read(cx);
        let count = db.databases(cx).len();
        let row = |detail: String| {
            DownloadRow::new(
                "storage-databases",
                icon("database"),
                text::settings::GAME_DATABASES,
                detail,
            )
        };
        if count == 0 {
            return row(text::settings::BROADCAST_ENGINE_AND_PLAYERS_GAMES_TO.into()).action(
                Button::new("storage-databases-open")
                    .outline()
                    .small()
                    .icon(icon("download"))
                    .label(text::settings::GET_GAMES)
                    .on_click(|_, window, cx| {
                        kchess_ui_nav::shell::open(Page::Database, window, cx)
                    }),
            );
        }
        let bytes = crate::game_db::total_bytes(db.databases(cx));
        row(format!(
            "{} · {}",
            text::settings::databases_count(text::Count::of(count as f64)),
            format_bytes(bytes as f64)
        ))
        .action(
            Button::new("storage-databases-manage")
                .outline()
                .small()
                .icon(icon("hard-drive"))
                .label(text::settings::MANAGE)
                .on_click(|_, window, cx| {
                    kchess_ui_nav::link::follow(
                        kchess_ui_nav::link::Link::ManageDatabases,
                        window,
                        cx,
                    )
                }),
        )
    }

    fn engine_row(&self, cx: &mut Context<Self>) -> Option<DownloadRow> {
        let status = self.engine.as_ref()?;
        let managed = &status.managed;
        if !status.can_download && !managed.installed {
            return None;
        }
        let busy = self.engine_busy;
        let detail = if busy {
            text::settings::WORKING.to_string()
        } else if managed.installed {
            let version = managed
                .version
                .as_ref()
                .map(text::settings::version_2)
                .unwrap_or_default();
            format!("{version}{}", format_bytes(managed.bytes as f64))
        } else {
            text::settings::OFFICIAL_NATIVE_BUILD.to_string()
        };
        let mut row = DownloadRow::new(
            "storage-engine",
            icon("cpu"),
            text::settings::STOCKFISH,
            detail,
        );
        if busy {
            row = row.progress(None);
        }
        if status.can_download {
            row =
                row.action(
                    Button::new("storage-engine-download")
                        .outline()
                        .small()
                        .icon(icon("download"))
                        .label(if managed.installed {
                            text::settings::UPDATE
                        } else {
                            text::settings::DOWNLOAD
                        })
                        .loading(busy)
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.install_engine_with_room(window, cx)
                        })),
                );
        }
        if managed.installed {
            row = row.action(
                Button::new("storage-engine-delete")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("trash-2"))
                    .accessibility_label(text::settings::DELETE_STOCKFISH)
                    .tooltip(text::settings::DELETE_STOCKFISH)
                    .disabled(busy)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.ask_delete_engine(window, cx)),
                    ),
            );
        }
        Some(row)
    }

    pub(super) fn storage(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let (list, downloads) = self.storage_lists(cx, palette);
        v_flex()
            .gap(space::L)
            .child(list)
            .children(downloads)
            .child(self.accounts_card(cx, palette))
            .child(self.scores_card(cx, palette))
    }
}

fn separated(rows: Vec<DownloadRow>, palette: &Palette) -> impl Iterator<Item = Div> + use<> {
    let border = palette.border;
    rows.into_iter().enumerate().map(move |(index, row)| {
        div()
            .when(index > 0, |line| line.border_t_1().border_color(border))
            .child(row)
    })
}
