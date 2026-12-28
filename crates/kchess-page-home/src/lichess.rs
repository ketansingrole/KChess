use crate::loading::{Epoch, Loading, Turn, failure};
use crate::widgets::KeyboardFocus as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::check::{GameAccount, Username};
use kchess_contracts::types::{
    GameLibraryOverview, GamePage, GamePageQuery, GamePageQueryFields, LichessGame, LichessUser,
    ProfileArea, RatingSeries, SpeedRecord, UserPerf,
};
use kchess_contracts::{CoreError, calls};
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text::{self, Message};
use kchess_ui::theme::font;

use crate::core::AppCore;
use crate::rating_history::RatingHistory;
use crate::theme::{Palette, radii};
use crate::widgets;
use crate::widgets::Pressable as _;
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_board::game_rows::{RowDetail, game_row};
use kchess_ui_nav::link::Link;

const RECENT_GAMES: u64 = 6;

const LICHESS_HINT: Message = text::LICHESS_GAMES_HINT;
const CHESSCOM_HINT: Message = text::CHESSCOM_GAMES_HINT;

#[derive(Clone, Debug, PartialEq)]
enum Source {
    Lichess,
    Chesscom(String),
}

impl Source {
    fn of(account: &str) -> Source {
        match kchess_domain::chesscom::username_of(account) {
            Some(name) => Source::Chesscom(name.to_string()),
            None => Source::Lichess,
        }
    }

    fn heading(&self) -> Message {
        match self {
            Source::Lichess => text::LICHESS,
            Source::Chesscom(_) => text::CHESSCOM,
        }
    }

    fn games_hint(&self) -> Message {
        match self {
            Source::Lichess => LICHESS_HINT,
            Source::Chesscom(_) => CHESSCOM_HINT,
        }
    }

    fn sync(&self, account: &str, window: &mut Window, cx: &mut App) {
        let (source, account) = (self.clone(), account.to_string());
        crate::accounts::handle(cx).update(cx, |accounts, cx| match source {
            Source::Lichess => accounts.sync(Some(account), window, cx),
            Source::Chesscom(name) => accounts.sync_chesscom(Some(name), window, cx),
        })
    }
}

pub(crate) struct LichessActivity {
    account: String,
    source: Source,
    pub(crate) profile: LichessUser,
    history: Entity<RatingHistory>,
    overview: Option<GameLibraryOverview>,
    recent: Vec<LichessGame>,
    games: Loading,
    stored_games: Epoch,
    syncing: bool,
    _subscriptions: [Subscription; 2],
}

impl LichessActivity {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> LichessActivity {
        let accounts = crate::accounts::handle(cx);
        let page = cx.weak_entity();
        let games_saved = crate::core::profile_changes(cx, &[ProfileArea::LichessGames], {
            move |cx| {
                page.update(cx, |this, cx| this.show_first_games(cx)).ok();
            }
        });
        let accounts_changed = cx.observe(&accounts, |this, accounts, cx| {
            let syncing = accounts.read(cx).working();
            if std::mem::replace(&mut this.syncing, syncing) && !syncing && !this.account.is_empty()
            {
                let account = this.account.clone();
                this.load(&account, cx);
            }
        });
        LichessActivity {
            account: String::new(),
            source: Source::Lichess,
            profile: LichessUser::default(),
            history: cx.new(|cx| RatingHistory::new(LICHESS_HINT, window, cx)),
            overview: None,
            recent: Vec::new(),
            games: Loading::default(),
            stored_games: Epoch::default(),
            syncing: accounts.read(cx).working(),
            _subscriptions: [accounts_changed, games_saved],
        }
    }

    pub(crate) fn shows_empty(&self) -> bool {
        !self.account.is_empty()
            && !self.games.busy()
            && self.games.error().is_none()
            && self.recent.is_empty()
    }

    fn switch_account(&mut self, account: &str, cx: &mut Context<Self>) {
        self.account = account.to_string();
        self.source = Source::of(account);
        self.profile = LichessUser::default();
        let hint = self.source.games_hint();
        self.history.update(cx, |history, cx| {
            history.set_games_hint(hint, cx);
            history.set(Vec::new(), Vec::new(), cx)
        });
        self.recent.clear();
    }

    pub(crate) fn load(&mut self, account: &str, cx: &mut Context<Self>) {
        if self.account != account {
            self.switch_account(account, cx);
        }
        let turn = self.games.start();
        let reading = self.stored_games.start();
        let core = cx.global::<AppCore>().clone();
        let stored = read_stored(&core, account);
        if let Source::Chesscom(_) = self.source {
            let speeds = core.lookup(calls::build(|| {
                Ok(calls::GamesBySpeed {
                    account: GameAccount::new(account.to_string())?,
                })
            }));
            let task = cx.spawn(async move |this, cx| {
                let (stored, speeds) = (stored.await, speeds.await);
                this.update(cx, |this, cx| {
                    if !this.games.is_current(turn) {
                        return;
                    }
                    let speeds = speeds
                        .map_err(|cause| failure("home-activity", &cause))
                        .unwrap_or_default();
                    if let Ok(fallback) = &stored.history {
                        this.profile = local_profile(fallback, &speeds);
                    }
                    this.show_stored(turn, reading, stored, cx);
                })
                .ok();
            });
            self.games.hold(task);
            return;
        }
        let name = Username::new(account.to_string());
        let saved = core.lookup(
            name.clone()
                .map(|username| calls::CachedProfile { username }),
        );
        let profile = core.lookup(name.clone().map(|username| calls::Profile { username }));
        let history = core.lookup(name.map(|username| calls::RatingHistory { username }));
        let task = cx.spawn(async move |this, cx| {
            let (saved, stored) = (saved.await, stored.await);
            let current = |this: &mut Self| this.games.is_current(turn);
            this.update(cx, |this, cx| {
                if !current(this) {
                    return;
                }
                match saved {
                    Ok(saved) => {
                        this.profile = saved.profile.unwrap_or_default();
                        this.history.update(cx, |history, cx| {
                            history.set_official(saved.rating_history.unwrap_or_default(), cx)
                        });
                    }
                    Err(cause) => {
                        failure("home-activity", &cause);
                    }
                }
                this.show_stored(turn, reading, stored, cx);
            })
            .ok();
            let (profile, history) = (profile.await, history.await);
            this.update(cx, |this, cx| {
                if !current(this) {
                    return;
                }
                this.show_lichess(profile, history, cx);
            })
            .ok();
        });
        self.games.hold(task);
    }

    fn show_lichess(
        &mut self,
        profile: Result<LichessUser, CoreError>,
        history: Result<Vec<RatingSeries>, CoreError>,
        cx: &mut Context<Self>,
    ) {
        let failed = |what: &str, cause: CoreError| {
            crate::log::write(
                kchess_contracts::Level::Warn,
                "account-profile",
                &format!("loading {what} failed: {}", cause.message),
            )
        };
        match profile {
            Ok(profile) => self.profile = profile,
            Err(cause) => failed("profile", cause),
        }
        match history {
            Ok(history) => self
                .history
                .update(cx, |chart, cx| chart.set_official(history, cx)),
            // gpui-lints: allow(literal_text) the log's words, which only developers read
            Err(cause) => failed("rating history", cause),
        }
        cx.notify();
    }

    fn show_first_games(&mut self, cx: &mut Context<Self>) {
        if self.account.is_empty() || !self.recent.is_empty() {
            return;
        }
        let reading = self.stored_games.start();
        let stored = read_stored(cx.global::<AppCore>(), &self.account);
        let task = cx.spawn(async move |this, cx| {
            let stored = stored.await;
            this.update(cx, |this, cx| {
                let turn = this.games.current();
                this.show_stored(turn, reading, stored, cx);
            })
            .ok();
        });
        self.stored_games.hold(task);
    }

    fn show_stored(
        &mut self,
        turn: Turn,
        reading: Turn,
        stored: StoredGames,
        cx: &mut Context<Self>,
    ) {
        if !self.stored_games.is_current(reading) {
            return;
        }
        self.games.clear_error();
        match stored.overview {
            Ok(overview) => self.overview = Some(overview),
            Err(cause) => {
                failure("home-activity", &cause);
            }
        }
        if self.games.settle(turn, "home-activity", &stored.recent)
            && let Ok(recent) = stored.recent
        {
            self.recent = recent.games;
        }
        match stored.history {
            Ok(fallback) => self
                .history
                .update(cx, |history, cx| history.set_fallback(fallback, cx)),
            Err(cause) => {
                failure("home-activity", &cause);
            }
        }
        cx.notify();
    }
}

struct StoredGames {
    overview: Result<GameLibraryOverview, CoreError>,
    recent: Result<GamePage, CoreError>,
    history: Result<Vec<RatingSeries>, CoreError>,
}

fn read_stored(
    core: &AppCore,
    account: &str,
) -> impl std::future::Future<Output = StoredGames> + use<> {
    let overview = core.lookup(calls::GameLibraryOverview {});
    let recent = core.lookup(calls::build(|| {
        Ok(calls::GamePage {
            query: GamePageQuery::new(GamePageQueryFields {
                account: Some(account.to_string()),
                offset: 0,
                limit: RECENT_GAMES,
                ..GamePageQueryFields::default()
            })?,
        })
    }));
    let history = core.lookup(calls::build(|| {
        Ok(calls::GameRatingHistory {
            account: GameAccount::new(account.to_string())?,
        })
    }));
    async move {
        StoredGames {
            overview: overview.await,
            recent: recent.await,
            history: history.await,
        }
    }
}

fn local_profile(history: &[RatingSeries], speeds: &[SpeedRecord]) -> LichessUser {
    let mut perfs = std::collections::BTreeMap::new();
    for (key, _) in PERFS {
        let rating = history
            .iter()
            .find(|series| series.name == key)
            .and_then(|series| series.points.last())
            .map(|point| point[3]);
        let games = speeds
            .iter()
            .find(|speed| speed.speed.as_str() == key)
            .map(|speed| speed.record.total);
        if rating.is_some() || games.is_some() {
            perfs.insert(
                key.to_string(),
                UserPerf {
                    rating,
                    games: Some(games.unwrap_or_default()),
                    ..UserPerf::default()
                },
            );
        }
    }
    LichessUser {
        perfs,
        ..LichessUser::default()
    }
}

const PERFS: [(&str, Message); 6] = [
    ("bullet", text::SPEED_BULLET),
    ("blitz", text::SPEED_BLITZ),
    ("rapid", text::SPEED_RAPID),
    ("classical", text::SPEED_CLASSICAL),
    ("correspondence", text::SPEED_CORRESPONDENCE),
    ("puzzle", text::SPEED_PUZZLES),
];
const MOST_RATING_CARDS: usize = 4;

fn shown_perfs(profile: &LichessUser) -> Vec<(&'static str, Message)> {
    let mut played = profile.played(PERFS);
    if played.is_empty() {
        return vec![PERFS[1], PERFS[2]];
    }
    played.truncate(MOST_RATING_CARDS);
    played
}

impl LichessActivity {
    fn counts(&self) -> [f64; 4] {
        if let Some(count) = &self.profile.count
            && let Some(all) = count.all
        {
            let of = |count: Option<i64>| count.unwrap_or_default() as f64;
            return [all as f64, of(count.win), of(count.loss), of(count.draw)];
        }
        self.overview
            .as_ref()
            .and_then(|overview| overview.by_account.get(&self.account.to_lowercase()))
            .map_or([0.; 4], |record| {
                [record.total, record.win, record.loss, record.draw].map(|count| count as f64)
            })
    }

    fn handle(&self) -> &str {
        match &self.source {
            Source::Lichess => &self.account,
            Source::Chesscom(name) => name,
        }
    }
}

impl LichessActivity {
    fn render_header(&self, busy: bool, online: bool, palette: &Palette) -> Div {
        let tally = |value: f64, letter: Message, color: Hsla| {
            h_flex()
                .items_baseline()
                .gap(space::XXS)
                .child(div().text_color(color).child(widgets::format_count(value)))
                .child(div().text_color(palette.text_muted).child(letter))
        };
        let [games, wins, losses, draws] = self.counts();
        let account_line = h_flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(space::M_NUDGE)
            .gap_y(space::XXS)
            .text_size(font::BODY)
            .text_color(palette.text_muted)
            .child(format!("@{}", self.handle()))
            .when(games > 0., |line| {
                line.child(text::games_count(text::Count::of(games))).child(
                    h_flex()
                        .id("home-record")
                        .test_support()
                        .gap(space::S)
                        .child(tally(wins, text::RECORD_WON, palette.win))
                        .child(tally(losses, text::RECORD_LOST, palette.loss))
                        .child(tally(draws, text::RECORD_DRAWN, palette.text)),
                )
            });
        h_flex()
            .items_start()
            .justify_between()
            .gap(space::M)
            .child(
                v_flex()
                    .min_w_0()
                    .gap(space::XXS)
                    .child(widgets::heading(self.source.heading(), palette).text_size(font::TITLE))
                    .child(account_line),
            )
            .child(self.sync_button("home-sync", busy, online).flex_none())
    }

    fn sync_button(&self, id: &'static str, busy: bool, online: bool) -> Button {
        let (source, account) = (self.source.clone(), self.account.clone());
        Button::new(id)
            .outline()
            .small()
            .icon(icon("refresh-cw"))
            .label(text::SYNC_GAMES)
            .loading(busy)
            .disabled(!online || busy)
            .when(!online, |button| {
                button.tooltip(text::NEEDS_LICHESS_CONNECTION)
            })
            .on_click(move |_, window, cx| source.sync(&account, window, cx))
    }

    fn perf_card(
        &self,
        key: &'static str,
        label: Message,
        chosen: bool,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let perf = self.profile.perfs.get(key).cloned().unwrap_or_default();
        let rating = perf.rating;
        let progress = perf.prog.filter(|prog| *prog != 0);
        let played = perf.games.unwrap_or_default();
        let history = self.history.clone();
        v_flex()
            .id(SharedString::from(format!("home-perf-{key}")))
            .test_support()
            .role(Role::Tab)
            .aria_selected(chosen)
            .aria_label(match rating {
                Some(rating) => text::speed_rating(label, rating.to_string()),
                None => text::speed_unrated(label),
            })
            .keyboard_focus(palette.primary)
            .flex_1()
            .flex_basis(px(150.))
            .min_w(px(140.))
            .gap(space::XXS)
            .px(space::L)
            .py(space::M)
            .rounded(radii::BOX)
            .border_1()
            .bg(palette.elevated)
            .border_color(if chosen {
                palette.primary
            } else {
                palette.border
            })
            .cursor_pointer()
            .pressable_card(palette)
            .on_click(move |_, _, cx| history.update(cx, |history, cx| history.show_mode(key, cx)))
            .child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(label),
            )
            .child(
                h_flex()
                    .items_baseline()
                    .gap(space::S)
                    .child(
                        div()
                            .text_display()
                            .line_height(px(36.))
                            .text_color(palette.highlighted)
                            .child(rating.map_or_else(|| "—".into(), |rating| format!("{rating}"))),
                    )
                    .children(progress.map(|prog| {
                        div()
                            .text_size(font::BODY)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if prog > 0 { palette.win } else { palette.loss })
                            .child(format!(
                                "{}{}",
                                if prog > 0 { "+" } else { "−" },
                                prog.abs()
                            ))
                    })),
            )
            .child(widgets::caption(
                if played > 0 {
                    if key == "puzzle" {
                        text::puzzles_count(text::Count(played.max(0) as u64))
                    } else {
                        text::games_count(text::Count(played.max(0) as u64))
                    }
                } else {
                    "\u{a0}".into()
                },
                palette,
            ))
    }

    fn render_recent(&self, busy: bool, online: bool, palette: &Palette) -> Div {
        let (all_source, all_account) = (self.source.clone(), self.account.clone());
        widgets::card(palette)
            .flex_1()
            .min_w(px(300.))
            .gap(space::XS)
            .child(
                h_flex()
                    .justify_between()
                    .mb(space::XS)
                    .child(widgets::heading(text::GAMES, palette))
                    .when(!self.recent.is_empty(), |header| {
                        header.child(crate::view_all("home-lichess-all").on_click(
                            move |_, window, cx| match &all_source {
                                Source::Lichess => {
                                    kchess_ui_nav::link::follow(Link::LichessGames, window, cx)
                                }
                                Source::Chesscom(_) => kchess_ui_nav::link::follow(
                                    Link::LichessAccount(all_account.clone()),
                                    window,
                                    cx,
                                ),
                            },
                        ))
                    }),
            )
            .children(self.games.error().map(|error| {
                div()
                    .id("home-lichess-error")
                    .test_support()
                    .py(space::XXL)
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(self.shows_empty(), |card| {
                card.child(
                    widgets::empty_state(
                        icon("history"),
                        text::NO_SYNCED_GAMES,
                        text::NO_SYNCED_GAMES_DETAIL,
                        palette,
                    )
                    .py(space::XXL)
                    .child(h_flex().mt(space::S).child(self.sync_button(
                        "home-lichess-sync",
                        busy,
                        online,
                    ))),
                )
            })
            .child(
                v_flex()
                    .mx(-space::M)
                    .children(self.recent.iter().enumerate().map(|(index, game)| {
                        let chosen = game.clone();
                        game_row(
                            ("home-lichess-game", index),
                            game,
                            None,
                            RowDetail::Brief,
                            move |window, cx| {
                                kchess_ui_nav::link::follow(
                                    Link::LichessGame(Box::new(chosen.clone())),
                                    window,
                                    cx,
                                )
                            },
                            palette,
                        )
                    })),
            )
    }
}

impl Render for LichessActivity {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let chart_mode = self.history.read(cx).mode().to_string();
        let busy = crate::accounts::handle(cx).read(cx).working();
        let online = crate::network::online(cx);
        let header = self.render_header(busy, online, &palette);
        let cards = h_flex()
            .id("home-perfs")
            .role(Role::TabList)
            .aria_label(text::RATINGS)
            .flex_wrap()
            .items_stretch()
            .gap(space::M)
            .children(
                shown_perfs(&self.profile)
                    .into_iter()
                    .map(|(key, label)| self.perf_card(key, label, chart_mode == key, &palette)),
            );
        let chart_card = widgets::card(&palette)
            .flex_1()
            .min_w(px(300.))
            .child(self.history.clone());
        let recent_card = self.render_recent(busy, online, &palette);
        let stacked = kchess_ui_nav::size_class::SizeClass::of_page(window).is_compact();
        v_flex().gap(space::L).child(header).child(cards).child(
            if stacked {
                v_flex()
            } else {
                h_flex().items_stretch()
            }
            .gap(space::L)
            .child(chart_card)
            .child(recent_card),
        )
    }
}
