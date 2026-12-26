use super::draw::analyse_board;
use super::organise::ALL_ROUNDS;
use super::{Broadcasts, SEARCH_DELAY, want_covers};
use crate::core::AppCore;
use crate::widgets::Choice;
use crate::{Pending, WatchPage, origin_of};
use futures::FutureExt as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{BroadcastQuery, LichessId, Username};
use kchess_ui::text;
use std::time::Duration;

impl Broadcasts {
    fn show_round_chosen(&self, window: &mut Window, cx: &mut App) {
        let round = SharedString::from(self.round.clone());
        self.round_select.update(cx, |select, cx| {
            select.set_selected_value(&round, window, cx)
        });
    }
}

impl WatchPage {
    pub(crate) fn search(&mut self, cx: &mut Context<Self>) {
        let broadcasts = &mut self.broadcasts;
        let query = broadcasts.query.read(cx).value().trim().to_string();
        broadcasts.results.clear();
        cx.notify();
        if query.is_empty() {
            broadcasts.searching.stop();
            broadcasts._search = None;
            return;
        }
        broadcasts.directory.creator = None;
        self.find(query, 1, SEARCH_DELAY, cx);
    }

    pub(super) fn search_page(&mut self, page: u32, cx: &mut Context<Self>) {
        let query = self.broadcasts.query.read(cx).value().trim().to_string();
        self.find(query, page, Duration::ZERO, cx);
    }

    fn find(&mut self, query: String, page: u32, delay: Duration, cx: &mut Context<Self>) {
        let broadcasts = &mut self.broadcasts;
        let turn = broadcasts.searching.start();
        let core = cx.global::<AppCore>().clone();
        let creator = query.strip_prefix('@').map(|name| name.trim().to_string());
        broadcasts._search = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let answer = match &creator {
                Some(name) => core
                    .request(calls::build(|| {
                        Ok(calls::UserBroadcasts {
                            username: Username::new(name.clone())?,
                            page: Some(kchess_contracts::check::Bounded::new(u64::from(page))?),
                        })
                    }))
                    .await
                    .map(|page| (page.items.clone(), Some(page))),
                None => core
                    .request(calls::build(|| {
                        Ok(calls::Broadcasts {
                            query: Some(BroadcastQuery::new(query)?),
                        })
                    }))
                    .await
                    .map(|found| (found, None)),
            };
            this.update(cx, |this, cx| {
                let broadcasts = &mut this.broadcasts;
                if !broadcasts.searching.settle(turn, "watch", &answer) {
                    return;
                }
                if let Ok((found, page)) = answer {
                    want_covers(&found, cx);
                    broadcasts.results = found;
                    broadcasts.directory.creator = creator.zip(page);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn broadcast_round(&self) -> String {
        self.broadcasts.round.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn organises_broadcast(&self, cx: &App) -> bool {
        self.broadcasts
            .tour
            .as_ref()
            .is_some_and(|tour| self.broadcasts.directory.owns(&tour.id, cx))
    }

    pub(super) fn open_tour(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tour_at(id, None, String::new(), window, cx);
    }

    pub(crate) fn open_tour_at(
        &mut self,
        id: String,
        wanted: Option<String>,
        game: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_for_tour(cx);
        self.read_tour(id, wanted, game, window, cx);
    }

    pub(super) fn open_listed(
        &mut self,
        tour: String,
        live_round: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_for_tour(cx);
        if let Some(round) = live_round {
            self.open_round(round, String::new(), window, cx);
        }
        self.read_tour(tour, None, String::new(), window, cx);
    }

    fn leave_for_tour(&mut self, cx: &mut Context<Self>) {
        self.broadcasts.redo = None;
        self.broadcasts.tabs.reset();
        self.stop(cx);
        self.check_owner(cx);
    }

    fn follows_round(&self, round: &str) -> bool {
        let open = self.watching_round.starting() || self.watching_round.session().is_some();
        open && !self.broadcasts.ended && self.broadcasts.round == round
    }

    fn read_tour(
        &mut self,
        id: String,
        wanted: Option<String>,
        game: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let epoch = self.epoch.current();
        let call = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::BroadcastTour {
                id: LichessId::new(id)?,
            })
        }));
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.epoch.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(tour) => {
                        let linked = wanted
                            .as_ref()
                            .and_then(|wanted| tour.rounds.iter().find(|r| r.id == *wanted));
                        let round = linked
                            .or_else(|| kchess_games::broadcast::opening_round(&tour))
                            .map(|r| r.id.clone());
                        let linked = linked.is_some();
                        let all = tour
                            .rounds
                            .iter()
                            .any(|r| r.ongoing)
                            .then(|| Choice::new(ALL_ROUNDS, text::watch::ALL_LIVE_ROUNDS));
                        let items: Vec<Choice> = all
                            .into_iter()
                            .chain(tour.rounds.iter().map(|r| {
                                let label = if r.ongoing {
                                    text::watch::round_live(&r.name)
                                } else if r.finished {
                                    r.name.clone()
                                } else {
                                    text::watch::round_upcoming(&r.name)
                                };
                                Choice::new(r.id.clone(), label)
                            }))
                            .collect();
                        this.broadcasts
                            .round_select
                            .update(cx, |select, cx| select.set_items(items, window, cx));
                        this.broadcasts.tour = Some(tour);
                        if let Some(round) = round {
                            if this.follows_round(&round) {
                                this.broadcasts.show_round_chosen(window, cx);
                                this.engine_games_changed(cx);
                                cx.notify();
                                return;
                            }
                            let game = if linked { game.clone() } else { String::new() };
                            this.open_round(round, game, window, cx);
                        } else {
                            this.stop(cx);
                        }
                    }
                    Err(cause) => {
                        this.stop(cx);
                        this.error = Some(kchess_ui_app::loading::failed("watch", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.epoch.hold(task);
    }

    pub(crate) fn open_round(
        &mut self,
        round: String,
        game: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.target = None;
        let broadcasts = &mut self.broadcasts;
        if broadcasts.round != round || broadcasts.selected != game {
            broadcasts.return_to_game();
        }
        broadcasts.round = round.clone();
        broadcasts.games.clear();
        broadcasts.clocks.clear();
        broadcasts.previews.clear();
        broadcasts.selected = game;
        broadcasts.ply = None;
        broadcasts.ended = false;
        broadcasts.show_round_chosen(window, cx);
        let whole = (round == ALL_ROUNDS).then(|| {
            let tour = broadcasts.tour.as_ref();
            (
                tour.map(|tour| tour.id.clone()).unwrap_or_default(),
                tour.and_then(|tour| tour.group.as_ref())
                    .map(|group| group.id.clone()),
            )
        });
        self.start_feed(
            Pending::Round,
            move |core| match whole {
                Some((tour, group)) => core
                    .request(calls::build(|| {
                        Ok(calls::WatchBroadcastTour {
                            tour_id: LichessId::new(tour)?,
                            group_id: group.map(LichessId::new).transpose()?,
                        })
                    }))
                    .boxed_local(),
                None => core
                    .request(calls::build(|| {
                        Ok(calls::WatchBroadcast {
                            round_id: LichessId::new(round)?,
                        })
                    }))
                    .boxed_local(),
            },
            |this, cx| this.broadcasts.redraw(cx),
            |this| {
                if this.broadcasts.tour.is_none() {
                    this.error = None;
                }
            },
            cx,
        );
    }

    pub(crate) fn leave_tour(&mut self, cx: &mut Context<Self>) {
        let broadcasts = &mut self.broadcasts;
        broadcasts.redo = None;
        broadcasts.tabs.reset();
        broadcasts.tour = None;
        broadcasts.round.clear();
        broadcasts.selected.clear();
        broadcasts.games.clear();
        broadcasts.clocks.clear();
        broadcasts.ended = false;
        self.stop(cx);
        self.engine_changed(cx);
    }

    pub(crate) fn can_step(&self, direction: kchess_ui_nav::swipe::Direction) -> bool {
        if self.tab != crate::Tab::Broadcasts {
            return false;
        }
        let broadcasts = &self.broadcasts;
        if direction < 0 {
            return !broadcasts.selected.is_empty() || broadcasts.tour.is_some();
        }
        match &broadcasts.redo {
            Some((tour, game)) if !game.is_empty() => {
                broadcasts.tour.as_ref().map(|t| t.id.as_str()) == Some(tour.as_str())
                    && broadcasts.selected.is_empty()
                    && broadcasts.games.iter().any(|g| g.id == *game)
            }
            Some(_) => broadcasts.tour.is_none(),
            None => false,
        }
    }

    pub(crate) fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tour_id = |broadcasts: &Broadcasts| {
            broadcasts
                .tour
                .as_ref()
                .map(|tour| tour.id.clone())
                .unwrap_or_default()
        };
        if direction < 0 {
            let tour = tour_id(&self.broadcasts);
            if !self.broadcasts.selected.is_empty() {
                let game = std::mem::take(&mut self.broadcasts.selected);
                self.broadcasts.redo = Some((tour, game));
            } else if self.broadcasts.tour.is_some() {
                self.leave_tour(cx);
                self.broadcasts.redo = Some((tour, String::new()));
            }
        } else if let Some((tour, game)) = self.broadcasts.redo.take() {
            if game.is_empty() {
                self.open_tour(tour, window, cx);
            } else {
                self.broadcasts.select_game(game, cx);
            }
        }
        self.engine_changed(cx);
        cx.notify();
    }

    pub(crate) fn all_boards(&mut self, cx: &mut Context<Self>) {
        self.broadcasts.selected.clear();
        self.broadcasts.redo = None;
        self.broadcasts.return_to_game();
        self.engine_changed(cx);
    }

    pub(crate) fn analyse_broadcast(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(game) = self.broadcasts.current() else {
            return;
        };
        let pgn = game.pgn.clone();
        let origin = origin_of(&game.white, &game.black);
        let (ply, orientation) = (self.broadcasts.shown_ply(), self.broadcasts.orientation);
        window.defer(cx, move |window, cx| {
            analyse_board(pgn, ply, orientation, origin, window, cx)
        });
    }
}
