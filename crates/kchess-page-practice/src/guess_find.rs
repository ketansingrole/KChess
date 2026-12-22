use crate::loading::Epoch;
use gpui_kit::component::input::InputState;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{GameId, Username};
use kchess_contracts::types::{GameSite, LichessGame};
use kchess_ui::direction::h_flex;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use shakmaty::Color;

use super::classics::{CLASSICS, eras, winner};
use super::guess_db::DatabaseFinder;
use crate::core::AppCore;
use crate::player_search::{self, NameField, NameGroup, NameMatches};
use crate::theme::{Palette, radii};
use crate::widgets;
use crate::widgets::{KeyboardFocus as _, Pressable as _};
use kchess_ui_board::game_rows::{RowDetail, game_row};

pub(crate) enum Found {
    Game { pgn: String, side: Color },
}

pub(crate) struct GameFinder {
    input: Entity<InputState>,
    names: NameMatches,
    player: Option<String>,
    games: Option<Vec<LichessGame>>,
    epoch: Epoch,
    opening: Option<usize>,
    error: Option<kchess_contracts::said::Said>,
    databases: Entity<DatabaseFinder>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Found> for GameFinder {}

impl GameFinder {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> GameFinder {
        kchess_ui_app::prefs::observe(cx, |prefs| prefs.players_recent.clone());
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::practice::LICHESS_USERNAME,
                window,
                cx,
            )
        });
        let databases = cx.new(|cx| DatabaseFinder::new(window, cx));
        let mut subscriptions = vec![player_search::follow_name_field(
            &input,
            |finder: &mut Self| &mut finder.names,
            true,
            window,
            cx,
            |this, field, window, cx| match field {
                NameField::Changed => this.search_names(cx),
                NameField::Entered(Some(name)) => this.pick(name, window, cx),
                NameField::Entered(None) => this.show_games(None, cx),
            },
        )];
        subscriptions.push(cx.subscribe(&databases, |_, _, found: &Found, cx| {
            let Found::Game { pgn, side } = found;
            cx.emit(Found::Game {
                pgn: pgn.clone(),
                side: *side,
            });
        }));
        GameFinder {
            input,
            names: NameMatches::default(),
            player: None,
            games: None,
            epoch: Epoch::default(),
            opening: None,
            error: None,
            databases,
            _subscriptions: subscriptions,
        }
    }

    fn search_names(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        let shown = self.player.clone();
        self.names.search(
            &typed,
            shown.as_deref(),
            |finder: &mut Self| &mut finder.names,
            cx,
        );
    }

    fn show_games(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let name = name.unwrap_or_else(|| self.input.read(cx).value().trim().to_string());
        if !crate::game::is_username(&name) {
            self.error = Some(if name.is_empty() {
                text::practice::ENTER_A_LICHESS_USERNAME.into()
            } else {
                text::practice::LICHESS_USERNAMES_ARE_230_LETTERS_DIGITS.into()
            });
            cx.notify();
            return;
        }
        let epoch = self.epoch.start();
        self.names.clear();
        self.player = Some(name.clone());
        self.games = None;
        self.opening = None;
        self.error = None;
        cx.notify();
        let games = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::RecentGames {
                username: Username::new(name.clone())?,
                rated: None,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = games.await;
            this.update(cx, |this, cx| {
                if !this.epoch.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(games) => {
                        if let Some(game) = games.first() {
                            this.player = Some(game.account.clone());
                        }
                        if let Some(player) = this.player.clone() {
                            player_search::remember(GameSite::Lichess, &player, cx);
                        }
                        this.games = Some(games);
                    }
                    Err(cause) => {
                        this.player = None;
                        this.error = Some(kchess_ui_app::loading::failed("guess", &cause));
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.epoch.hold(task);
    }

    fn pick(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(name.clone(), window, cx));
        self.show_games(Some(name), cx);
    }

    fn open_game(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(game) = self.games.as_ref().and_then(|games| games.get(index)) else {
            return;
        };
        let side = game.color;
        let id = game.id.clone();
        let epoch = self.epoch.current();
        self.opening = Some(index);
        self.error = None;
        cx.notify();
        let export = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::ExportGame {
                id: GameId::new(id)?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = export.await;
            this.update(cx, |this, cx| {
                if !this.epoch.is_current(epoch) || this.opening != Some(index) {
                    return;
                }
                this.opening = None;
                match answer {
                    Ok(pgn) => cx.emit(Found::Game { pgn, side }),
                    Err(cause) => {
                        this.error = Some(kchess_ui_app::loading::failed("guess", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.epoch.hold(task);
    }

    fn player_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let typed = self.input.read(cx).value().to_string();
        let field =
            widgets::search_input(&self.input, text::practice::LICHESS_USERNAME).into_any_element();
        let search = player_search::name_search(
            player_search::NameSearch {
                id: "guess-player-match",
                field,
                typed: &typed,
                typed_hint: Some(text::practice::SHOW_GAMES.as_str()),
                known: vec![NameGroup::new(
                    text::practice::RECENT.as_str(),
                    "guess-recent-player",
                    player_search::recent(GameSite::Lichess, cx),
                )],
                shown: self.player.as_deref(),
            },
            &self.names,
            |finder: &mut Self| &mut finder.names,
            |finder, name, window, cx| finder.pick(name, window, cx),
            palette,
            cx,
        );
        let finder = cx.entity().downgrade();
        let games: Option<Div> = self.player.as_ref().map(|player| {
            let list = v_flex().gap(space::XXS);
            match &self.games {
                None => list.child(widgets::loading(text::practice::LOADING, palette)),
                Some(games) if games.is_empty() => list.child(widgets::hint(
                    text::practice::no_games_by_yet(player),
                    palette,
                )),
                Some(games) => list.children(games.iter().enumerate().map(|(index, game)| {
                    let finder = finder.clone();
                    let row = game_row(
                        ("guess-player-game", index),
                        game,
                        None,
                        RowDetail::Brief,
                        move |_, cx| {
                            finder.update(cx, |this, cx| this.open_game(index, cx)).ok();
                        },
                        palette,
                    );
                    if self.opening == Some(index) {
                        h_flex()
                            .child(div().flex_1().min_w_0().child(row))
                            .child(widgets::loading("", palette))
                            .into_any_element()
                    } else {
                        row
                    }
                })),
            }
        });
        widgets::card(palette)
            .gap(space::M)
            .child(widgets::heading(text::practice::A_PLAYERS_GAMES, palette))
            .child(player_search::centred_search(search))
            .children(self.error.as_ref().map(|error| {
                let error = SharedString::from(text::said(error));
                div()
                    .id("guess-find-error")
                    .w_full()
                    .text_center()
                    .test_support()
                    .aria_label(error.clone())
                    .relative()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(widgets::live_region(
                        "guess-find-error-spoken",
                        error.clone(),
                    ))
                    .child(error)
            }))
            .children(games)
    }
}

pub(crate) fn famous_games(
    pick: impl Fn(&str, Color, &mut Window, &mut App) + Clone + 'static,
    palette: &Palette,
) -> Div {
    let muted = palette.text_muted;
    let eras = eras().into_iter().map(|(era, games)| {
        let rows = games.into_iter().map(|index| {
            let classic = &CLASSICS[index];
            let title = classic.name.map_or(classic.players, |name| name.as_str());
            let label = match classic.name {
                Some(name) => format!("{name}, {}, {}", classic.players, classic.year),
                None => format!("{}, {}", classic.players, classic.year),
            };
            h_flex()
                .id(("guess-classic", index))
                .test_support()
                .role(Role::Button)
                .aria_label(label)
                .keyboard_focus(palette.primary)
                .h(px(28.))
                .px(space::S)
                .gap(space::S)
                .rounded(radii::BOX)
                .text_size(font::BODY)
                .cursor_pointer()
                .pressable(palette)
                .on_click({
                    let pick = pick.clone();
                    move |_, window, cx| {
                        let pgn = CLASSICS[index].pgn;
                        pick(pgn, winner(pgn), window, cx)
                    }
                })
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(space::S)
                        .child(div().flex_none().child(title))
                        .children(classic.name.map(|_| {
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(muted)
                                .child(classic.players)
                        })),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(muted)
                        .font_features(widgets::tabular())
                        .child(classic.year.to_string()),
                )
        });
        v_flex()
            .flex_1()
            .min_w(px(300.))
            .gap(space::XXS)
            .child(
                div()
                    .px(space::S)
                    .pb(space::XXS)
                    .text_size(font::SMALL)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(muted)
                    .child(era),
            )
            .children(rows)
    });
    widgets::card(palette)
        .gap(space::M)
        .child(widgets::heading(text::practice::FAMOUS_GAMES, palette))
        .child(
            h_flex()
                .flex_wrap()
                .items_start()
                .gap_x(space::XXL)
                .gap_y(space::L)
                .children(eras),
        )
}

impl Render for GameFinder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        v_flex()
            .gap(space::L)
            .child(self.player_card(cx, &palette))
            .child(self.databases.clone())
    }
}

#[cfg(test)]
mod tests {}
