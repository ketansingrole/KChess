use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use kchess_contracts::types::{BestMoveOptions, LookupOptionsFields};
use kchess_domain::games::turns::Source;
use kchess_ui::text;

impl ComputerPage {
    pub(crate) fn game(&self) -> &ComputerGame {
        self.session.game()
    }

    pub(crate) fn step(&mut self, input: ComputerInput, cx: &mut Context<Self>) -> bool {
        let context = ComputerContext {
            host: self.host(),
            open: self.saver.loaded(),
            roll: kchess_games::random_unit().warn_on_err().unwrap_or(0.0),
        };
        let outcome = self.session.step(input, &context);
        if let Verdict::Refused(ComputerRefusal::Setup(cause)) = &outcome.verdict {
            self.log_warn(&cause.message());
        }
        let applied = outcome.applied();
        for issued in outcome.effects {
            self.perform(issued.effect, cx);
        }
        applied
    }

    fn perform(&mut self, effect: ComputerEffect, cx: &mut Context<Self>) {
        match effect {
            ComputerEffect::Search(search) => self.search_from(*search, cx),
            ComputerEffect::StopEngine => {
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
            ComputerEffect::Moved { san, computer } => {
                let by = if computer {
                    crate::sound::By::Opponent
                } else {
                    crate::sound::By::Player
                };
                crate::sound::move_sound_in(&san, self.game().setup().variant, by, cx);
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
            ComputerEffect::LowTime => crate::sound::play(crate::sound::Sound::LowTime, cx),
            ComputerEffect::CheckEngine => self.check_engine(cx),
        }
    }

    fn search_from(&mut self, search: Search, cx: &mut Context<Self>) {
        let found = match &search.source {
            Source::Games(sparring) => {
                let options = LookupOptionsFields {
                    database: Some(sparring.database.clone()),
                    player: Some(sparring.player.clone()),
                    color: Some(!self.user_color()),
                    ..LookupOptionsFields::default()
                };
                let lookup = self.lookup(&search, PositionLookupKind::Database, options, cx);
                cx.spawn(async move |_, _| {
                    let played = lookup.await.warn_on_err().map(played_counts);
                    Ok(Answer::Played(played.unwrap_or_default()))
                })
            }
            Source::Explorer(band) => {
                let options = LookupOptionsFields {
                    speeds: Some(vec![Speed::Blitz, Speed::Rapid, Speed::Classical]),
                    ratings: Some(vec![*band]),
                    ..LookupOptionsFields::default()
                };
                let lookup = self.lookup(&search, PositionLookupKind::Opening, options, cx);
                cx.spawn(async move |_, _| {
                    let found = lookup.await.warn_on_err();
                    Ok(found.map_or(Answer::Unavailable, |found| {
                        Answer::Played(played_counts(found))
                    }))
                })
            }
            Source::Human(band) => {
                let asked = cx.global::<AppCore>().request(calls::build(|| {
                    Ok(calls::HumanMove {
                        moves: Moves::new(search.request.moves.clone())?,
                        rating: Bounded::new(u64::from(*band))?,
                        options: Some(BestMoveOptions::new((&search.request.options).into())?),
                    })
                }));
                cx.spawn(async move |_, _| asked.await.map(Answer::Move))
            }
            Source::Engine => {
                let asked = cx.global::<AppCore>().request(calls::build(|| {
                    Ok(calls::BestMove {
                        moves: Moves::new(search.request.moves.clone())?,
                        level: search.request.level,
                        options: Some(BestMoveOptions::new((&search.request.options).into())?),
                    })
                }));
                cx.spawn(async move |_, _| asked.await.map(Answer::Move))
            }
        };
        cx.notify();
        self.search = Some(cx.spawn(async move |this, cx| {
            let answer = found.await;
            this.update(cx, |this, cx| this.answered(search, answer, cx))
                .ok();
        }));
    }

    fn lookup(
        &self,
        search: &Search,
        kind: PositionLookupKind,
        options: LookupOptionsFields,
        cx: &App,
    ) -> impl Future<Output = Result<PositionLookup, kchess_contracts::CoreError>> + 'static + use<>
    {
        cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PositionLookup {
                kind,
                fen: self.search_fen(&search.request)?,
                options: Some(LookupOptions::new(options)?),
            })
        }))
    }

    fn answered(
        &mut self,
        search: Search,
        answer: Result<Answer, kchess_contracts::CoreError>,
        cx: &mut Context<Self>,
    ) {
        if !self.session.waits_for(&search) {
            return;
        }
        let answer = match answer {
            Ok(answer) => {
                self.error = None;
                answer
            }
            Err(cause) => {
                if !cause.aborted {
                    self.log_warn(&text::computer::engine_operation_failed(&cause.message));
                    self.error = Some(cause.said);
                }
                Answer::Failed
            }
        };
        let search = Box::new(search);
        self.step(ComputerInput::Answered { search, answer }, cx);
        self.changed(cx);
    }

    fn search_fen(
        &self,
        request: &computer::SearchRequest,
    ) -> Result<Fen, kchess_contracts::CoreError> {
        Fen::new(
            self.position_at(request.count)
                .as_ref()
                .map(kchess_domain::rules::make_fen)
                .unwrap_or_default(),
        )
    }
}

pub(crate) fn new_session(game: ComputerGame) -> ComputerController {
    static SESSIONS: AtomicU64 = AtomicU64::new(1);
    let session = SessionId::new(SESSIONS.fetch_add(1, Ordering::Relaxed));
    ComputerController::new(session, game)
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
