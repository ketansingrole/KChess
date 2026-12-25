use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{RunKind, RunSummary};
use kchess_domain::training::lessons::{self, Goal, Reason, Status};
use kchess_ui::direction::h_flex;
use kchess_ui_app::runs::Records;
use shakmaty::Color;

use super::courses::{Chapter, Course, Step, TrainerEvent, finished};
use super::endgame_board::{
    Play, PlaysOut, Shown, board_column, engine_error, engine_missing, flip_button, hint_button,
    last_move, takeback_button, taken_back, voice_bar,
};
use super::engine_move::{EngineMove, HasEngine};
use super::run::{self, TrainingItem};
use crate::board::{Arrow, BoardState, Circle};
use crate::sound::By;
use crate::theme::{Palette, radii};
use crate::voice::moves::{Offer, Said, Turn, VoiceMoves, offered_grammar};
use crate::widgets::{self, Tone};
use kchess_domain::training::endgames::san_from;
use kchess_domain::voice::PuzzleCommand;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{LAYOUT_GAP, PANEL_MAX, PANEL_MIN};

const CHAPTERS_WIDTH: Pixels = px(250.);
const REPLY_DELAY: Duration = Duration::from_millis(450);

fn reason_title(reason: Reason) -> kchess_ui::text::Message {
    match reason {
        Reason::Read => kchess_ui::text::Message::verbatim(""),
        Reason::LineDone => text::practice::WELL_DONE,
        Reason::Visited => text::practice::EVERY_SQUARE_REACHED,
        Reason::Checkmate => text::practice::CHECKMATE,
        Reason::Mated => text::practice::YOU_WERE_CHECKMATED,
        Reason::Stalemate => text::practice::STALEMATE,
        Reason::Insufficient => text::practice::INSUFFICIENT_MATERIAL,
        Reason::Repetition => text::practice::THREEFOLD_REPETITION,
        Reason::FiftyMoves => text::practice::FIFTY_MOVE_RULE,
        Reason::Promoted => text::practice::PROMOTED_THE_REST_IS_TECHNIQUE,
        Reason::BareKing => text::practice::ONLY_A_BARE_KING_IS_LEFT,
        Reason::Reached => text::practice::KEY_SQUARE_REACHED,
        Reason::Confined => text::practice::THE_KING_IS_BOXED_IN,
        Reason::Held => text::practice::DRAW_HELD,
        Reason::OutOfMoves => text::practice::OUT_OF_MOVES,
        Reason::MaterialLost => text::practice::MATERIAL_LOST,
        Reason::Lost => text::practice::THE_POSITION_SLIPPED_AWAY,
    }
}

fn outcome(status: &Status) -> String {
    let Some(reason) = status.reason.filter(|_| status.over) else {
        return String::new();
    };
    let held = status.success == Some(true);
    match reason {
        Reason::Stalemate if held => text::practice::DRAW_HELD_BY_STALEMATE,
        Reason::Insufficient if held => text::practice::DRAW_HELD_BY_INSUFFICIENT_MATERIAL,
        Reason::Repetition if held => text::practice::DRAW_HELD_BY_THREEFOLD_REPETITION,
        Reason::FiftyMoves if held => text::practice::DRAW_HELD_BY_THE_FIFTY_MOVE_RULE,
        _ => reason_title(reason),
    }
    .to_string()
}

fn goal(task: &lessons::Task, side: &str) -> String {
    let moves = |within: u32| text::practice::moves_count(text::Count::of(f64::from(within)));
    match task {
        lessons::Task::Read => String::new(),
        lessons::Task::Line { .. } => text::practice::find_the_best_move_for(side),
        lessons::Task::Mate { within: 1 } => text::practice::CHECKMATE_IN_ONE_MOVE.into(),
        lessons::Task::Mate { within } => text::practice::checkmate_in_moves(within),
        lessons::Task::Visit { within, .. } => {
            text::practice::land_on_every_marked_square_within(moves(*within))
        }
        lessons::Task::Play { goal, within, .. } => {
            let moves = moves(*within);
            match goal {
                Goal::Mate => text::practice::checkmate_the_engine_within(&moves),
                Goal::Win => text::practice::win_against_the_engine_within(&moves),
                Goal::Draw => text::practice::hold_the_draw_for(&moves),
                Goal::Reach => text::practice::bring_your_king_to_a_marked(&moves),
                Goal::Confine => text::practice::box_the_king_into_the_marked(&moves),
            }
        }
    }
}

fn unreadable() -> Status {
    Status {
        over: false,
        success: None,
        reason: None,
        player: "",
        turn: "",
        fen: String::new(),
        check: false,
        played: 0,
        limit: None,
        reply: None,
        engine: false,
        targets: Vec::new(),
    }
}

fn warn(cause: &str) {
    crate::log::write(Level::Warn, "lesson", cause);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LessonAction {
    Back,
    Hint,
    TakeBack,
    Flip,
    Retry,
    Previous,
    Next,
    NextChapter,
}

pub struct Lesson {
    list_scroll: widgets::NestedScroll,
    course: Course,
    records: Records,
    chapter: usize,
    step: usize,
    moves: Vec<String>,
    hint: Option<String>,
    wrong: bool,
    flipped: bool,
    saved: Option<String>,
    reply: Option<Task<()>>,
    engine: EngineMove,
    play: Play,
}

impl EventEmitter<TrainerEvent> for Lesson {}

impl HasEngine for Lesson {
    fn engine(&mut self) -> &mut EngineMove {
        &mut self.engine
    }
}

impl PlaysOut for Lesson {
    fn voice_moves(&mut self) -> &mut VoiceMoves {
        &mut self.play.voice
    }

    fn on_move(&mut self, uci: &str, cx: &mut Context<Self>) {
        if !self.your_turn() {
            self.redraw(cx);
            return;
        }
        self.hint = None;
        let step = self.step();
        let played = match lessons::try_move(&step.fen, &step.task, &self.moves, uci) {
            Ok(verdict) => verdict.uci.filter(|_| verdict.accepted),
            Err(cause) => {
                warn(&cause.message());
                None
            }
        };
        match played {
            Some(played) => {
                self.wrong = false;
                self.play(played, By::Player, cx);
            }
            _ => {
                self.wrong = true;
                self.redraw(cx);
                self.play.board.update(cx, |board, cx| board.undo_move(cx));
            }
        }
    }

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let setup = self.setup();
        if let Some(uci) = self.play.move_box.take_at(&setup, window, cx) {
            self.on_move(&uci, cx);
        }
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.sync_voice(cx);
        let status = self.status();
        let before = last_move(&self.moves, |earlier| self.status_after(earlier).fen);
        let shown = Shown {
            fen: &status.fen,
            last: before.as_ref().map(|(fen, last)| (fen.as_str(), *last)),
            player: self.player(),
            flipped: self.flipped,
            your_turn: self.your_turn(),
            hint: self.hint.as_deref(),
            reveal: status.over || !self.playable(),
        };
        let marks = |state: &mut BoardState| {
            for target in &status.targets {
                if let Ok(square) = target.parse() {
                    state.circles.push(Circle::green(square));
                }
            }
            for shape in &self.step().shapes {
                let Ok(orig) = shape.orig.parse() else {
                    continue;
                };
                match shape.dest.as_deref().map(str::parse) {
                    Some(Ok(dest)) => state.arrows.push(Arrow::brush(&shape.brush, orig, dest)),
                    _ => state.circles.push(Circle::brush(&shape.brush, orig)),
                }
            }
        };
        let Some(state) = shown.state(marks, cx) else {
            return;
        };
        self.play
            .board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    fn voice_heard(&mut self, event: &crate::voice::VoiceEvent, cx: &mut Context<Self>) {
        let setup = self.setup();
        let idle = if !self.playable() {
            Some(text::practice::SAY_NEXT_FOR_THE_NEXT_STEP)
        } else if self.status().over {
            Some(text::practice::SAY_NEXT_OR_RETRY)
        } else {
            None
        };
        let turn = Turn {
            taking: self.your_turn(),
            idle: idle.map(kchess_ui::text::Message::as_str),
            immediate: false,
        };
        let offers = self.voice_offers();
        let Some(said) = self
            .play
            .voice
            .hear_offered(event, &setup, turn, &offers, cx)
        else {
            return;
        };
        match said {
            Said::Play(uci) => self.on_move(&uci, cx),
            Said::Command(PuzzleCommand::Next) => self.next(cx),
            Said::Command(PuzzleCommand::Retry) => self.act(LessonAction::Retry, cx),
            Said::Command(PuzzleCommand::Hint) => self.act(LessonAction::Hint, cx),
            Said::Command(PuzzleCommand::Back) => self.act(LessonAction::Previous, cx),
            Said::Command(PuzzleCommand::ShowMove | PuzzleCommand::RestartLine) | Said::Nothing => {
            }
        }
        cx.notify();
    }
}

impl Lesson {
    pub(crate) fn new(
        course: Course,
        summary: Option<RunSummary>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Lesson {
        let play = Play::new(window, cx);
        let first_unfinished = course
            .chapters
            .iter()
            .position(|chapter| !finished(summary.as_ref(), &chapter.id))
            .unwrap_or(0);
        let mut lesson = Lesson {
            list_scroll: widgets::NestedScroll::new(),
            course,
            records: Records::new(summary),
            chapter: first_unfinished,
            step: 0,
            moves: Vec::new(),
            hint: None,
            wrong: false,
            flipped: false,
            saved: None,
            reply: None,
            engine: EngineMove::default(),
            play,
        };
        EngineMove::check(cx);
        lesson.moved(cx);
        lesson
    }

    pub(crate) fn course_id(&self) -> &str {
        &self.course.id
    }

    fn chapter(&self) -> &Chapter {
        &self.course.chapters[self.chapter]
    }

    fn step(&self) -> &Step {
        &self.chapter().steps[self.step]
    }

    fn last_step(&self) -> bool {
        self.step + 1 == self.chapter().steps.len()
    }

    fn status_after(&self, moves: &[String]) -> Status {
        let step = self.step();
        lessons::status(&step.fen, &step.task, moves).unwrap_or_else(|cause| {
            warn(&cause.message());
            unreadable()
        })
    }

    fn status(&self) -> Status {
        self.status_after(&self.moves)
    }

    fn playable(&self) -> bool {
        self.step().task != lessons::Task::Read
    }

    fn setup(&self) -> kchess_domain::variant::Setup {
        kchess_domain::variant::Setup::standard_at(self.status().fen)
    }

    fn your_turn(&self) -> bool {
        let status = self.status();
        self.playable() && !status.over && status.turn == status.player
    }

    fn player(&self) -> Color {
        let steps = &self.chapter().steps;
        let played = if matches!(self.step().task, lessons::Task::Read) {
            let (before, after) = steps.split_at(self.step);
            after
                .iter()
                .chain(before.iter().rev())
                .find(|step| !matches!(step.task, lessons::Task::Read))
        } else {
            None
        };
        let status = match played {
            Some(step) => lessons::status(&step.fen, &step.task, &[] as &[String]).ok(),
            None => Some(self.status()),
        };
        status
            .and_then(|status| kchess_domain::color::from_name(status.player))
            .unwrap_or(Color::White)
    }

    pub(crate) fn next_on_return(&self) -> Option<LessonAction> {
        let status = self.status();
        let passed = !self.playable() || (status.over && status.success == Some(true));
        let actions = self.actions();
        [LessonAction::Next, LessonAction::NextChapter]
            .into_iter()
            .find(|next| passed && actions.contains(next))
    }

    pub(crate) fn actions(&self) -> Vec<LessonAction> {
        let thinking = self.engine.thinking;
        let mut actions = vec![LessonAction::Back];
        if self.playable() {
            if self.your_turn() && !thinking {
                actions.push(LessonAction::Hint);
            }
            if matches!(self.step().task, lessons::Task::Play { .. })
                && !self.moves.is_empty()
                && !thinking
            {
                actions.push(LessonAction::TakeBack);
            }
            actions.push(LessonAction::Flip);
            if !self.moves.is_empty() {
                actions.push(LessonAction::Retry);
            }
        }
        if self.step > 0 {
            actions.push(LessonAction::Previous);
        }
        if !self.last_step() {
            actions.push(LessonAction::Next);
        } else if self.chapter + 1 < self.course.chapters.len() {
            actions.push(LessonAction::NextChapter);
        }
        actions
    }

    pub(crate) fn act(&mut self, action: LessonAction, cx: &mut Context<Self>) {
        if !self.actions().contains(&action) {
            return;
        }
        match action {
            LessonAction::Back => self.back(cx),
            LessonAction::Hint => self.show_hint(cx),
            LessonAction::TakeBack => self.takeback(cx),
            LessonAction::Flip => self.flip(cx),
            LessonAction::Retry => self.open_step(self.step, self.chapter, cx),
            LessonAction::Previous => self.open_step(self.step - 1, self.chapter, cx),
            LessonAction::Next | LessonAction::NextChapter => self.next(cx),
        }
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        self.engine.cancel(cx);
        self.reply = None;
        cx.emit(TrainerEvent::Back);
    }

    fn flip(&mut self, cx: &mut Context<Self>) {
        self.flipped = !self.flipped;
        self.redraw(cx);
    }

    fn open_step(&mut self, index: usize, chapter: usize, cx: &mut Context<Self>) {
        self.engine.cancel(cx);
        self.reply = None;
        if chapter != self.chapter {
            self.saved = None;
        }
        self.chapter = chapter;
        self.step = index;
        self.moves.clear();
        self.hint = None;
        self.wrong = false;
        self.flipped = false;
        self.moved(cx);
    }

    fn next(&mut self, cx: &mut Context<Self>) {
        if !self.last_step() {
            return self.open_step(self.step + 1, self.chapter, cx);
        }
        if self.chapter + 1 < self.course.chapters.len() {
            self.open_step(0, self.chapter + 1, cx);
        }
    }

    fn play(&mut self, uci: String, by: By, cx: &mut Context<Self>) {
        self.moves.push(uci);
        let sans = san_from(&self.step().fen, &self.moves);
        crate::sound::move_sound(sans.last().map_or("", String::as_str), by, cx);
        self.moved(cx);
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        self.respond(cx);
        self.save(cx);
        self.redraw(cx);
    }

    fn voice_listening(&self) -> bool {
        self.your_turn() || self.status().over || !self.playable()
    }

    fn voice_offers(&self) -> Vec<Offer> {
        let actions = self.actions();
        let has = |action| actions.contains(&action);
        let mut offers = vec![Offer::new(
            PuzzleCommand::Next,
            has(LessonAction::Next) || has(LessonAction::NextChapter),
            if self.last_step() {
                text::practice::NEXT_CHAPTER.as_str()
            } else {
                text::practice::NEXT_STEP.as_str()
            },
            text::practice::THIS_IS_THE_LAST_STEP.as_str(),
        )];
        if self.playable() {
            offers.extend([
                Offer::new(
                    PuzzleCommand::Retry,
                    has(LessonAction::Retry),
                    text::practice::STEP_RESTARTED.as_str(),
                    text::practice::NOTHING_TO_RETRY_YET.as_str(),
                ),
                Offer::new(
                    PuzzleCommand::Hint,
                    has(LessonAction::Hint),
                    text::practice::HINT_SHOWN.as_str(),
                    text::practice::NO_HINT_NOW.as_str(),
                ),
            ]);
        }
        offers.push(Offer::new(
            PuzzleCommand::Back,
            has(LessonAction::Previous),
            text::practice::PREVIOUS_STEP.as_str(),
            text::practice::THIS_IS_THE_FIRST_STEP.as_str(),
        ));
        offers
    }

    fn sync_voice(&mut self, cx: &mut Context<Self>) {
        let context = format!("{}:{}:{}", self.chapter, self.step, self.moves.len());
        let line = san_from(&self.step().fen, &self.moves);
        let (grammar, listening) = (
            offered_grammar(&self.voice_offers()),
            self.voice_listening(),
        );
        self.play
            .voice
            .sync(&context, Some(line), grammar, listening, cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hear(&mut self, text: &str, cx: &mut Context<Self>) {
        let heard = self.play.voice.control.hear_clearly(text);
        self.voice_heard(&heard, cx);
    }

    fn respond(&mut self, cx: &mut Context<Self>) {
        let status = self.status();
        if status.over
            || status.turn == status.player
            || !self.playable()
            || self.engine.thinking
            || self.reply.is_some()
        {
            return;
        }
        if let Some(reply) = status.reply {
            let at = self.moves.len();
            self.reply = Some(kchess_ui_app::timer::after(
                REPLY_DELAY,
                cx,
                move |this, cx| {
                    this.reply = None;
                    if this.moves.len() == at {
                        this.play(reply, By::Opponent, cx);
                    }
                },
            ));
            return;
        }
        if !status.engine {
            return;
        }
        let (fen, moves) = (self.step().fen.clone(), self.moves.clone());
        EngineMove::ask(
            self,
            &fen,
            &moves,
            350,
            true,
            |this, reply, cx| this.play(reply, By::Opponent, cx),
            cx,
        );
    }

    fn show_hint(&mut self, cx: &mut Context<Self>) {
        if !self.your_turn() || self.engine.thinking {
            return;
        }
        let step = self.step();
        let known = lessons::hint(&step.fen, &step.task, &self.moves).unwrap_or_else(|cause| {
            warn(&cause.message());
            None
        });
        if let Some(known) = known {
            self.hint = Some(known);
            self.redraw(cx);
            return;
        }
        if matches!(step.task, lessons::Task::Visit { .. }) {
            return;
        }
        let (fen, moves) = (step.fen.clone(), self.moves.clone());
        EngineMove::ask(
            self,
            &fen,
            &moves,
            600,
            false,
            |this, best, cx| {
                if this.your_turn() {
                    this.hint = Some(best);
                    this.redraw(cx);
                }
            },
            cx,
        );
    }

    fn takeback(&mut self, cx: &mut Context<Self>) {
        if self.engine.thinking {
            return;
        }
        self.engine.cancel(cx);
        self.reply = None;
        self.hint = None;
        self.wrong = false;
        let player = self.status().player;
        self.moves = taken_back(&self.moves, |kept| self.status_after(kept).turn == player);
        self.moved(cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let status = self.status();
        if !status.over || status.success != Some(true) || !self.last_step() {
            return;
        }
        let id = self.chapter().id.clone();
        if self.saved.as_ref() == Some(&id) {
            return;
        }
        self.saved = Some(id.clone());
        let run = run::input(
            RunKind::Lesson,
            id,
            1.,
            [
                ("course", self.course.id.as_str().into()),
                ("steps", self.chapter().steps.len().into()),
            ],
        );
        self.records.save(
            run,
            "lesson",
            |this: &mut Self| &mut this.records,
            |this, saved, cx| match saved {
                Ok(saved) => cx.emit(TrainerEvent::Saved(saved.summary)),
                Err(_) => this.saved = None,
            },
            cx,
        );
    }

    fn render_chapters(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let page = cx.entity().downgrade();
        let items = self
            .course
            .chapters
            .iter()
            .map(|chapter| TrainingItem {
                id: chapter.id.clone(),
                title: chapter.title.clone(),
                done: finished(self.records.summary(), &chapter.id),
                aside: None,
            })
            .collect();
        v_flex()
            .gap(space::S)
            .p(space::M)
            .border_1()
            .border_color(palette.border)
            .rounded(radii::BOX)
            .bg(palette.elevated)
            .child(
                h_flex()
                    .gap(space::XS)
                    .min_w_0()
                    .child(
                        Button::new("lesson-back")
                            .ghost()
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .icon(icon("layout-grid"))
                            .accessibility_label(text::practice::ALL_COURSES)
                            .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
                    )
                    .child(widgets::heading(self.course.title.clone(), palette).truncate()),
            )
            .child(run::training_list(
                vec![(None, items)],
                &self.chapter().id,
                move |id, _, cx| {
                    page.update(cx, |page, cx| {
                        if let Some(index) = page
                            .course
                            .chapters
                            .iter()
                            .position(|chapter| chapter.id == id)
                        {
                            page.open_step(0, index, cx);
                        }
                    })
                    .ok();
                },
                palette,
            ))
    }

    fn lesson_banner(&self, status: &Status) -> widgets::StatusBanner {
        let over = status.over;
        let success = status.success == Some(true);
        let thinking = self.engine.thinking;
        let your_turn = self.your_turn();
        let missing = self.engine.ready == Some(false);
        let side = if self.player() == Color::White {
            text::SIDE_WHITE
        } else {
            text::SIDE_BLACK
        };
        let other = if side == text::SIDE_WHITE {
            text::SIDE_BLACK
        } else {
            text::SIDE_WHITE
        };
        let step = self.step();
        let mut busy = false;
        let (tone, glyph, title, detail) = if over {
            (
                if success { Tone::Win } else { Tone::Loss },
                if success {
                    icon("trophy")
                } else {
                    icon("flag")
                },
                outcome(status),
                None,
            )
        } else if status.engine && missing {
            engine_missing(text::practice::TO_PLAY_THIS_OUT.as_str())
        } else if your_turn {
            (
                if self.wrong { Tone::Alert } else { Tone::Plain },
                if self.wrong {
                    icon("x")
                } else {
                    icon("mouse-pointer-click")
                },
                if self.wrong && matches!(step.task, lessons::Task::Visit { .. }) {
                    text::practice::THAT_MOVE_GIVES_CHECK_TRY_ANOTHER.to_string()
                } else if self.wrong {
                    text::practice::NOT_THE_MOVE_TRY_AGAIN.to_string()
                } else {
                    text::practice::YOUR_TURN.to_string()
                },
                Some(goal(&step.task, side.as_str())),
            )
        } else {
            busy = thinking;
            (
                Tone::Plain,
                icon("mouse-pointer-click"),
                if thinking {
                    text::practice::STOCKFISH_IS_THINKING.to_string()
                } else {
                    text::practice::to_move(other)
                },
                None,
            )
        };
        widgets::StatusBanner::new(tone, glyph, title.into())
            .busy(busy)
            .announce()
            .when_some(detail.map(SharedString::from), |banner, value| {
                banner.detail(value)
            })
            .when(status.engine && missing && !status.over, |banner| {
                banner.extra(kchess_ui_nav::engine_setup::actions("engine-setup", None))
            })
    }

    fn render_lesson_actions(&self, status: &Status, cx: &Context<Self>) -> Div {
        let over = status.over;
        let success = status.success == Some(true);
        let thinking = self.engine.thinking;
        let your_turn = self.your_turn();
        let playable = self.playable();
        let step = self.step();
        let chapters = self.course.chapters.len();
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .when(playable, |actions| {
                actions
                    .child(
                        hint_button("lesson-hint", your_turn && !thinking)
                            .on_click(cx.listener(|this, _, _, cx| this.show_hint(cx))),
                    )
                    .when(matches!(step.task, lessons::Task::Play { .. }), |actions| {
                        actions.child(
                            takeback_button("lesson-takeback", !self.moves.is_empty() && !thinking)
                                .on_click(cx.listener(|this, _, _, cx| this.takeback(cx))),
                        )
                    })
                    .child(
                        flip_button("lesson-flip")
                            .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
                    )
                    .child(
                        widgets::try_again("lesson-retry")
                            .when(!(over && !success), |button| button.outline())
                            .disabled(self.moves.is_empty())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_step(this.step, this.chapter, cx)
                            })),
                    )
            })
            .when(self.step > 0, |actions| {
                actions.child(
                    Button::new("lesson-previous")
                        .outline()
                        .icon(icon("chevron-left"))
                        .accessibility_label(text::practice::PREVIOUS_STEP)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_step(this.step - 1, this.chapter, cx)
                        })),
                )
            })
            .when(
                !self.last_step() || self.chapter + 1 < chapters,
                |actions| {
                    actions.child(
                        widgets::trailing_icon(
                            Button::new("lesson-next")
                                .when(over && success, |button| button.primary())
                                .when(!(over && success), |button| button.outline()),
                            if self.last_step() {
                                text::practice::NEXT_CHAPTER
                            } else {
                                text::practice::NEXT
                            },
                            "chevron-right",
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.next(cx))),
                    )
                },
            )
    }

    fn render_panel(
        &self,
        height: Length,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let status = self.status();
        let playable = self.playable();
        let step = self.step();
        let banner = playable.then(|| self.lesson_banner(&status));
        let actions = self.render_lesson_actions(&status, cx);
        widgets::side_panel(palette)
            .h(height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .id("lesson-panel")
            .test_support()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .gap(space::S)
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(widgets::heading(self.chapter().title.clone(), palette))
                            .when(self.chapter().steps.len() > 1, |title| {
                                title.child(widgets::hint(
                                    format!("{} / {}", self.step + 1, self.chapter().steps.len()),
                                    palette,
                                ))
                            }),
                    )
                    .child(widgets::view_toggles(cx)),
            )
            .child(
                v_flex()
                    .gap(space::S)
                    .text_size(font::LARGE)
                    .line_height(relative(1.5))
                    .children(
                        step.text
                            .split("\n\n")
                            .map(|paragraph| div().child(paragraph.trim().to_string())),
                    ),
            )
            .children(banner)
            .children(engine_error(&self.engine, palette))
            .child(actions)
            .when(!self.moves.is_empty(), |panel| {
                panel.child(widgets::hint(
                    san_from(&step.fen, &self.moves).join(" "),
                    palette,
                ))
            })
            .into_any_element()
    }
}

impl Render for Lesson {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let narrow = !kchess_ui_nav::size_class::SizeClass::of(self.play.layout.width(window))
            .is_expanded_or_larger();
        let beside = if narrow {
            px(0.)
        } else {
            CHAPTERS_WIDTH + LAYOUT_GAP
        };
        let (board_size, panel_height) =
            self.play
                .layout
                .board_and_panel_beside(beside, widgets::MOVE_BOX_ROW, window, cx);
        let voice = voice_bar(
            &self.play.voice,
            (
                "lesson-voice",
                text::practice::SAY_E_FOUR_HINT_OR_NEXT.as_str(),
            ),
            self.voice_listening(),
            offered_grammar(&self.voice_offers()),
            cx,
        );
        let board = board_column(
            "lesson-column",
            board_size,
            &self.play,
            self.your_turn(),
            voice,
            &palette,
        );
        let chapters = self.render_chapters(cx, &palette);
        let board_column = if narrow {
            v_flex()
                .flex_none()
                .gap(LAYOUT_GAP)
                .child(board)
                .child(chapters.w(board_size))
                .into_any_element()
        } else {
            h_flex()
                .items_start()
                .flex_none()
                .gap(LAYOUT_GAP)
                .child(widgets::nested_scroll(
                    chapters
                        .w(CHAPTERS_WIDTH)
                        .max_h(board_size)
                        .id("lesson-chapters"),
                    &self.list_scroll,
                ))
                .child(board)
                .into_any_element()
        };
        let panel = self.render_panel(panel_height, cx, &palette);
        div().size_full().child(
            self.play
                .layout
                .render("lesson", board_column, panel, window, cx),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Lesson;
    use super::LessonAction;
    use super::PlaysOut as _;
    use super::goal;
    use super::outcome;
    use super::unreadable;
    use kchess_contracts::calls;
    use kchess_contracts::types::RunKind;
    use kchess_contracts::types::RunSaved;
    use kchess_contracts::types::RunSummary;
    use kchess_domain::training::lessons;
    use kchess_domain::training::lessons::Goal;
    use kchess_domain::training::lessons::Reason;
    use kchess_domain::training::lessons::Status;
    use kchess_domain::training::lessons::Task;
    use serde_json::json;

    fn mate_in_one(fen: &str) -> Option<String> {
        use shakmaty::fen::Fen;
        use shakmaty::uci::UciMove;
        use shakmaty::{CastlingMode, Chess, Position as _};
        let position: Chess = fen
            .parse::<Fen>()
            .ok()?
            .into_position(CastlingMode::Standard)
            .ok()?;
        position.legal_moves().into_iter().find_map(|m| {
            let mut after = position.clone();
            after.play_unchecked(m);
            after
                .is_checkmate()
                .then(|| UciMove::from_move(m, CastlingMode::Standard).to_string())
        })
    }

    fn summary() -> RunSummary {
        serde_json::from_value(json!({
            "kind": RunKind::Lesson, "best": {}, "recent": [], "total": 0,
        }))
        .expect("a summary")
    }

    #[gpui_kit::test]
    fn a_chapter_is_read_and_solved_to_its_end(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::SaveRun>(RunSaved {
            summary: summary(),
            is_best: true,
        });
        crate::engine_move::testing::script_first_legal_moves(&script);
        let course =
            crate::courses::in_groups(&kchess_domain::training::lessons::ENDGAME_GROUPS)[0].clone();
        let steps = course.chapters[0].steps.len();
        let lesson =
            app.with_window(|window, cx| cx.new(|cx| Lesson::new(course, None, window, cx)));
        app.cx().run_until_parked();
        let mut wrong_tried = false;

        let mut skipped = false;
        for _ in 0..4 * steps {
            let at = app.with_window(|_, cx| {
                lesson.update(cx, |lesson, cx| {
                    let at = (lesson.chapter, lesson.step);
                    if lesson.chapter > 0 {
                        return at;
                    }
                    if let Some(next) = lesson.next_on_return() {
                        lesson.act(next, cx);
                    } else if lesson.your_turn() {
                        let step = lesson.step();
                        let known = lessons::hint(&step.fen, &step.task, &lesson.moves)
                            .expect("the step reads");
                        let shown = known.is_some();
                        let Some(hint) = known.or_else(|| mate_in_one(&lesson.status().fen)) else {
                            let skip = [LessonAction::Next, LessonAction::NextChapter];
                            let next = skip
                                .into_iter()
                                .find(|next| lesson.actions().contains(next));
                            lesson.act(next.expect("a step after it"), cx);
                            skipped = true;
                            return at;
                        };
                        skipped = false;
                        if !wrong_tried && hint != "a1a2" {
                            wrong_tried = true;
                            lesson.on_move("a1a2", cx);
                            assert!(lesson.wrong, "refused");
                            assert!(lesson.moves.is_empty() || lesson.your_turn());
                        }
                        if shown {
                            lesson.act(LessonAction::Hint, cx);
                            assert_eq!(lesson.hint.as_deref(), Some(hint.as_str()));
                        }
                        lesson.on_move(&hint, cx);
                        assert!(!lesson.wrong);
                        assert_eq!(lesson.hint, None);
                    }
                    at
                })
            });
            if at.0 > 0 {
                break;
            }
            app.cx()
                .executor()
                .advance_clock(std::time::Duration::from_secs(1));
            app.cx().run_until_parked();
        }
        app.with_window(|_, cx| {
            let lesson = lesson.read(cx);
            assert_eq!((lesson.chapter, lesson.step), (1, 0), "the next chapter");
            assert!(lesson.actions().contains(&LessonAction::Back));
        });
        let saved = script.calls::<calls::SaveRun>();
        if skipped {
            assert!(saved.is_empty(), "{saved:?}");
        } else {
            assert_eq!(saved.len(), 1, "{saved:?}");
            assert_eq!(saved[0][0]["kind"], json!(RunKind::Lesson));
        }
        app.with_window(|_, cx| {
            lesson.update(cx, |lesson, cx| {
                lesson.act(LessonAction::Flip, cx);
                assert!(lesson.flipped);
                lesson.act(LessonAction::Next, cx);
                if lesson.step > 0 {
                    lesson.act(LessonAction::Previous, cx);
                }
                assert_eq!(lesson.step, 0);
                assert!(!lesson.actions().contains(&LessonAction::Previous));
            })
        });
    }

    #[gpui_kit::test]
    fn a_reading_faces_the_side_that_plays_its_chapter(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, _script) = kchess_ui_board::testing::Started::scripted(cx);
        let course = crate::courses::courses()
            .iter()
            .find(|course| course.id == "tactics-1")
            .expect("Tactics I")
            .clone();
        let lesson =
            app.with_window(|window, cx| cx.new(|cx| Lesson::new(course, None, window, cx)));
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            let lesson = lesson.read(cx);
            assert!(matches!(lesson.step().task, lessons::Task::Read));
            assert_eq!(lesson.status().turn, "black");
            assert_eq!(lesson.player(), shakmaty::Color::White);
        });
    }

    #[gpui_kit::test]
    fn a_walk_marks_the_squares_left_and_refuses_a_check(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use kchess_domain::training::lessons::LESSON_GROUPS;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::SaveRun>(RunSaved {
            summary: summary(),
            is_best: true,
        });
        let course = crate::courses::in_groups(&LESSON_GROUPS)[0].clone();
        assert_eq!(course.id, "the-pieces");
        let lesson =
            app.with_window(|window, cx| cx.new(|cx| Lesson::new(course, None, window, cx)));
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            lesson.update(cx, |lesson, cx| {
                assert_eq!(lesson.next_on_return(), Some(LessonAction::Next));
                lesson.act(LessonAction::Next, cx);
                assert!(matches!(lesson.step().task, Task::Visit { .. }));
                assert_eq!(lesson.status().targets, ["a7", "e7", "e3"]);

                lesson.on_move("a1a8", cx);
                assert!(lesson.wrong && lesson.moves.is_empty());
                lesson.on_move("a1a7", cx);
                assert!(!lesson.wrong);
                assert_eq!(lesson.status().targets, ["e7", "e3"]);
                assert!(lesson.your_turn(), "the other side never moves");
            })
        });
        for _ in 0..12 {
            let done = app.with_window(|_, cx| {
                lesson.update(cx, |lesson, cx| {
                    if let Some(next) = lesson.next_on_return() {
                        if lesson.last_step() {
                            return true;
                        }
                        lesson.act(next, cx);
                    } else {
                        let step = lesson.step();
                        let hint = lessons::hint(&step.fen, &step.task, &lesson.moves)
                            .expect("the step reads")
                            .expect("a walk has a hint");
                        lesson.on_move(&hint, cx);
                        assert!(!lesson.wrong, "{hint}");
                    }
                    false
                })
            });
            app.cx().run_until_parked();
            if done {
                break;
            }
        }
        app.with_window(|_, cx| {
            let lesson = lesson.read(cx);
            let status = lesson.status();
            assert!(lesson.last_step());
            assert_eq!(status.reason, Some(Reason::Visited));
            assert!(status.targets.is_empty());
        });
        let saved = script.calls::<calls::SaveRun>();
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(saved[0][0]["variant"], json!("bp-rook"));
    }

    #[test]
    fn steps_say_what_they_ask() {
        assert_eq!(
            goal(&Task::Mate { within: 1 }, "White"),
            "Checkmate in one move"
        );
        let hold = Task::Play {
            goal: Goal::Draw,
            within: 1,
            squares: Vec::new(),
        };
        assert_eq!(goal(&hold, "Black"), "Hold the draw for 1 move");
        assert_eq!(
            goal(&Task::Line { moves: Vec::new() }, "Black"),
            "Find the best move for Black"
        );
        let walk = Task::Visit {
            squares: vec!["a5".into()],
            within: 3,
        };
        assert_eq!(
            goal(&walk, "White"),
            "Land on every marked square within 3 moves"
        );
    }

    #[test]
    fn a_drawing_rule_reads_as_a_held_draw() {
        let ended = |success| Status {
            over: true,
            success: Some(success),
            reason: Some(Reason::Stalemate),
            ..unreadable()
        };
        assert_eq!(outcome(&ended(true)), "Draw held — stalemate");
        assert_eq!(outcome(&ended(false)), "Stalemate");
        assert_eq!(outcome(&unreadable()), "");
    }
}
