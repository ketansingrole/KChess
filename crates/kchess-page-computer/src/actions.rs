use super::page::level_choices;
use super::*;
use kchess_ui::text;

impl ComputerPage {
    pub(crate) fn select_level(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let row = self.levels.iter().position(|id| *id == self.game.level());
        self.level.update(cx, |state, cx| {
            state.set_selected_index(row.map(IndexPath::new), window, cx)
        });
    }

    pub(crate) fn open_options(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = Current {
            setup: self.game.setup().clone(),
            clock: self.game.clock(),
            color: self.user_color(),
            level: self.game.level(),
            opponent: self.game.opponent(),
        };
        let page = cx.entity().downgrade();
        let levels = level_choices(cx);
        let options = cx.new(|cx| {
            GameOptions::new(
                current,
                levels,
                move |chosen, window, cx| {
                    page.update(cx, |page, cx| page.start_chosen(chosen, window, cx))
                        .ok();
                },
                window,
                cx,
            )
        });
        options::open(options, window, cx);
    }

    #[doc(hidden)]
    pub fn start_from(
        &mut self,
        setup: Setup,
        color: Color,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        SessionSaver::when_read(
            self,
            move |this, window, cx| {
                let chosen = Chosen {
                    setup,
                    clock: this.game.clock(),
                    color,
                    level: this.game.level(),
                    opponent: Opponent::Engine,
                };
                this.start_chosen(chosen, window, cx);
            },
            window,
            cx,
        );
    }

    pub(crate) fn play_level(
        &mut self,
        level: EngineLevel,
        color: ColorChoice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let color = match kchess_games::draw_color(color) {
            Ok(color) => color,
            Err(cause) => return self.log_warn(&cause),
        };
        SessionSaver::when_read(
            self,
            move |this, window, cx| {
                let chosen = Chosen {
                    setup: Setup::standard(),
                    clock: this.game.clock(),
                    color,
                    level,
                    opponent: Opponent::Engine,
                };
                this.start_chosen(chosen, window, cx);
            },
            window,
            cx,
        );
    }

    fn start_chosen(&mut self, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        if self.in_progress() {
            self.pending = Some(chosen);
            self.ask_now(Question::Options, window, cx);
        } else {
            self.begin(chosen, window, cx);
        }
    }

    fn begin(&mut self, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        self.game.set_level(chosen.level);
        self.game.set_opponent(chosen.opponent);
        self.turns.new_game();
        self.game.set_color(chosen.color);
        self.flipped = false;
        self.reset_archive(cx);
        let host = self.host();
        let setup = chosen.setup;
        let effects = self.game.start(Some(setup), Some(chosen.clock), &host);
        self.perform(effects, cx);
        self.select_level(window, cx);
        self.changed(cx);
        self.check_engine(cx);
    }

    pub(crate) fn can_review(&self) -> bool {
        self.game.result().is_some() && !self.moves().is_empty()
    }

    pub(crate) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::TakeBack if self.can_takeback() => self.takeback(cx),
            Action::TakeBack => {}
            Action::Redo if self.game.can_redo() => self.redo(cx),
            Action::Redo => {}
            Action::Resign if self.in_progress() => self.ask(Question::Resign, window, cx),
            Action::Resign => {}
            Action::NewGame => self.ask(Question::NewGame, window, cx),
            Action::SwitchSides => self.ask(Question::SwitchSides, window, cx),
            Action::Flip => self.flip(cx),
            Action::CopyPgn => crate::export::copy_pgn(&self.game_export(), window, cx),
            Action::Review if self.can_review() => self.review_game(window, cx),
            Action::Review => {}
        }
    }

    fn new_game(&mut self, cx: &mut Context<Self>) {
        self.reset_archive(cx);
        self.turns.new_game();
        let host = self.host();
        let effects = self.game.start(None, None, &host);
        self.perform(effects, cx);
        self.changed(cx);
        self.computer_turn(cx);
    }

    pub(crate) fn takeback(&mut self, cx: &mut Context<Self>) {
        let host = self.host();
        let effects = self.game.takeback(&host);
        self.perform(Ok(effects), cx);
        self.changed(cx);
    }

    fn redo(&mut self, cx: &mut Context<Self>) {
        let host = self.host();
        let effects = self.game.redo(&host);
        self.perform(Ok(effects), cx);
        self.changed(cx);
    }

    fn resign(&mut self, cx: &mut Context<Self>) {
        let effects = self.game.resign();
        self.perform(Ok(effects), cx);
        self.changed(cx);
    }

    pub(crate) fn switch_sides(&mut self, cx: &mut Context<Self>) {
        let other = !self.user_color();
        self.game.set_color(other);
        self.flipped = false;
        self.new_game(cx);
    }

    fn flip(&mut self, cx: &mut Context<Self>) {
        self.flipped = !self.flipped;
        self.after_change(cx);
    }

    pub(crate) fn ask(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let needed = match question {
            Question::NewGame | Question::Options => self.in_progress(),
            Question::Resign => true,
            Question::SwitchSides => !self.moves().is_empty(),
        };
        if !needed {
            return self.answer(question, window, cx);
        }
        self.ask_now(question, window, cx);
    }

    fn ask_now(&mut self, question: Question, window: &mut Window, cx: &mut Context<Self>) {
        let other = if self.user_color() == Color::White {
            text::SIDE_WHITE
        } else {
            text::SIDE_BLACK
        };
        let (title, description, label): (SharedString, SharedString, SharedString) = match question
        {
            Question::NewGame => (
                text::computer::START_A_NEW_GAME.into(),
                text::computer::YOUR_CURRENT_GAME_IS_STILL_IN.into(),
                text::computer::NEW_GAME.into(),
            ),
            Question::Options => (
                text::computer::START_A_NEW_GAME.into(),
                text::computer::YOUR_COMPUTER_GAME_IS_STILL_IN.into(),
                text::computer::NEW_GAME.into(),
            ),
            Question::Resign => (
                text::computer::RESIGN_THIS_GAME.into(),
                text::computer::STOCKFISH_WINS_THE_GAME_STAYS_ON.into(),
                text::computer::RESIGN.into(),
            ),
            Question::SwitchSides => (
                if other == text::SIDE_WHITE {
                    text::computer::PLAY_AS_BLACK
                } else {
                    text::computer::PLAY_AS_WHITE
                }
                .into(),
                if self.in_progress() {
                    text::computer::YOUR_CURRENT_GAME_IS_STILL_IN_2.into()
                } else {
                    text::computer::SWITCHING_SIDES_STARTS_A_NEW_GAME.into()
                },
                text::computer::NEW_GAME.into(),
            ),
        };
        let page = cx.entity().downgrade();
        let cancelled = page.clone();
        crate::widgets::ask(
            window,
            cx,
            crate::widgets::Question {
                title,
                description,
                ok: label,
                variant: gpui_kit::component::button::ButtonVariant::Primary,
                cancel: text::CANCEL.into(),
            },
            move |window, cx| {
                page.update(cx, |page, cx| {
                    page.asked = None;
                    page.answer(question, window, cx)
                })
                .ok();
            },
            move |_, cx| {
                cancelled
                    .update(cx, |page, cx| {
                        page.asked = None;
                        cx.notify();
                    })
                    .ok();
            },
        );
        self.asked = Some(question);
        self.sync_voice(cx);
    }

    pub(crate) fn answer(
        &mut self,
        question: Question,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match question {
            Question::NewGame => self.new_game(cx),
            Question::Resign => self.resign(cx),
            Question::SwitchSides => self.switch_sides(cx),
            Question::Options => {
                if let Some(chosen) = self.pending.take() {
                    self.begin(chosen, window, cx);
                }
            }
        }
    }
}

impl kchess_ui_nav::page::PageAction for Action {
    fn info(&self) -> kchess_ui_nav::page::ActionInfo {
        use kchess_ui_nav::page::{ActionInfo, ActionRole};
        match self {
            Action::TakeBack => ActionInfo::new(
                "computer:takeback",
                text::computer::TAKE_BACK,
                "undo-2",
                "undo",
            ),
            Action::Redo => ActionInfo::new(
                "computer:redo",
                text::computer::REDO_MOVES,
                "redo-2",
                "again forward",
            ),
            Action::Resign => {
                ActionInfo::new("computer:resign", text::computer::RESIGN, "flag", "give up")
            }
            Action::NewGame => ActionInfo::new(
                "computer:new-game",
                text::computer::NEW_GAME,
                "rotate-ccw",
                "restart",
            )
            .role(ActionRole::New),
            Action::SwitchSides => ActionInfo::new(
                "computer:switch-sides",
                text::computer::SWITCH_SIDES,
                "repeat",
                "colour color",
            ),
            Action::Flip => ActionInfo::flip("computer:flip"),
            Action::CopyPgn => ActionInfo::new(
                "computer:copy-pgn",
                text::computer::COPY_PGN,
                "copy",
                "game moves clipboard",
            )
            .role(ActionRole::Copy),
            Action::Review => ActionInfo::new(
                "computer:review",
                text::computer::REVIEW_GAME,
                "microscope",
                "analyse analysis",
            ),
        }
    }
}
