use super::*;
use kchess_domain::voice::GameCommand;
use kchess_ui::text;

struct Answer {
    said: text::Message,
    refused: Option<text::Message>,
    question: Option<Question>,
    done: text::Message,
}

impl ComputerPage {
    pub(super) fn voice_taking(&self) -> bool {
        self.interactive() && !self.thinking() && self.asked.is_none()
    }

    pub(super) fn voice_listening(&self) -> bool {
        self.voice_taking() || self.engine == Engine::Ready
    }

    pub(super) fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let context = format!(
            "{}:{}:{}",
            self.user_color() == Color::White,
            self.moves().join(" "),
            self.asked.is_some()
        );
        let listening = self.voice_listening();
        self.voice.sync(
            &context,
            Some(self.sans()),
            kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Game).to_vec(),
            listening,
            cx,
        );
    }

    fn voice_idle(&self) -> &'static str {
        if self.game().result().is_some() {
            text::computer::THE_GAME_IS_OVER_SAY_NEW.as_str()
        } else if self.ply() != self.moves().len() {
            text::computer::GO_TO_THE_LAST_MOVE_TO.as_str()
        } else {
            text::computer::WAIT_FOR_STOCKFISH_THEN_SAY_YOUR.as_str()
        }
    }

    fn no_takeback(&self) -> Option<text::Message> {
        if self.can_takeback() {
            None
        } else if self.game().flagged() {
            Some(text::computer::THE_GAME_IS_OVER_SAY_NEW)
        } else {
            Some(text::computer::NOTHING_TO_TAKE_BACK)
        }
    }

    fn no_resigning(&self) -> Option<text::Message> {
        if self.in_progress() {
            None
        } else if self.game().result().is_some() {
            Some(text::computer::THE_GAME_IS_OVER_SAY_NEW)
        } else {
            Some(text::computer::NO_MOVES_YET)
        }
    }

    fn voice_answers(&self) -> impl Fn(GameCommand) -> Answer + use<> {
        use kchess_ui::text::computer::{
            DONE, RESIGN_THIS_GAME_SAY_CONFIRM_OR, START_A_NEW_GAME_SAY_CONFIRM,
            SWITCH_SIDES_AND_RESTART_SAY_CONFIRM, TOOK_BACK_YOUR_LAST_MOVE,
        };
        let (no_takeback, no_resigning) = (self.no_takeback(), self.no_resigning());
        let said_to = |question, asking| {
            if self.asks_first(question) {
                asking
            } else {
                DONE
            }
        };
        let new_game = said_to(Question::NewGame, START_A_NEW_GAME_SAY_CONFIRM);
        let switch_sides = said_to(Question::SwitchSides, SWITCH_SIDES_AND_RESTART_SAY_CONFIRM);
        move |command| match command {
            GameCommand::Takeback => Answer {
                said: said::TAKE_BACK,
                refused: no_takeback,
                question: None,
                done: TOOK_BACK_YOUR_LAST_MOVE,
            },
            GameCommand::NewGame => Answer {
                said: said::NEW_GAME,
                refused: None,
                question: Some(Question::NewGame),
                done: new_game,
            },
            GameCommand::Resign => Answer {
                said: said::RESIGN,
                refused: no_resigning,
                question: Some(Question::Resign),
                done: RESIGN_THIS_GAME_SAY_CONFIRM_OR,
            },
            GameCommand::Flip => Answer {
                said: said::SWITCH_SIDES,
                refused: None,
                question: Some(Question::SwitchSides),
                done: switch_sides,
            },
        }
    }

    pub(super) fn voice_heard(
        &mut self,
        event: &kchess_ui_board::voice::VoiceEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use kchess_ui::text::computer::{
            CANCELLED, DONE, EXPECTED_CONFIRM_OR_CANCEL, SAY_CONFIRM_OR_CANCEL,
        };
        let setup = self
            .position_at(self.moves().len())
            .map(|position| Setup {
                variant: self.game().setup().variant,
                fen: kchess_domain::rules::make_fen(&position),
            })
            .unwrap_or_else(|| Setup::standard_at(""));
        let taking = self.voice_taking();
        let idle = self.voice_idle();
        let asked = self.asked;
        let answered = self.voice_answers();
        let mut run: Option<Deferred> = None;
        let Some(action) = ({
            let command = |text: &str| -> Option<kchess_ui_board::voice::moves::Reply> {
                if let Some(question) = asked {
                    let answer = kchess_ui_board::voice::moves::spoken_move(text, &setup);
                    return Some(match answer {
                        kchess_domain::voice::SpokenMove::Confirm => {
                            run = Some(Box::new(move |this, window, cx| {
                                this.asked = None;
                                window.close_dialog(cx);
                                this.answer(question, window, cx);
                            }));
                            reply(said::CONFIRM, DONE)
                        }
                        kchess_domain::voice::SpokenMove::Cancel => {
                            run = Some(Box::new(|this, window, cx| {
                                this.asked = None;
                                window.close_dialog(cx);
                                cx.notify();
                            }));
                            reply(said::CANCEL, CANCELLED)
                        }
                        _ => kchess_ui_board::voice::moves::Reply {
                            said: EXPECTED_CONFIRM_OR_CANCEL.into(),
                            feedback: SAY_CONFIRM_OR_CANCEL.into(),
                            understood: false,
                        },
                    });
                }
                let Answer {
                    said,
                    refused,
                    question,
                    done,
                } = answered(kchess_domain::voice::game_command(text)?);
                if let Some(refused) = refused {
                    return Some(kchess_ui_board::voice::moves::Reply {
                        understood: false,
                        ..reply(said, refused)
                    });
                }
                run = Some(match question {
                    Some(question) => {
                        Box::new(move |this, window, cx| this.ask(question, window, cx))
                    }
                    None => Box::new(|this, _, cx| this.takeback(cx)),
                });
                Some(reply(said, done))
            };
            self.voice.hear(
                event,
                &setup,
                kchess_ui_board::voice::moves::Turn {
                    taking,
                    idle: Some(idle),
                    immediate: false,
                },
                command,
                cx,
            )
        }) else {
            return;
        };
        if let Some(run) = run {
            run(self, window, cx);
        }
        if let kchess_ui_board::voice::moves::Action::Play(uci) = action {
            self.play(&uci, cx);
        }
        cx.notify();
    }
}

fn reply(said: text::Message, feedback: text::Message) -> kchess_ui_board::voice::moves::Reply {
    kchess_ui_board::voice::moves::Reply {
        said: said.into(),
        feedback: feedback.into(),
        understood: true,
    }
}

mod said {
    use kchess_ui::text::Message;

    pub(super) const CONFIRM: Message = Message::verbatim("confirm");
    pub(super) const CANCEL: Message = Message::verbatim("cancel");
    pub(super) const TAKE_BACK: Message = Message::verbatim("take back");
    pub(super) const NEW_GAME: Message = Message::verbatim("new game");
    pub(super) const RESIGN: Message = Message::verbatim("resign");
    pub(super) const SWITCH_SIDES: Message = Message::verbatim("switch sides");
}
