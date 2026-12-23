use crate::loading::Epoch;
use kchess_ui::space;
use kchess_ui::text;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_contracts::types::{Puzzle, PuzzleWrongMove};
use kchess_domain::trainer::puzzle_session::Detail;
use kchess_domain::variant::Setup;
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use crate::board::{Arrow, BoardEvent, BoardState, ChessBoard};
use crate::game::puzzle::{OnBoard, PuzzleStatus};
use crate::theme::{Palette, Tint, radii, tint};
use crate::voice::moves::{
    Access, BoardBar, Offer, Said, Turn, VoiceMoves, board_bar, offered_grammar,
};
use crate::widgets;
use kchess_domain::voice::PuzzleCommand;

const WRONG_MOVE_FRAME: Pixels = px(3.);

const REPLY_DELAY: Duration = Duration::from_millis(350);
const SOLUTION_STEP: Duration = Duration::from_millis(650);
const SOLUTION_REPLY: Duration = Duration::from_millis(450);
const FLASH: Duration = Duration::from_millis(900);

pub enum PuzzleBoardEvent {
    Move {
        index: usize,
        correct: bool,
        uci: String,
    },
    Outcome {
        win: bool,
        detail: Detail,
    },
    Done,
    Next,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Feedback {
    None,
    Good,
    Wrong,
}

pub struct PuzzleBoard {
    on_board: Option<OnBoard>,
    board: Entity<ChessBoard>,
    move_box: crate::game::surface::MoveBox,
    material: bool,
    waiting: bool,
    mistakes: u32,
    outcome: Option<bool>,
    revealed: bool,
    hinted: bool,
    last_wrong: Option<String>,
    tried: Vec<PuzzleWrongMove>,
    explainer: Entity<crate::ai::Explainer>,
    hint_used: bool,
    nudged: bool,
    feedback: Feedback,
    flash: bool,
    flipped: bool,
    retry: bool,
    frozen: bool,
    reply_delay: Duration,
    voice: VoiceMoves,
    next: bool,
    seen: Vec<(String, Option<(shakmaty::Square, shakmaty::Square)>)>,
    viewing: Option<usize>,
    generation: Epoch,
    timers: Vec<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PuzzleBoardEvent> for PuzzleBoard {}

fn counts_as_solved(mistakes: u32, revealed: bool, nudged: bool) -> bool {
    mistakes == 0 && !revealed && !nudged
}

impl PuzzleBoard {
    pub fn around(&self) -> Pixels {
        if self.material {
            px(18.) + px(4.) * 2. + px(36.)
        } else {
            widgets::MOVE_BOX_ROW
        }
    }

    pub fn new(material: bool, window: &mut Window, cx: &mut Context<Self>) -> PuzzleBoard {
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let (move_box, typed) = crate::game::surface::MoveBox::new(Self::typed_move, window, cx);
        let voice = crate::voice::handle(cx);
        let subscriptions = vec![
            cx.subscribe(&voice, |this, _, event: &crate::voice::VoiceEvent, cx| {
                this.voice_heard(event, cx)
            }),
            cx.observe(&voice, |_, _, cx| cx.notify()),
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.on_move(uci, cx)
                }
            }),
            typed,
        ];
        PuzzleBoard {
            on_board: None,
            board,
            move_box,
            material,
            waiting: false,
            mistakes: 0,
            outcome: None,
            revealed: false,
            hinted: false,
            last_wrong: None,
            tried: Vec::new(),
            explainer: cx.new(|_| crate::ai::Explainer::default()),
            hint_used: false,
            nudged: false,
            feedback: Feedback::None,
            flash: false,
            flipped: false,
            retry: true,
            frozen: false,
            reply_delay: REPLY_DELAY,
            voice: VoiceMoves::new(crate::voice::VoiceSource::Puzzles, cx),
            next: false,
            generation: Epoch::default(),
            timers: Vec::new(),
            seen: Vec::new(),
            viewing: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn start(&mut self, puzzle: Puzzle, outcome: Option<bool>, cx: &mut Context<Self>) {
        self.generation.invalidate();
        self.timers.clear();
        self.on_board = Some(OnBoard::start(puzzle));
        self.seen.clear();
        self.viewing = None;
        self.waiting = false;
        self.outcome = outcome;
        self.mistakes = u32::from(outcome == Some(false));
        self.revealed = false;
        self.last_wrong = None;
        self.tried.clear();
        self.hinted = false;
        self.hint_used = false;
        self.nudged = false;
        self.feedback = Feedback::None;
        self.flash = false;
        self.move_box.clear_message();
        self.redraw(cx);
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.generation.invalidate();
        self.timers.clear();
        self.on_board = None;
        cx.notify();
    }

    pub fn puzzle(&self) -> Option<&OnBoard> {
        self.on_board.as_ref()
    }

    pub fn status(&self) -> PuzzleStatus {
        match &self.on_board {
            Some(_) if self.revealed => PuzzleStatus::Revealed,
            Some(board) => board.status(),
            None => PuzzleStatus::Playing,
        }
    }

    pub fn outcome(&self) -> Option<bool> {
        self.outcome
    }

    pub fn feedback(&self) -> Feedback {
        self.feedback
    }

    pub fn waiting(&self) -> bool {
        self.waiting
    }

    pub fn hinted(&self) -> bool {
        self.hinted
    }

    pub fn hint_used(&self) -> bool {
        self.hint_used
    }

    pub fn explainer(&self) -> &Entity<crate::ai::Explainer> {
        &self.explainer
    }

    pub fn last_wrong(&self) -> Option<&str> {
        self.last_wrong.as_deref()
    }

    pub fn wrong_moves(&self) -> &[PuzzleWrongMove] {
        &self.tried
    }

    pub fn nudged(&mut self) {
        self.hint_used = true;
        self.nudged = true;
    }

    pub fn was_nudged(&self) -> bool {
        self.nudged
    }

    pub fn playing(&self) -> bool {
        self.on_board.as_ref().is_some_and(OnBoard::playing)
            && !self.waiting
            && !self.revealed
            && !self.frozen
    }

    pub fn move_field_focused(&self, window: &Window, cx: &App) -> bool {
        self.move_box
            .input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
    }

    pub fn over(&self) -> bool {
        self.on_board.is_some() && self.status().is_over()
    }

    pub fn step(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if !self.over() || self.seen.len() < 2 {
            return false;
        }
        let last = self.seen.len() - 1;
        let current = self.viewing.unwrap_or(last);
        let next = match key {
            "left" => current.saturating_sub(1),
            "right" => (current + 1).min(last),
            "up" | "home" => 0,
            "down" | "end" => last,
            _ => return false,
        };
        self.viewing = (next < last).then_some(next);
        self.redraw(cx);
        true
    }

    pub fn shown_fen(&self) -> Option<String> {
        let on_board = self.on_board.as_ref()?;
        Some(match self.viewing.filter(|_| self.over()) {
            Some(index) => self.seen.get(index)?.0.clone(),
            None => on_board.fen().to_string(),
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn viewing(&self) -> Option<usize> {
        self.viewing
    }

    pub fn for_runs(&mut self, reply_delay: Duration) {
        self.retry = false;
        self.reply_delay = reply_delay;
    }

    pub fn take_next(&mut self) {
        self.next = true;
    }

    pub fn set_frozen(&mut self, frozen: bool, cx: &mut Context<Self>) {
        if self.frozen != frozen {
            self.frozen = frozen;
            self.redraw(cx);
        }
    }

    pub fn orientation(&self) -> Color {
        let color = self
            .on_board
            .as_ref()
            .map_or(Color::White, OnBoard::player_color);
        if self.flipped { !color } else { color }
    }

    pub fn flip(&mut self, cx: &mut Context<Self>) {
        self.flipped = !self.flipped;
        self.redraw(cx);
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        let Some(on_board) = &self.on_board else {
            cx.notify();
            return;
        };
        if self
            .seen
            .last()
            .is_none_or(|(fen, _)| fen != on_board.fen())
        {
            self.seen
                .push((on_board.fen().to_string(), on_board.last_move()));
        }
        let (fen, last_move) = match self.viewing.filter(|_| self.over()) {
            Some(index) => self.seen[index].clone(),
            None => (on_board.fen().to_string(), on_board.last_move()),
        };
        let position =
            kchess_domain::rules::setup_start(on_board.variant(), &fen).unwrap_or_default();
        let movable = self.playing().then(|| on_board.player_color());
        let mut state = BoardState::of(&position, self.orientation(), movable, last_move);
        if on_board.playing()
            && let Some((from, to)) = on_board.next_squares()
        {
            if self.revealed {
                state.arrows = vec![Arrow::solution(from, to)];
            } else if self.hinted {
                state.hint = Some(from);
            }
        }
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    fn decide(&mut self, win: bool, cx: &mut Context<Self>) {
        if self.outcome.is_some() {
            return;
        }
        self.outcome = Some(win);
        let detail = Detail {
            revealed: self.revealed,
            hinted: self.hint_used,
            total: self.on_board.as_ref().map_or(0, OnBoard::player_moves) as u32,
        };
        cx.emit(PuzzleBoardEvent::Outcome { win, detail });
    }

    fn on_move(&mut self, uci: &str, cx: &mut Context<Self>) {
        if !self.playing() {
            self.redraw(cx);
            self.board.update(cx, |board, cx| board.undo_move(cx));
            return;
        }
        let Some(board) = &mut self.on_board else {
            return;
        };
        let index = board.index() / 2;
        let (correct, reply) = board.player_move(uci);
        self.last_wrong = (!correct).then(|| uci.to_string());
        let solution_ply = 2 * index as u32;
        if !correct && !self.tried.iter().any(|tried| tried.index == solution_ply) {
            self.tried.push(PuzzleWrongMove {
                index: solution_ply,
                uci: uci.to_string(),
            });
        }
        if !correct {
            self.board.update(cx, |board, cx| board.undo_move(cx));
            self.mistakes += 1;
            self.feedback = Feedback::Wrong;
            self.flash = true;
            self.hinted = false;
            let generation = self.generation.current();
            self.timers
                .push(kchess_ui_app::timer::after(FLASH, cx, move |this, cx| {
                    if this.generation.is_current(generation) {
                        this.flash = false;
                        cx.notify();
                    }
                }));
            cx.emit(PuzzleBoardEvent::Move {
                index,
                correct: false,
                uci: uci.to_string(),
            });
            self.decide(false, cx);
            if !self.retry {
                if let Some(board) = &mut self.on_board {
                    board.state.status = PuzzleStatus::Failed;
                }
                cx.emit(PuzzleBoardEvent::Done);
            }
            self.redraw(cx);
            return;
        }
        self.feedback = Feedback::Good;
        self.hinted = false;
        crate::sound::move_sound(&board.last_san(), crate::sound::By::Player, cx);
        let solved = board.solved();
        cx.emit(PuzzleBoardEvent::Move {
            index,
            correct: true,
            uci: uci.to_string(),
        });
        if solved {
            let clean = counts_as_solved(self.mistakes, self.revealed, self.nudged);
            self.decide(clean, cx);
            crate::sound::play(crate::sound::Sound::GenericNotify, cx);
            cx.emit(PuzzleBoardEvent::Done);
        } else if let Some(reply) = reply {
            self.reply(reply, cx);
        }
        self.redraw(cx);
    }

    fn reply(&mut self, uci: String, cx: &mut Context<Self>) {
        self.waiting = true;
        let delay = self.reply_delay;
        let generation = self.generation.current();
        self.timers
            .push(kchess_ui_app::timer::after(delay, cx, move |this, cx| {
                if !this.generation.is_current(generation) {
                    return;
                }
                if let Some(board) = &mut this.on_board {
                    board.opponent_reply(&uci);
                    crate::sound::move_sound(&board.last_san(), crate::sound::By::Opponent, cx);
                }
                this.waiting = false;
                this.redraw(cx);
            }));
    }

    pub fn hint(&mut self, cx: &mut Context<Self>) {
        if self.status() != PuzzleStatus::Playing {
            return;
        }
        self.hinted = !self.hinted;
        if self.hinted {
            self.hint_used = true;
        }
        self.redraw(cx);
    }

    pub fn show_solution(&mut self, cx: &mut Context<Self>) {
        if self.status() != PuzzleStatus::Playing {
            return;
        }
        self.revealed = true;
        self.decide(false, cx);
        self.redraw(cx);
        let generation = self.generation.current();
        self.timers.push(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SOLUTION_STEP).await;
                let reply = this
                    .update(cx, |this, cx| {
                        if !this.generation.is_current(generation) {
                            return Err(());
                        }
                        let Some(board) = &mut this.on_board else {
                            return Err(());
                        };
                        if !board.playing() {
                            return Err(());
                        }
                        if this.waiting {
                            return Ok(None);
                        }
                        let Some(reply) = board.reveal_next() else {
                            return Err(());
                        };
                        crate::sound::move_sound(&board.last_san(), crate::sound::By::Player, cx);
                        this.redraw(cx);
                        Ok(reply)
                    })
                    .unwrap_or(Err(()));
                let Ok(reply) = reply else { break };
                if let Some(reply) = reply {
                    cx.background_executor().timer(SOLUTION_REPLY).await;
                    this.update(cx, |this, cx| {
                        if !this.generation.is_current(generation) {
                            return;
                        }
                        if let Some(board) = &mut this.on_board {
                            board.opponent_reply(&reply);
                            crate::sound::move_sound(
                                &board.last_san(),
                                crate::sound::By::Opponent,
                                cx,
                            );
                        }
                        this.redraw(cx);
                    })
                    .ok();
                }
            }
            this.update(cx, |this, cx| {
                if this.generation.is_current(generation) {
                    cx.emit(PuzzleBoardEvent::Done);
                    this.redraw(cx);
                }
            })
            .ok();
        }));
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hear(&mut self, text: &str, cx: &mut Context<Self>) {
        let heard = self.voice.control.hear_clearly(text);
        self.voice_heard(&heard, cx);
    }

    #[doc(hidden)]
    pub fn voice_listening(&self) -> bool {
        self.playing() || (self.next && self.over())
    }

    fn voice_offers(&self) -> Vec<Offer> {
        if !self.next {
            return Vec::new();
        }
        let (over, playing) = (self.over(), self.playing());
        vec![
            Offer::new(
                PuzzleCommand::Next,
                over,
                text::board::NEXT_PUZZLE.as_str(),
                text::board::FINISH_THIS_PUZZLE_FIRST.as_str(),
            ),
            Offer::new(
                PuzzleCommand::Hint,
                playing,
                if self.hinted {
                    text::board::HINT_HIDDEN.as_str()
                } else {
                    text::board::HINT_SHOWN.as_str()
                },
                text::board::NO_HINT_NOW.as_str(),
            ),
        ]
    }

    fn voice_grammar(&self) -> Vec<String> {
        offered_grammar(&self.voice_offers())
    }

    fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let index = self.on_board.as_ref().map_or(0, OnBoard::index);
        let context = format!("{}:{index}", self.generation.current());
        let (grammar, listening) = (self.voice_grammar(), self.voice_listening());
        self.voice.sync(&context, None, grammar, listening, cx);
    }

    fn setup(&self) -> Option<Setup> {
        self.on_board.as_ref().map(|board| Setup {
            variant: board.variant(),
            fen: board.fen().to_string(),
        })
    }

    fn voice_heard(&mut self, event: &crate::voice::VoiceEvent, cx: &mut Context<Self>) {
        let setup = self.setup().unwrap_or_else(|| Setup::standard_at(""));
        let (over, playing) = (self.over(), self.playing());
        let turn = Turn {
            taking: playing,
            idle: (self.next && over).then_some(text::board::SAY_NEXT_FOR_THE_NEXT_PUZZLE.as_str()),
            immediate: false,
        };
        let offers = self.voice_offers();
        let Some(said) = self.voice.hear_offered(event, &setup, turn, &offers, cx) else {
            return;
        };
        match said {
            Said::Play(uci) => self.on_move(&uci, cx),
            Said::Command(PuzzleCommand::Hint) => self.hint(cx),
            Said::Command(PuzzleCommand::Next) => cx.emit(PuzzleBoardEvent::Next),
            Said::Command(
                PuzzleCommand::Retry
                | PuzzleCommand::Back
                | PuzzleCommand::ShowMove
                | PuzzleCommand::RestartLine,
            )
            | Said::Nothing => {}
        }
        cx.notify();
    }

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(setup) = self.setup() else { return };
        if !self.playing() {
            return;
        }
        if let Some(uci) = self.move_box.take_at(&setup, window, cx) {
            self.on_move(&uci, cx);
        }
    }
}

impl Render for PuzzleBoard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let fen = self
            .on_board
            .as_ref()
            .map(|board| board.fen().to_string())
            .unwrap_or_default();
        let set = crate::settings::frontend(cx).piece_set.clone();
        let orientation = self.orientation();
        let entry = widgets::move_entry(&self.move_box.input, true, &palette);
        let (listening, grammar) = (self.voice_listening(), self.voice_grammar());
        let (voice, voice_line) = board_bar(
            &self.voice,
            cx.entity().downgrade(),
            Access {
                write: |this: &mut Self| &mut this.voice,
                play: |this: &mut Self, uci, _, cx| this.on_move(uci, cx),
            },
            BoardBar {
                id: "puzzle-voice",
                hint: if self.next {
                    text::board::SAY_E_FOUR_HINT_OR_NEXT.as_str()
                } else {
                    text::board::SAY_E_FOUR_OR_KNIGHT_F.as_str()
                },
                active: listening,
                listening,
                grammar,
            },
            cx,
        );
        let board = div()
            .rounded(radii::BOARD + WRONG_MOVE_FRAME)
            .border_3()
            .border_color(if self.flash {
                tint(palette.loss, Tint::Heavy)
            } else {
                gpui_kit::transparent_black()
            })
            .m(-WRONG_MOVE_FRAME)
            .child(crate::board::resizable(&self.board));
        let [top_pocket, bottom_pocket] =
            [!orientation, orientation].map(|color| crate::board::pocket(&self.board, color, cx));
        let board = v_flex()
            .gap(space::XS)
            .children(top_pocket)
            .child(board)
            .children(bottom_pocket);
        let material = |white: bool| widgets::material(&fen, white, &set, &palette);
        let column = if self.material {
            v_flex()
                .gap(space::XS)
                .child(
                    h_flex()
                        .h(px(18.))
                        .children(material(orientation == Color::Black)),
                )
                .child(board)
                .child(
                    h_flex()
                        .h(px(36.))
                        .gap(space::M)
                        .children(material(orientation == Color::White))
                        .child(widgets::move_row(entry, voice)),
                )
        } else {
            v_flex()
                .gap(widgets::STACK_GAP)
                .child(board)
                .child(widgets::input_row(entry, voice))
        };
        column
            .id("puzzle-column")
            .test_support()
            .w_full()
            .children(voice_line)
            .children(self.move_box.message(&palette))
    }
}
