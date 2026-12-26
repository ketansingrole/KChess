use super::*;
use kchess_contracts::check::BroadcastPlayerId;
use kchess_contracts::types::{BroadcastPlayer, BroadcastPlayerDetail, BroadcastTeam};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_board::widgets::{Standing, standings_rows};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum TourTab {
    #[default]
    Boards,
    Players,
    Standings,
}

#[derive(Default)]
pub(super) struct TourTabs {
    pub(super) tab: TourTab,
    players: Option<Vec<BroadcastPlayer>>,
    teams: Option<Vec<BroadcastTeam>>,
    player: Option<BroadcastPlayerDetail>,
    reads: Loading,
}

impl TourTabs {
    pub(super) fn reset(&mut self) {
        self.tab = TourTab::Boards;
        self.players = None;
        self.teams = None;
        self.player = None;
        self.reads.stop();
    }
}

fn score(points: Option<f64>, played: Option<u32>) -> SharedString {
    let Some(points) = points else {
        return SharedString::default();
    };
    let whole = points.trunc();
    let half = points - whole >= 0.5;
    let text = match (whole as i64, half) {
        (0, true) => "½".to_string(),
        (whole, true) => format!("{whole}½"),
        (whole, false) => whole.to_string(),
    };
    match played {
        Some(played) => format!("{text}/{played}").into(),
        None => text.into(),
    }
}

fn player_standing(index: usize, player: &BroadcastPlayer) -> Standing {
    let detail = [player.federation.clone(), player.team.clone()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    Standing {
        rank: player.rank.unwrap_or(index as u32 + 1),
        title: player.title.clone().map(SharedString::from),
        name: player.name.clone(),
        rating: player.rating,
        detail: (!detail.is_empty()).then(|| detail.into()),
        score: score(player.score, player.played),
        hot: false,
        mine: false,
        team: true,
    }
}

impl WatchPage {
    pub(super) fn choose_tour_tab(&mut self, tab: TourTab, cx: &mut Context<Self>) {
        let Some(tour) = self.broadcasts.tour.as_ref() else {
            return;
        };
        let id = LichessId::new(tour.id.clone());
        let tabs = &mut self.broadcasts.tabs;
        tabs.tab = tab;
        tabs.player = None;
        let core = cx.global::<AppCore>().clone();
        match tab {
            TourTab::Boards => tabs.reads.stop(),
            TourTab::Players => tabs.reads.load(
                cx,
                "watch",
                |this: &mut WatchPage| &mut this.broadcasts.tabs.reads,
                core.lookup(id.map(|tour_id| calls::BroadcastPlayers { tour_id })),
                |this, answer, _| {
                    if let Ok(players) = answer {
                        this.broadcasts.tabs.players = Some(players);
                    }
                },
            ),
            TourTab::Standings => tabs.reads.load(
                cx,
                "watch",
                |this: &mut WatchPage| &mut this.broadcasts.tabs.reads,
                core.lookup(id.map(|tour_id| calls::BroadcastTeams { tour_id })),
                |this, answer, _| {
                    if let Ok(teams) = answer {
                        this.broadcasts.tabs.teams = Some(teams);
                    }
                },
            ),
        }
        cx.notify();
    }

    fn open_broadcast_player(&mut self, player: String, cx: &mut Context<Self>) {
        let Some(tour) = self.broadcasts.tour.as_ref() else {
            return;
        };
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::BroadcastPlayerGames {
                tour_id: LichessId::new(tour.id.clone())?,
                player: BroadcastPlayerId::new(player)?,
            })
        }));
        self.broadcasts.tabs.reads.load(
            cx,
            "watch",
            |this: &mut WatchPage| &mut this.broadcasts.tabs.reads,
            call,
            |this, answer, _| {
                if let Ok(detail) = answer {
                    this.broadcasts.tabs.player = Some(detail);
                }
            },
        );
        cx.notify();
    }

    fn open_player_game(
        &mut self,
        round: String,
        game: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.broadcasts.tabs.tab = TourTab::Boards;
        self.broadcasts.tabs.player = None;
        self.open_round(round, game, window, cx);
    }

    pub(super) fn tour_tab_bar(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let Some(tour) = self.broadcasts.tour.as_ref() else {
            return div().into_any_element();
        };
        let mut tabs = vec![TourTab::Boards, TourTab::Players];
        if tour.team_table {
            tabs.push(TourTab::Standings);
        }
        let selected = tabs
            .iter()
            .position(|tab| *tab == self.broadcasts.tabs.tab)
            .unwrap_or(0);
        let pills = tabs
            .iter()
            .map(|tab| widgets::Pill {
                icon: None,
                label: SharedString::new_static(match tab {
                    TourTab::Boards => text::watch::BOARDS.as_str(),
                    TourTab::Players => text::PAGE_PLAYERS.as_str(),
                    TourTab::Standings => text::watch::STANDINGS.as_str(),
                }),
                badge: None,
                disabled: false,
            })
            .collect();
        let page = cx.entity().downgrade();
        widgets::header_pills(
            "broadcast-tabs",
            pills,
            selected,
            move |index, _, cx| {
                let tab = tabs[index];
                page.update(cx, |this, cx| this.choose_tour_tab(tab, cx))
                    .ok();
            },
            palette,
        )
        .into_any_element()
    }

    pub(super) fn tour_tab_body(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let tabs = &self.broadcasts.tabs;
        if let Some(error) = tabs.reads.error() {
            let tab = tabs.tab;
            return widgets::retry_line(
                "broadcast-tab-retry",
                error.clone(),
                palette.error,
                cx.listener(move |this, _, _, cx| this.choose_tour_tab(tab, cx)),
            )
            .into_any_element();
        }
        if let Some(detail) = &tabs.player {
            return self.player_games(detail, cx, palette);
        }
        let empty = |text: &'static str| widgets::hint(text, palette).into_any_element();
        match tabs.tab {
            TourTab::Players => match &tabs.players {
                None => {
                    widgets::loading(text::watch::READING_THE_PLAYERS, palette).into_any_element()
                }
                Some(players) if players.is_empty() => empty(text::watch::NO_PLAYERS_YET.as_str()),
                Some(players) => {
                    let rows: Vec<Standing> = players
                        .iter()
                        .enumerate()
                        .map(|(index, player)| player_standing(index, player))
                        .collect();
                    let ids: Vec<(String, String)> = players
                        .iter()
                        .map(|player| (player.id.clone(), player.name.clone()))
                        .collect();
                    v_flex()
                        .gap(space::XXS)
                        .children(
                            standings_rows("broadcast-player-name", &rows, palette)
                                .zip(ids)
                                .enumerate()
                                .map(|(index, (row, (id, name)))| {
                                    div()
                                        .id(("broadcast-player", index))
                                        .test_support()
                                        .role(Role::Button)
                                        .keyboard_focus(palette.primary)
                                        .aria_label(name)
                                        .rounded(radii::BOX)
                                        .cursor_pointer()
                                        .pressable(palette)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.open_broadcast_player(id.clone(), cx)
                                        }))
                                        .child(row)
                                }),
                        )
                        .into_any_element()
                }
            },
            TourTab::Standings => match &tabs.teams {
                None => {
                    widgets::loading(text::watch::READING_THE_STANDINGS, palette).into_any_element()
                }
                Some(teams) if teams.is_empty() => empty(text::watch::NO_STANDINGS_YET.as_str()),
                Some(teams) => {
                    let rows: Vec<Standing> = teams
                        .iter()
                        .enumerate()
                        .map(|(index, team)| Standing {
                            rank: index as u32 + 1,
                            name: team.name.clone(),
                            rating: team.average_rating,
                            detail: Some(
                                text::watch::game_points(
                                    score(Some(team.game_points), None),
                                    text::watch::matches_count(text::Count::of(
                                        team.matches as f64,
                                    )),
                                )
                                .into(),
                            ),
                            score: score(Some(team.match_points), None),
                            team: true,
                            ..Standing::default()
                        })
                        .collect();
                    v_flex()
                        .id("broadcast-teams")
                        .test_support()
                        .gap(space::XXS)
                        .children(standings_rows("broadcast-team", &rows, palette))
                        .into_any_element()
                }
            },
            TourTab::Boards => div().into_any_element(),
        }
    }

    fn player_games(
        &self,
        detail: &BroadcastPlayerDetail,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let rounds = self
            .broadcasts
            .tour
            .as_ref()
            .map(|tour| tour.rounds.clone())
            .unwrap_or_default();
        let player = &detail.player;
        let summary = [
            player.title.clone(),
            Some(player.name.clone()),
            player.rating.map(|rating| rating.to_string()),
            player.federation.clone(),
            Some(score(player.score, player.played).to_string()).filter(|s| !s.is_empty()),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        v_flex()
            .gap(space::S)
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        Button::new("broadcast-player-back")
                            .ghost()
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .icon(icon("users"))
                            .accessibility_label(text::PAGE_PLAYERS)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.broadcasts.tabs.player = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("broadcast-player-summary")
                            .test_support()
                            .aria_label(summary.clone())
                            .text_label()
                            .child(summary),
                    ),
            )
            .when(detail.games.is_empty(), |list| {
                list.child(widgets::hint(text::NO_GAMES_YET, palette))
            })
            .children(detail.games.iter().enumerate().map(|(index, game)| {
                let round_name = rounds
                    .iter()
                    .find(|round| round.id == game.round_id)
                    .map_or_else(String::new, |round| round.name.clone());
                player_game(index, game, round_name, palette, cx)
            }))
            .into_any_element()
    }
}

fn player_game(
    index: usize,
    game: &kchess_contracts::types::BroadcastPlayerGame,
    round_name: String,
    palette: &Palette,
    cx: &Context<WatchPage>,
) -> impl IntoElement + use<> {
    let side = text::side_title(game.color);
    let result = if game.ongoing {
        text::watch::LIVE.to_string()
    } else {
        game.points.clone().unwrap_or_default()
    };
    let opponent = [
        game.opponent.title.clone(),
        Some(game.opponent.name.clone()),
        game.opponent.rating.map(|rating| format!("({rating})")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ");
    let label = text::watch::against(&round_name, side, &opponent, &result);
    let (round, id) = (game.round_id.clone(), game.game_id.clone());
    h_flex()
        .id(("broadcast-player-game", index))
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .gap(space::M)
        .px(space::S)
        .py(space::S_NUDGE)
        .rounded(radii::BOX)
        .text_size(font::BODY)
        .cursor_pointer()
        .pressable(palette)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_player_game(round.clone(), id.clone(), window, cx)
        }))
        .child(
            div()
                .w(px(96.))
                .flex_none()
                .truncate()
                .text_color(palette.text_muted)
                .child(round_name),
        )
        .child(
            div()
                .w(px(48.))
                .flex_none()
                .text_color(palette.text_muted)
                .child(side),
        )
        .child(div().flex_1().min_w_0().truncate().child(opponent))
        .children(game.rating_diff.map(|diff| {
            div().text_color(palette.text_muted).child(if diff > 0 {
                format!("+{diff}")
            } else {
                diff.to_string()
            })
        }))
        .child(div().w(px(32.)).flex_none().text_align_end().child(result))
}
