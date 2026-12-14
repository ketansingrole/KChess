use super::*;
use kchess_ui::text;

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

    pub(super) fn voice_heard(
        &mut self,
        event: &kchess_ui_board::voice::VoiceEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use kchess_ui::text::computer::{
            CANCELLED, DONE, EXPECTED_CONFIRM_OR_CANCEL, RESIGN_THIS_GAME_SAY_CONFIRM_OR,
            SAY_CONFIRM_OR_CANCEL, START_A_NEW_GAME_SAY_CONFIRM,
            SWITCH_SIDES_AND_RESTART_SAY_CONFIRM, TOOK_BACK_YOUR_LAST_MOVE,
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
                use kchess_domain::voice::GameCommand;
                let (said, question, feedback) = match kchess_domain::voice::game_command(text)? {
                    GameCommand::Takeback => {
                        run = Some(Box::new(|this, _, cx| {
                            if this.can_takeback() {
                                this.takeback(cx);
                            }
                        }));
                        (said::TAKE_BACK, None, TOOK_BACK_YOUR_LAST_MOVE)
                    }
                    GameCommand::NewGame => (
                        said::NEW_GAME,
                        Some(Question::NewGame),
                        START_A_NEW_GAME_SAY_CONFIRM,
                    ),
                    GameCommand::Resign => (
                        said::RESIGN,
                        Some(Question::Resign),
                        RESIGN_THIS_GAME_SAY_CONFIRM_OR,
                    ),
                    GameCommand::Flip => (
                        said::SWITCH_SIDES,
                        Some(Question::SwitchSides),
                        SWITCH_SIDES_AND_RESTART_SAY_CONFIRM,
                    ),
                };
                if let Some(question) = question {
                    run = Some(Box::new(move |this, window, cx| {
                        this.ask(question, window, cx)
                    }));
                }
                Some(reply(said, feedback))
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
