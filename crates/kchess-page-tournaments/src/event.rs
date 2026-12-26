use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{
    TournamentDetail, TournamentFeatured, TournamentPlayer, TournamentStatus, TournamentSystem,
};
use kchess_domain::training::clock::format_clock;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui_nav::link::{Link, follow};
use serde_json::Number;
use shakmaty::Color;

use super::{RESULTS_PAGE, TournamentsPage, control};
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::{Palette, radii};
use kchess_ui_board::board::{BoardState, ChessBoard};
use kchess_ui_board::widgets::Pressable as _;
use kchess_ui_board::widgets::{self, KeyboardFocus as _, Look};
use kchess_ui_data::player_search::player_link;

fn number(value: Option<&Number>) -> Option<f64> {
    value.and_then(Number::as_f64)
}

pub(crate) fn status_line(detail: &TournamentDetail) -> String {
    let minutes = |seconds: &Option<Number>| {
        number(seconds.as_ref())
            .filter(|seconds| *seconds > 0.)
            .map(|seconds| (seconds / 60.).ceil())
    };
    if detail.summary.status == TournamentStatus::Finished {
        text::tournaments::FINISHED.into()
    } else if let Some(m) = minutes(&detail.seconds_to_start) {
        text::tournaments::starts_in_min(&m)
    } else if let Some(m) = minutes(&detail.seconds_to_finish) {
        text::tournaments::min_left(&m)
    } else if let Some(m) = minutes(&detail.next_round_in) {
        text::tournaments::next_round_in_min(&m)
    } else {
        text::tournaments::UNDER_WAY.into()
    }
}

pub(crate) fn facts(detail: &TournamentDetail) -> Vec<String> {
    let summary = &detail.summary;
    let mut facts = vec![control(&summary.clock)];
    if summary.variant != kchess_domain::variant::Variant::Standard {
        facts.push(summary.variant_name.clone());
    }
    facts.push(
        if summary.rated {
            text::tournaments::RATED
        } else {
            text::tournaments::CASUAL
        }
        .into(),
    );
    if let Some(minutes) = number(summary.minutes.as_ref()) {
        facts.push(text::tournaments::min(&minutes));
    } else if let Some(rounds) = number(summary.nb_rounds.as_ref()) {
        facts.push(text::tournaments::rounds(&rounds));
    }
    if detail.berserkable == Some(true) {
        facts.push(text::tournaments::BERSERK_ALLOWED.into());
    }
    facts
}

fn player_count(players: f64) -> String {
    format!(
        " · {} · ",
        text::services::players_count(text::Count::of(players))
    )
}

impl TournamentsPage {
    pub(super) fn joined_now(&self, detail: &TournamentDetail, cx: &App) -> bool {
        if let Some(me) = &detail.me {
            return !me.withdraw;
        }
        self.is_joined(
            detail.summary.system,
            &detail.summary.id,
            kchess_ui_app::accounts::active(cx).as_deref(),
            cx,
        )
    }

    pub(super) fn event_view(&mut self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let open = self.open.as_ref();
        let detail = open.and_then(|open| open.detail.clone());
        let Some(detail) = detail else {
            let body = match open.and_then(|open| open.error.as_ref().map(text::said)) {
                Some(error) => div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
                    .into_any_element(),
                None => widgets::card(palette)
                    .child(widgets::loading_rows(
                        "tournament-event-loading",
                        text::tournaments::LOADING,
                        4,
                        palette,
                    ))
                    .into_any_element(),
            };
            return body;
        };
        let page = open.map_or(1, |open| open.page);
        v_flex()
            .gap(space::L)
            .child(self.event_head(&detail, cx, palette))
            .child(
                h_flex()
                    .items_start()
                    .flex_wrap()
                    .gap(space::XL)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(320.))
                            .child(self.standings(&detail, page, cx, palette)),
                    )
                    .child(
                        v_flex()
                            .w(px(340.))
                            .gap(space::XL)
                            .children(self.teams(&detail, palette))
                            .children(self.featured(&detail, palette))
                            .children(duels(&detail, palette))
                            .children(totals(&detail, palette)),
                    ),
            )
            .into_any_element()
    }

    fn head_actions(
        &self,
        detail: &TournamentDetail,
        joined: bool,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let account = kchess_ui_app::accounts::active(cx);
        let arena = detail.summary.system == TournamentSystem::Arena;
        if !joined {
            h_flex()
                .gap(space::S)
                .children(self.battle_teams(detail, cx, palette))
                .when(account.is_some(), |row| {
                    row.child(
                        div().w(px(180.)).child(
                            widgets::secret_input(
                                &self.password,
                                text::tournaments::TOURNAMENT_ENTRY_CODE,
                                cx,
                            )
                            .small(),
                        ),
                    )
                })
                .child(
                    Button::new("tournament-join")
                        .primary()
                        .icon(icon("log-in"))
                        .label(text::tournaments::JOIN)
                        .loading(self.acting.busy())
                        .disabled(!self.may_join(cx))
                        .on_click(cx.listener(|this, _, window, cx| this.join(window, cx))),
                )
        } else {
            let me = detail.me.as_ref();
            let game = me.and_then(|me| me.game_id.clone());
            h_flex()
                .gap(space::S)
                .child(widgets::badge(
                    text::tournaments::YOU_ARE_IN,
                    Look::Success,
                    palette,
                ))
                .children(number(me.and_then(|me| me.rank.as_ref())).map(|rank| {
                    div()
                        .text_size(font::BODY)
                        .child(text::tournaments::rank(&rank))
                }))
                .children(game.map(|id| {
                    Button::new("tournament-game")
                        .primary()
                        .icon(icon("swords"))
                        .label(text::tournaments::GO_TO_YOUR_GAME)
                        .on_click(move |_, window, cx| {
                            follow(Link::OnlineGame(id.clone()), window, cx)
                        })
                }))
                .child(
                    Button::new("tournament-leave")
                        .outline()
                        .label(if arena {
                            text::tournaments::PAUSE
                        } else {
                            text::tournaments::WITHDRAW
                        })
                        .disabled(self.acting.busy())
                        .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx))),
                )
        }
    }

    fn event_head(
        &self,
        detail: &TournamentDetail,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let joined = self.joined_now(detail, cx);
        let summary = &detail.summary;
        let finished = summary.status == TournamentStatus::Finished;
        let started = summary.status == TournamentStatus::Started;
        let actions = (!finished).then(|| self.head_actions(detail, joined, palette, cx));
        let mut line = facts(detail).join(" · ");
        line.push_str(&player_count(
            summary.nb_players.as_f64().unwrap_or_default(),
        ));
        let tools = self.tools(detail, cx);
        widgets::card(palette)
            .gap(space::M)
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .flex_wrap()
                    .gap(space::M)
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap(space::XXS)
                            .child(
                                h_flex()
                                    .gap(space::S_NUDGE)
                                    .child(div().text_heading().child(summary.name.clone()))
                                    .child(widgets::info_tip(
                                        "tournament-system-about",
                                        crate::system_about(summary.system),
                                        palette,
                                    )),
                            )
                            .child(
                                h_flex()
                                    .text_size(font::BODY)
                                    .text_color(palette.text_muted)
                                    .child(line)
                                    .child(
                                        div()
                                            .font_weight(FontWeight::MEDIUM)
                                            .when(started, |text| text.text_color(palette.primary))
                                            .child(status_line(detail)),
                                    ),
                            ),
                    )
                    .children(actions),
            )
            .children(tools)
            .children(summary.problem.clone().map(|problem| {
                h_flex()
                    .gap(space::S)
                    .p(space::M)
                    .rounded(radii::BOX)
                    .bg(palette.accented)
                    .text_size(font::BODY)
                    .child(icon("eye").size(icon_size::MEDIUM))
                    .child(text::said(&problem))
            }))
            .children(
                detail
                    .description
                    .clone()
                    .map(|text| div().text_size(font::BODY).child(text)),
            )
            .children(verdicts(detail, palette))
    }

    fn standings(
        &self,
        detail: &TournamentDetail,
        page: usize,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let open = self.open.as_ref();
        let results = open.is_some_and(|open| open.shows_results());
        let per_page = if results { RESULTS_PAGE } else { 10 };
        let players = detail.summary.nb_players.as_f64().unwrap_or_default();
        let mut pages = ((players / per_page as f64).ceil() as usize).max(1);
        if results {
            pages = pages.min(super::MAX_RESULTS / RESULTS_PAGE);
        }
        let me = kchess_ui_app::accounts::active(cx)
            .unwrap_or_default()
            .to_lowercase();
        let shown: &[kchess_contracts::types::TournamentStanding] = if results {
            open.and_then(|open| open.results.as_deref())
                .map_or(&[], |rows| one_page(rows, page, per_page))
        } else {
            &detail.standing
        };
        let waiting = results && open.is_some_and(|open| open.results.is_none());
        let failed = open
            .filter(|_| results)
            .and_then(|open| open.results_error.as_ref().map(text::said));
        let rows = standing_rows(shown, &me);
        widgets::card(palette)
            .gap(space::S)
            .child(
                h_flex()
                    .justify_between()
                    .child(widgets::heading(
                        if results {
                            text::tournaments::RESULTS
                        } else {
                            text::tournaments::STANDINGS
                        },
                        palette,
                    ))
                    .when(pages > 1, |header| {
                        let this = cx.entity().downgrade();
                        header.child(widgets::pager(
                            "standings",
                            page - 1,
                            pages,
                            move |chosen, _, cx| {
                                this.update(cx, |this, cx| this.go_to_page(chosen + 1, cx))
                                    .ok();
                            },
                        ))
                    }),
            )
            .children(
                detail
                    .extras
                    .podium
                    .as_ref()
                    .filter(|podium| !podium.is_empty())
                    .map(|podium| {
                        h_flex().gap(space::S).children(
                            podium
                                .iter()
                                .enumerate()
                                .map(|(index, entry)| podium_place(index, entry, palette)),
                        )
                    }),
            )
            .when(waiting && failed.is_none(), |card| {
                card.child(widgets::loading_rows(
                    "tournament-results-loading",
                    text::tournaments::LOADING,
                    4,
                    palette,
                ))
            })
            .children(failed.map(|error| {
                widgets::retry_line(
                    "tournament-results-retry",
                    error,
                    palette.text_muted,
                    cx.listener(|this, _, _, cx| this.load_results(cx)),
                )
            }))
            .when(rows.is_empty() && !waiting, |card| {
                card.child(widgets::hint(text::tournaments::NO_PLAYERS_YET, palette))
            })
            .children(widgets::standings_rows("standing", &rows, palette))
    }

    fn battle_teams(
        &self,
        detail: &TournamentDetail,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let battle = detail.team_battle.as_ref()?;
        if super::needs_battle_team(detail) {
            return Some(
                widgets::hint(text::tournaments::ONLY_THE_BATTLES_TEAMS_CAN_PLAY, palette)
                    .into_any_element(),
            );
        }
        if battle.join_with.len() < 2 || detail.me.is_some() {
            return None;
        }
        let pills = battle
            .join_with
            .iter()
            .map(|id| widgets::Pill {
                icon: None,
                label: battle
                    .teams
                    .iter()
                    .find(|team| &team.id == id)
                    .map_or_else(|| id.clone(), |team| team.name.clone())
                    .into(),
                badge: None,
                disabled: false,
            })
            .collect();
        let chosen = self.open.as_ref().map_or(0, |open| open.battle_team);
        let page = cx.entity().downgrade();
        Some(
            widgets::pills(
                "tournament-battle-team",
                pills,
                chosen,
                move |index, _, cx| {
                    page.update(cx, |this, cx| {
                        if let Some(open) = this.open.as_mut() {
                            open.battle_team = index;
                        }
                        cx.notify();
                    })
                    .ok();
                },
                true,
                palette,
            )
            .into_any_element(),
        )
    }

    fn teams(&self, detail: &TournamentDetail, palette: &Palette) -> Option<Div> {
        let battle = detail.team_battle.as_ref()?;
        let teams = self.open.as_ref()?.teams.as_ref()?;
        let rows: Vec<widgets::Standing> = teams
            .iter()
            .map(|team| widgets::Standing {
                rank: team.rank.as_f64().unwrap_or_default() as u32,
                name: battle
                    .teams
                    .iter()
                    .find(|entry| entry.id == team.id)
                    .map_or_else(|| team.id.clone(), |entry| entry.name.clone()),
                detail: Some(
                    team.players
                        .iter()
                        .take(3)
                        .map(|player| player.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                        .into(),
                )
                .filter(|players: &SharedString| !players.is_empty()),
                score: number(Some(&team.score))
                    .unwrap_or_default()
                    .to_string()
                    .into(),
                team: true,
                ..Default::default()
            })
            .collect();
        Some(
            widgets::card(palette)
                .gap(space::XS)
                .child(widgets::heading(text::PAGE_TEAMS, palette))
                .when(rows.is_empty(), |card| {
                    card.child(widgets::hint(text::tournaments::NO_TEAMS_YET, palette))
                })
                .children(widgets::standings_rows("team", &rows, palette)),
        )
    }

    pub(super) fn show_featured(&mut self, cx: &mut Context<Self>) {
        let Some(featured) = self
            .open
            .as_ref()
            .and_then(|open| open.detail.as_ref())
            .and_then(|detail| detail.extras.featured.as_ref())
        else {
            return;
        };
        let state = BoardState::preview(
            &featured.fen,
            kchess_domain::variant::Variant::Standard,
            featured.orientation,
            featured
                .last_move
                .as_deref()
                .filter(|uci| !uci.contains('@')),
        );
        match &self.featured_board {
            Some(board) => board.update(cx, |board, cx| board.set_state(state, cx)),
            None => self.featured_board = Some(cx.new(|_| ChessBoard::new(state))),
        }
    }

    fn featured(&self, detail: &TournamentDetail, palette: &Palette) -> Option<Div> {
        let featured = detail.extras.featured.clone()?;
        let orientation = featured.orientation;
        let board = self.featured_board.clone()?;
        let elapsed = if detail.summary.status == TournamentStatus::Finished {
            0.
        } else {
            self.open
                .as_ref()
                .map_or(0., |open| open.received.elapsed().as_secs_f64())
        };
        let side = |color: Color, index: usize| {
            let entry = player(&featured, color);
            let clock = featured_clock(&featured, color, elapsed).map(|(text, running)| {
                div()
                    .font_features(widgets::tabular())
                    .when(running, |clock| clock.font_weight(FontWeight::MEDIUM))
                    .when(!running, |clock| clock.text_color(palette.text_muted))
                    .child(text)
            });
            h_flex()
                .justify_between()
                .text_size(font::BODY)
                .child(
                    h_flex()
                        .gap(space::S)
                        .children(number(entry.rank.as_ref()).map(|rank| {
                            div()
                                .text_color(palette.text_muted)
                                .child(format!("#{rank}"))
                        }))
                        .child(player_link(
                            ("featured-player", index),
                            entry.name.clone(),
                            palette.primary,
                        ))
                        .children(number(entry.rating.as_ref()).map(|rating| {
                            div()
                                .text_color(palette.text_muted)
                                .child(rating.to_string())
                        })),
                )
                .children(clock)
        };
        let id = featured.id.clone();
        Some(
            widgets::card(palette)
                .gap(space::S)
                .child(widgets::heading(text::tournaments::TOP_GAME, palette))
                .child(side(!orientation, 0))
                .child(
                    div()
                        .id("featured-board")
                        .test_support()
                        .role(Role::Button)
                        .keyboard_focus(palette.primary)
                        .aria_label(text::tournaments::WATCH_THE_TOP_GAME)
                        .w_full()
                        .h(px(298.))
                        .cursor_pointer()
                        .on_click(move |_, window, cx| {
                            follow(Link::WatchGame(id.clone()), window, cx)
                        })
                        .child(board),
                )
                .child(side(orientation, 1)),
        )
    }
}

fn player(featured: &TournamentFeatured, color: Color) -> &TournamentPlayer {
    match color {
        Color::White => &featured.white,
        Color::Black => &featured.black,
    }
}

pub(super) fn featured_running(featured: &TournamentFeatured) -> Option<Color> {
    featured.last_move.as_ref()?;
    featured.clocks.as_ref()?;
    Some(kchess_domain::rules::fen_turn(&featured.fen))
}

fn featured_clock(
    featured: &TournamentFeatured,
    color: Color,
    elapsed: f64,
) -> Option<(String, bool)> {
    let clocks = featured.clocks.as_ref()?;
    let reported = match color {
        Color::White => &clocks.white,
        Color::Black => &clocks.black,
    }
    .as_f64()?;
    let running = featured_running(featured) == Some(color);
    let left = if running {
        reported - elapsed
    } else {
        reported
    };
    Some((format_clock(left.max(0.) * 1000.), running))
}

fn duels(detail: &TournamentDetail, palette: &Palette) -> Option<Div> {
    let duels = detail
        .extras
        .duels
        .clone()
        .filter(|duels| !duels.is_empty())?;
    Some(
        widgets::card(palette)
            .gap(space::XS)
            .child(widgets::heading(text::tournaments::PLAYING_NOW, palette))
            .children(duels.into_iter().enumerate().map(|(index, duel)| {
                let id = duel.id.clone();
                let label = text::tournaments::watch_against(&duel.white.name, &duel.black.name);
                let side = |player: &TournamentPlayer, slot: usize| {
                    h_flex()
                        .gap(space::S)
                        .min_w_0()
                        .child(
                            div()
                                .w(px(40.))
                                .flex_none()
                                .font_features(widgets::tabular())
                                .text_color(palette.text_muted)
                                .children(
                                    number(player.rank.as_ref()).map(|rank| format!("#{rank}")),
                                ),
                        )
                        .child(player_link(
                            ("duel-player", index * 2 + slot),
                            player.name.clone(),
                            palette.primary,
                        ))
                };
                h_flex()
                    .id(("duel-watch", index))
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(label)
                    .gap(space::S)
                    .mx(-space::S)
                    .px(space::S)
                    .py(space::S_NUDGE)
                    .rounded(radii::BOX)
                    .text_size(font::BODY)
                    .cursor_pointer()
                    .pressable(palette)
                    .on_click(move |_, window, cx| follow(Link::WatchGame(id.clone()), window, cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(space::XXS)
                            .child(side(&duel.white, 0))
                            .child(side(&duel.black, 1)),
                    )
                    .child(
                        icon("tv")
                            .size(icon_size::MEDIUM)
                            .flex_none()
                            .text_color(palette.text_muted),
                    )
            })),
    )
}

fn totals(detail: &TournamentDetail, palette: &Palette) -> Option<Div> {
    let stats = detail.extras.stats.as_ref()?;
    let number = |value: &Number| value.as_f64().unwrap_or_default();
    let rows = [
        (text::GAMES, number(&stats.games).to_string()),
        (
            text::tournaments::WHITE_DRAWS_BLACK,
            format!(
                "{} · {} · {}",
                number(&stats.white_wins),
                number(&stats.draws),
                number(&stats.black_wins)
            ),
        ),
        (
            text::tournaments::BERSERKS,
            number(&stats.berserks).to_string(),
        ),
        (
            text::tournaments::AVERAGE_RATING,
            number(&stats.average_rating).to_string(),
        ),
    ];
    Some(
        widgets::card(palette)
            .gap(space::XS)
            .child(widgets::heading(text::tournaments::TOTALS, palette))
            .children(rows.into_iter().map(|(label, value)| {
                h_flex()
                    .justify_between()
                    .py(space::XS)
                    .text_size(font::BODY)
                    .child(div().text_color(palette.text_muted).child(label))
                    .child(value)
            })),
    )
}

fn verdicts(detail: &TournamentDetail, palette: &Palette) -> Option<Div> {
    detail
        .verdicts
        .as_ref()
        .map(|verdicts| &verdicts.list)
        .filter(|list| !list.is_empty())
        .map(|list| {
            v_flex()
                .gap(space::XS)
                .text_size(font::BODY)
                .children(list.iter().map(|entry| {
                    let ok = entry.verdict == "ok";
                    h_flex()
                        .gap(space::S)
                        .child(
                            if ok {
                                icon("circle-check")
                            } else {
                                icon("circle-x")
                            }
                            .size(px(14.))
                            .text_color(if ok {
                                palette.success
                            } else {
                                palette.error
                            }),
                        )
                        .child(entry.condition.clone())
                        .when(!ok, |row| {
                            row.child(
                                div()
                                    .text_color(palette.text_muted)
                                    .child(format!("· {}", entry.verdict)),
                            )
                        })
                }))
        })
}

fn standing_rows(
    shown: &[kchess_contracts::types::TournamentStanding],
    me: &str,
) -> Vec<widgets::Standing> {
    shown
        .iter()
        .map(|row| widgets::Standing {
            rank: row.rank.as_f64().unwrap_or_default() as u32,
            title: row.title.clone().map(SharedString::from),
            name: row.name.clone(),
            rating: number(row.rating.as_ref()).map(|rating| rating as i64),
            detail: number(row.performance.as_ref())
                .map(|performance| SharedString::from(text::tournaments::perf(&performance)))
                .or_else(|| row.sheet.clone().map(SharedString::from)),
            score: number(row.score.as_ref())
                .map_or(String::new(), |score| score.to_string())
                .into(),
            hot: row.fire == Some(true),
            mine: row.name.to_lowercase() == me,
            team: false,
        })
        .collect()
}

fn podium_place(
    index: usize,
    entry: &kchess_contracts::types::TournamentPodium,
    palette: &Palette,
) -> Div {
    let mut line = text::tournaments::pts(&number(entry.score.as_ref()).unwrap_or_default());
    if let Some(performance) = number(entry.performance.as_ref()) {
        line.push_str(&text::tournaments::perf_2(&performance));
    }
    v_flex()
        .flex_1()
        .items_center()
        .gap(space::XXS)
        .p(space::M)
        .rounded(radii::BOX)
        .bg(palette.accented)
        .child(
            icon("trophy")
                .size(icon_size::LARGE)
                .text_color(kchess_ui::theme::medal(index)),
        )
        .child(
            player_link(("podium", index), entry.name.clone(), palette.primary)
                .font_weight(FontWeight::MEDIUM),
        )
        .child(widgets::caption(line, palette))
}

fn one_page<T>(rows: &[T], page: usize, per_page: usize) -> &[T] {
    let start = (page - 1) * per_page;
    rows.get(start..rows.len().min(start + per_page))
        .unwrap_or(&[])
}

#[cfg(test)]
mod tests {
    use super::facts;
    use super::featured_clock;
    use super::featured_running;
    use super::status_line;
    use kchess_contracts::types::TournamentDetail;
    use kchess_contracts::types::TournamentFeatured;
    use serde_json::Value;
    use serde_json::json;
    use shakmaty::Color;

    fn detail(fields: Value) -> TournamentDetail {
        let mut detail = json!({
            "id": "a", "system": "arena", "name": "Hourly", "status": "created",
            "variant": "standard", "variantName": "Standard", "rated": false,
            "clock": { "limit": 180, "increment": 0 }, "nbPlayers": 0, "startsAt": 0,
            "playable": true, "standing": [],
        });
        for (key, value) in fields.as_object().expect("fields") {
            detail[key] = value.clone();
        }
        serde_json::from_value(detail).expect("a tournament")
    }

    fn featured(fields: Value) -> TournamentFeatured {
        let mut featured = json!({
            "id": "g", "fen": "", "orientation": "white",
            "white": { "name": "A" }, "black": { "name": "B" },
        });
        for (key, value) in fields.as_object().expect("fields") {
            featured[key] = value.clone();
        }
        serde_json::from_value(featured).expect("a featured game")
    }

    #[test]
    fn the_top_games_side_to_move_loses_time_between_refreshes() {
        let featured = featured(json!({
            "fen": "8/8/8/8/8/8/8/8 b - - 0 1", "lastMove": "e2e4",
            "clocks": { "white": 255, "black": 239 },
        }));
        assert_eq!(
            featured_clock(&featured, Color::Black, 30.),
            Some(("3:29".to_string(), true))
        );
        assert_eq!(
            featured_clock(&featured, Color::White, 30.),
            Some(("4:15".to_string(), false))
        );

        assert_eq!(
            featured_clock(&featured, Color::Black, 400.),
            Some(("0:00.0".to_string(), true))
        );
    }

    #[test]
    fn the_top_games_clocks_wait_for_the_first_move() {
        let featured = featured(json!({
            "fen": "8/8/8/8/8/8/8/8 w - - 0 1", "clocks": { "white": 180, "black": 180 },
        }));
        assert_eq!(featured_running(&featured), None);
        assert_eq!(
            featured_clock(&featured, Color::White, 30.),
            Some(("3:00".to_string(), false))
        );
    }

    #[test]
    fn the_status_says_what_happens_next() {
        assert_eq!(
            status_line(&detail(json!({ "status": "finished" }))),
            "Finished"
        );
        assert_eq!(
            status_line(&detail(
                json!({ "status": "created", "secondsToStart": 290 })
            )),
            "Starts in 5 min"
        );
        assert_eq!(
            status_line(&detail(
                json!({ "status": "started", "secondsToFinish": 61 })
            )),
            "2 min left"
        );
        assert_eq!(
            status_line(&detail(json!({ "status": "started" }))),
            "Under way"
        );
    }

    #[test]
    fn one_player_is_not_said_as_players() {
        assert_eq!(super::player_count(1.), " · 1 player · ");
        assert_eq!(super::player_count(12_034.), " · 12,034 players · ");
    }

    #[test]
    fn facts_name_the_clock_variant_and_length() {
        let detail = detail(json!({
            "clock": { "limit": 180, "increment": 2 }, "variant": "atomic",
            "variantName": "Atomic", "rated": true, "minutes": 60, "berserkable": true,
        }));
        assert_eq!(
            facts(&detail),
            ["3+2", "Atomic", "Rated", "60 min", "Berserk allowed"]
        );
    }
}
