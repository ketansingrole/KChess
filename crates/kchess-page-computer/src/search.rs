use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use kchess_games::computer::{Asked, search_that_opens_the_engine};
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
                kchess_ui_board::position_engine::stop_engine("computer-game", cx)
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
        let core = cx.global::<AppCore>();
        let found = match search.asked(self.game()) {
            Asked::Lookup(call) => {
                let lookup = core.lookup(call);
                let search = search.clone();
                cx.spawn(async move |_, _| Ok(search.found(lookup.await.warn_on_err())))
            }
            Asked::Human(call) => {
                let asked = core.request(call);
                cx.spawn(async move |_, _| asked.await.map(Answer::Move))
            }
            Asked::Engine(call) => {
                self.engine_opening = EngineOpening::Asked;
                let asked = core.request(call);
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

    pub(crate) fn open_engine_early(&mut self, cx: &mut Context<Self>) {
        let wanted = self.engine_opening == EngineOpening::Wanted
            && self.game().opponent() == Opponent::Engine;
        if !(wanted && self.interactive()) {
            return;
        }
        self.engine_opening = EngineOpening::Asked;
        let opened = cx
            .global::<AppCore>()
            .request(search_that_opens_the_engine(self.game()));
        cx.background_executor()
            .spawn(async move {
                if let Err(cause) = opened.await
                    && !cause.aborted
                {
                    kchess_ui_app::log::write(
                        kchess_contracts::Level::Debug,
                        "computer-game",
                        &format!("The engine did not open early: {}", cause.message),
                    );
                }
            })
            .detach();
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
}

pub(crate) fn new_session(game: ComputerGame) -> ComputerController {
    static SESSIONS: AtomicU64 = AtomicU64::new(1);
    let session = SessionId::new(SESSIONS.fetch_add(1, Ordering::Relaxed));
    ComputerController::new(session, game)
}
