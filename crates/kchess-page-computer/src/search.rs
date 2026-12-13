use super::*;
use kchess_contracts::types::{BestMoveOptions, LookupOptionsFields};
use kchess_domain::games::turns::Source;
use kchess_ui::text;

impl ComputerPage {
    pub(crate) fn perform(
        &mut self,
        effects: Result<Vec<Effect>, kchess_domain::refusal::Refusal>,
        cx: &mut Context<Self>,
    ) {
        let effects = match effects {
            Ok(effects) => effects,
            Err(cause) => {
                self.log_warn(&cause.message());
                return;
            }
        };
        for effect in effects {
            match effect {
                Effect::StopEngine => {
                    let stop = cx.global::<AppCore>().request(calls::StopEngine {});
                    cx.background_executor()
                        .spawn(async move {
                            if let Err(cause) = stop.await {
                                crate::log::write(
                                    Level::Warn,
                                    "computer-game",
                                    &format!("Could not stop engine: {}", cause.message),
                                );
                            }
                        })
                        .detach();
                }
                Effect::ComputerTurn => {
                    self.turns.began();
                    self.computer_turn(cx)
                }
                Effect::Moved { san, computer } => {
                    crate::sound::move_sound_in(&san, self.game.setup().variant, cx);
                    if computer {
                        kchess_ui_app::notifications::announce(
                            kchess_ui_app::notifications::Announcement {
                                kind: kchess_contracts::types::NotificationKind::ComputerMove,
                                title: text::computer::moved(self.opponent_name()),
                                body: text::computer::your_move(&san),
                                link: kchess_contracts::types::NotificationLink::ComputerGame,
                                key: None,
                            },
                            cx,
                        );
                    }
                }
                Effect::Flagged => crate::sound::play(crate::sound::Sound::LowTime, cx),
                Effect::Failed => {
                    self.turns.failed();
                    self.check_engine(cx);
                }
                Effect::Cancelled => {}
            }
        }
    }

    pub(crate) fn computer_turn(&mut self, cx: &mut Context<Self>) {
        if !self.saver.loaded() || self.turns.stalled() {
            return;
        }
        let host = self.host();
        let Some(request) = self.game.search_start(&host) else {
            return;
        };
        let source = self.turns.source(
            &self.game.opponent(),
            self.game.setup().is_standard_start(),
            request.count,
        );
        self.search_from(source, request, cx);
    }

    fn search_from(&mut self, source: Source, request: SearchRequest, cx: &mut Context<Self>) {
        match source {
            Source::Games(sparring) => self.move_from_games(request, sparring, cx),
            Source::Explorer(band) => self.move_from_explorer(request, band, cx),
            Source::Human(band) => self.human_search(request, band, cx),
            Source::Engine => self.engine_search(request, cx),
        }
    }

    fn search_fen(&self, request: &SearchRequest) -> Result<Fen, kchess_contracts::CoreError> {
        Fen::new(
            self.position_at(request.count)
                .as_ref()
                .map(kchess_domain::rules::make_fen)
                .unwrap_or_default(),
        )
    }

    fn move_from_explorer(&mut self, request: SearchRequest, band: u32, cx: &mut Context<Self>) {
        let lookup = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PositionLookup {
                kind: PositionLookupKind::Opening,
                fen: self.search_fen(&request)?,
                options: Some(LookupOptions::new(LookupOptionsFields {
                    speeds: Some(vec![Speed::Blitz, Speed::Rapid, Speed::Classical]),
                    ratings: Some(vec![band]),
                    ..LookupOptionsFields::default()
                })?),
            })
        }));
        cx.notify();
        self.search = Some(cx.spawn(async move |this, cx| {
            let found = lookup.await.warn_on_err();
            this.update(cx, |this, cx| {
                let Some(found) = found else {
                    let next = this.turns.explorer_unavailable(band);
                    return this.search_from(next, request, cx);
                };
                let roll = kchess_games::random_unit().warn_on_err().unwrap_or(0.0);
                match human::from_games(&played_counts(found), roll) {
                    Some(uci) => this.search_finished(&request, Ok(uci), cx),
                    None => {
                        let next = this
                            .turns
                            .no_move_found(&Source::Explorer(band), request.count);
                        this.search_from(next, request, cx);
                    }
                }
            })
            .ok();
        }));
    }

    fn human_search(&mut self, request: SearchRequest, band: u32, cx: &mut Context<Self>) {
        let search = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::HumanMove {
                moves: Moves::new(request.moves.clone())?,
                rating: Bounded::new(u64::from(band))?,
                options: Some(BestMoveOptions::new((&request.options).into())?),
            })
        }));
        cx.notify();
        self.search = Some(cx.spawn(async move |this, cx| {
            let reply = search.await;
            this.update(cx, |this, cx| this.search_finished(&request, reply, cx))
                .ok();
        }));
    }

    fn move_from_games(
        &mut self,
        request: SearchRequest,
        sparring: Sparring,
        cx: &mut Context<Self>,
    ) {
        let sparring_asked = sparring.clone();
        let lookup = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PositionLookup {
                kind: PositionLookupKind::Database,
                fen: self.search_fen(&request)?,
                options: Some(LookupOptions::new(LookupOptionsFields {
                    database: Some(sparring.database),
                    player: Some(sparring.player),
                    color: Some(!self.user_color()),
                    ..LookupOptionsFields::default()
                })?),
            })
        }));
        cx.notify();
        self.search = Some(cx.spawn(async move |this, cx| {
            let found = lookup.await.warn_on_err();
            this.update(cx, |this, cx| {
                let moves = found.map(played_counts).unwrap_or_default();
                let roll = kchess_games::random_unit().warn_on_err().unwrap_or(0.0);
                match computer::pick_from_games(&moves, roll) {
                    Some(uci) => this.search_finished(&request, Ok(uci), cx),
                    None => {
                        let next = this
                            .turns
                            .no_move_found(&Source::Games(sparring_asked.clone()), request.count);
                        this.search_from(next, request, cx);
                    }
                }
            })
            .ok();
        }));
    }

    fn engine_search(&mut self, request: SearchRequest, cx: &mut Context<Self>) {
        let search = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::BestMove {
                moves: Moves::new(request.moves.clone())?,
                level: request.level,
                options: Some(BestMoveOptions::new((&request.options).into())?),
            })
        }));
        cx.notify();
        self.search = Some(cx.spawn(async move |this, cx| {
            let reply = search.await;
            this.update(cx, |this, cx| this.search_finished(&request, reply, cx))
                .ok();
        }));
    }

    fn search_finished(
        &mut self,
        request: &SearchRequest,
        reply: Result<String, kchess_contracts::CoreError>,
        cx: &mut Context<Self>,
    ) {
        let host = self.host();
        let effects = match reply {
            Ok(reply) => {
                self.error = None;
                self.turns.answered();
                self.game.search_reply(request, &reply, &host)
            }
            Err(cause) => {
                if !cause.aborted {
                    self.log_warn(&text::computer::engine_operation_failed(&cause.message));
                    self.error = Some(cause.said);
                }
                self.game.search_failed(request)
            }
        };
        self.perform(Ok(effects), cx);
        self.changed(cx);
    }
}

fn played_counts(lookup: PositionLookup) -> Vec<(String, u64)> {
    lookup
        .saved
        .moves
        .into_iter()
        .map(|played| {
            let games = [played.white, played.draws, played.black]
                .into_iter()
                .flatten()
                .sum::<i64>();
            (played.uci, u64::try_from(games).unwrap_or(0))
        })
        .collect()
}
