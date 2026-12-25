use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use std::sync::OnceLock;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, IndexPath, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{CoordinateMode, RunKind};
use kchess_domain::training::visualise::{self, Answer, LEVEL_PLIES, Question, Round};
use kchess_ui::direction::h_flex;
use shakmaty::uci::UciMove;
use shakmaty::variant::VariantPosition;
use shakmaty::{CastlingMode, Chess, Color, Move, Position as _, Square};

use super::run::{self, Drill, DrillRun, Stage, Tally};
use super::under_board::{self, SquareBox};
use crate::board::{BoardEvent, BoardState, ChessBoard, Circle};
use crate::theme::Palette;
use crate::widgets::{self, Tone};
use kchess_games::random_unit;
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

const DEFAULT_SECONDS: u32 = 120;
const PLAYBACK_STEP: Duration = Duration::from_millis(500);
const REAL_POSITION_HOLD: Duration = Duration::from_millis(1500);

const LEVELS: [(&str, kchess_ui::text::Message); LEVEL_PLIES.len()] = [
    ("level-1", text::practice::LEVEL_1_2_MOVES),
    ("level-2", text::practice::LEVEL_2_3_MOVES),
    ("level-3", text::practice::LEVEL_3_4_MOVES),
    ("level-4", text::practice::LEVEL_4_6_MOVES),
    ("level-5", text::practice::LEVEL_5_8_MOVES),
];

fn classic_game_moves() -> &'static [Vec<Move>] {
    static GAMES: OnceLock<Vec<Vec<Move>>> = OnceLock::new();
    GAMES.get_or_init(|| {
        super::classics::CLASSICS
            .iter()
            .filter_map(|classic| super::guess::loaded(classic.pgn).ok())
            .map(|(ucis, _)| {
                let mut position = Chess::default();
                ucis.iter()
                    .map_while(|uci| {
                        let m = uci.parse::<UciMove>().ok()?.to_move(&position).ok()?;
                        position.play_unchecked(m);
                        Some(m)
                    })
                    .collect()
            })
            .collect()
    })
}

fn random_round(plies: usize) -> Option<Round> {
    let mut draw = || crate::game::drawn(random_unit()).unwrap_or(0.);
    visualise::round(classic_game_moves(), plies, &mut draw)
}

fn last_move_squares(m: Move) -> Option<(Square, Square)> {
    crate::board::last_squares(&UciMove::from_move(m, CastlingMode::Standard).to_string())
}

#[cfg(any(test, feature = "test-support"))]
pub enum Expected {
    Choice { right: usize, count: usize },
    Square(String),
}

pub struct Visualise {
    level: usize,
    run: DrillRun,
    tally: Tally,
    round: Option<Round>,
    given: Option<Answer>,
    played_out: usize,
    asked: u32,
    level_select: Entity<SelectState<Vec<SharedString>>>,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    playback: Option<Task<()>>,
    square_box: SquareBox,
    _subscriptions: Vec<Subscription>,
}

impl Visualise {
    #[cfg(any(test, feature = "test-support"))]
    pub fn expected_for_test(&self) -> Option<Expected> {
        let round = self.round.as_ref()?;
        Some(match round.answer {
            Answer::Square(square) => Expected::Square(square.to_string()),
            answer => Expected::Choice {
                right: round.choices.iter().position(|choice| *choice == answer)?,
                count: round.choices.len(),
            },
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn asked_for_test(&self) -> u32 {
        self.asked
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Visualise {
        crate::prefs::observe(cx, |prefs| prefs.visualise_length);
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let level_select = cx.new(|cx| {
            kchess_ui::relabel::select(
                |_| {
                    LEVELS
                        .iter()
                        .map(|(_, label)| SharedString::new_static(label.as_str()))
                        .collect()
                },
                Some(IndexPath::new(0)),
                window,
                cx,
            )
        });
        let (square_box, typed) = SquareBox::new(Self::typed, window, cx);
        let subscriptions = vec![
            typed,
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Select(square) = event {
                    this.square(*square, cx);
                }
            }),
            cx.subscribe(
                &level_select,
                |this, state, _: &SelectEvent<Vec<SharedString>>, cx| {
                    this.level = state
                        .read(cx)
                        .selected_index(cx)
                        .map_or(0, |index| index.row.min(LEVELS.len() - 1));
                    cx.notify();
                },
            ),
        ];
        let mut drill = Visualise {
            level: 0,
            run: DrillRun::loaded(RunKind::Visualise, cx),
            tally: Tally::default(),
            round: None,
            given: None,
            played_out: 0,
            asked: 0,
            level_select,
            board,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            playback: None,
            square_box,
            _subscriptions: subscriptions,
        };
        drill.redraw(cx);
        drill
    }

    fn length(cx: &App) -> u32 {
        crate::prefs::get(cx)
            .visualise_length
            .unwrap_or(DEFAULT_SECONDS)
    }

    fn record_variant(&self, cx: &App) -> String {
        run::record_variant(LEVELS[self.level].0, Self::length(cx), DEFAULT_SECONDS)
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.run.running() {
            return;
        }
        self.tally = Tally::default();
        self.next_round(cx);
        self.run.begin(Self::length(cx), cx);
        self.redraw(cx);
    }

    fn next_round(&mut self, cx: &mut Context<Self>) {
        self.playback = None;
        self.given = None;
        self.played_out = 0;
        self.asked += 1;
        self.round = random_round(LEVEL_PLIES[self.level]);
        self.redraw(cx);
    }

    fn next_after_answer(&mut self, cx: &mut Context<Self>) {
        if self.run.running() && self.given.is_some() {
            self.next_round(cx);
        }
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let Some(round) = &self.round else {
            return;
        };
        if !self.run.takes_answers() || self.given.is_some() {
            return;
        }
        let right = round.is_right(answer);
        self.tally.record(right);
        self.given = Some(answer);
        if !right {
            crate::sound::play_at(crate::sound::Sound::LowTime, 0.5, cx);
        }
        self.playback = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PLAYBACK_STEP).await;
                let more = this
                    .update(cx, |this, cx| this.play_out_move(cx))
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
            cx.background_executor().timer(REAL_POSITION_HOLD).await;
            this.update(cx, |this, cx| this.next_after_answer(cx)).ok();
        }));
        self.redraw(cx);
    }

    fn play_out_move(&mut self, cx: &mut Context<Self>) -> bool {
        let count = self.round.as_ref().map_or(0, |round| round.moves.len());
        if self.played_out < count {
            self.played_out += 1;
            crate::sound::play(crate::sound::Sound::Move, cx);
            self.redraw(cx);
        }
        self.played_out < count
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(choice) = self
            .round
            .as_ref()
            .and_then(|round| round.choices.get(index).copied())
        {
            self.answer(choice, cx);
        }
    }

    fn square(&mut self, square: Square, cx: &mut Context<Self>) {
        if matches!(
            self.round.as_ref().map(|round| round.question),
            Some(Question::Where(_))
        ) {
            self.answer(Answer::Square(square), cx);
        }
    }

    fn typed(&mut self, square: &str, cx: &mut Context<Self>) {
        if let Ok(square) = square.parse::<Square>() {
            self.square(square, cx);
        }
    }

    fn asks_square(&self) -> bool {
        self.run.running()
            && self.given.is_none()
            && matches!(
                self.round.as_ref().map(|round| round.question),
                Some(Question::Where(_))
            )
    }

    pub(crate) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() || self.square_box.focused(window, cx) {
            return;
        }
        match event.keystroke.key.as_str() {
            key @ ("1" | "2" | "3" | "4") => {
                let index = usize::from(key.as_bytes()[0] - b'1');
                self.choose(index, cx);
            }
            "y" => self.yes_no(true, cx),
            "n" => self.yes_no(false, cx),
            _ => {}
        }
    }

    fn yes_no(&mut self, yes: bool, cx: &mut Context<Self>) {
        if matches!(
            self.round.as_ref().map(|round| round.question),
            Some(Question::Attacks(..))
        ) {
            self.answer(Answer::Yes(yes), cx);
        }
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        let mut state = match &self.round {
            Some(round) if self.run.stage() != Stage::Idle => {
                let position = round.position_after(self.played_out);
                let last = self
                    .played_out
                    .checked_sub(1)
                    .and_then(|ply| round.moves.get(ply))
                    .and_then(|m| last_move_squares(*m));
                let mut state =
                    BoardState::of(&VariantPosition::Chess(position), Color::White, None, last);
                match round.question {
                    Question::On(square) | Question::Attacks(_, square) => {
                        state.circles.push(Circle::yellow(square));
                    }
                    Question::Where(_) => {
                        if let (Some(given), Answer::Square(right)) = (self.given, round.answer) {
                            state.circles.push(Circle::green(right));
                            if let Answer::Square(given) = given
                                && given != right
                            {
                                state.circles.push(Circle::red(given));
                            }
                        }
                    }
                }
                state
            }
            _ => BoardState::of(
                &VariantPosition::Chess(Chess::default()),
                Color::White,
                None,
                None,
            ),
        };
        let frontend = crate::settings::frontend(cx).clone();
        state.coordinates = Some(if frontend.coordinates == CoordinateMode::None {
            CoordinateMode::Inside
        } else {
            frontend.coordinates
        });
        state.blindfold = frontend.blindfold;
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    fn moves_line(&self, round: &Round, palette: &Palette, cx: &App) -> impl IntoElement {
        let figurine = crate::notation::figurine(cx);
        let text = round.moves_text();
        h_flex()
            .id("visualise-moves")
            .test_support()
            .aria_label(text)
            .flex_wrap()
            .gap_x(space::S_NUDGE)
            .gap_y(space::XXS)
            .text_heading()
            .children(
                round
                    .numbered()
                    .into_iter()
                    .enumerate()
                    .map(|(index, (number, san))| {
                        let played = index < self.played_out;
                        h_flex()
                            .gap(space::XS)
                            .children(
                                number.map(|number| {
                                    div().text_color(palette.text_muted).child(number)
                                }),
                            )
                            .child(
                                div()
                                    .when(played, |cell| cell.text_color(palette.primary))
                                    .child(crate::notation::shown(san, &figurine)),
                            )
                    }),
            )
    }

    fn answers(&self, round: &Round, cx: &mut Context<Self>) -> impl IntoElement {
        let answered = self.given;
        let yes_no = matches!(round.question, Question::Attacks(..));
        let buttons = round.choices.iter().enumerate().map(|(index, choice)| {
            let choice = *choice;
            let shows_right = answered.is_some() && choice == round.answer;
            let key = if yes_no {
                if choice == Answer::Yes(true) {
                    text::practice::PRESS_Y
                } else {
                    text::practice::PRESS_N
                }
            } else {
                [
                    text::practice::PRESS_1,
                    text::practice::PRESS_2,
                    text::practice::PRESS_3,
                    text::practice::PRESS_4,
                ][index.min(3)]
            };
            Button::new(("visualise-choice", index))
                .when(shows_right, |button| button.primary())
                .when(!shows_right, |button| button.outline())
                .when(!yes_no, |button| button.w_full())
                .when(yes_no, |button| button.flex_1())
                .label(text::said(&choice.label()))
                .tooltip(SharedString::new_static(key.as_str()))
                .disabled(answered.is_some())
                .on_click(cx.listener(move |this, _, _, cx| this.answer(choice, cx)))
        });
        if yes_no {
            h_flex().gap(space::S).children(buttons).into_any_element()
        } else {
            v_flex()
                .gap(space::S_NUDGE)
                .children(buttons)
                .into_any_element()
        }
    }
}

impl Drill for Visualise {
    fn run(&mut self) -> &mut DrillRun {
        &mut self.run
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if !self.run.end() {
            return;
        }
        self.playback = None;
        if let Some(round) = &self.round {
            self.played_out = round.moves.len();
        }
        self.redraw(cx);
        if self.run.untimed() {
            return;
        }
        let run = run::input(
            RunKind::Visualise,
            self.record_variant(cx),
            f64::from(self.tally.score),
            [
                ("mistakes", self.tally.mistakes.into()),
                ("accuracy", self.tally.accuracy().into()),
            ],
        );
        self.run.save(run, cx);
    }
}

impl Render for Visualise {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let running = self.run.running();
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(under_board::height(), window, cx);
        let length = Self::length(cx);
        let panel = widgets::side_panel(&palette)
            .id("visualise-panel")
            .test_support()
            .overflow_y_scroll()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M);
        let panel = if running && let Some(round) = &self.round {
            self.with_round(panel, round, &palette, cx)
        } else {
            self.with_setup(panel, length, &palette, cx)
        };
        let row = under_board::row(Some((&self.square_box, self.asks_square())), None, &palette);
        let board_column = under_board::column(
            "visualise-column",
            board_size,
            crate::board::resizable(&self.board),
            row,
            None,
        );
        div().size_full().child(
            self.layout
                .render("visualise", board_column, panel, window, cx),
        )
    }
}

impl Visualise {
    fn with_round<E: ParentElement>(
        &self,
        mut panel: E,
        round: &Round,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> E {
        let prompt = text::said(&round.question.prompt());
        panel = panel
            .child(run::hud(
                &self.run,
                f64::from(self.tally.score),
                text::practice::RIGHT.as_str(),
                palette,
            ))
            .child(div().h(px(1.)).bg(palette.border))
            .child(self.moves_line(round, palette, cx))
            .child(
                div()
                    .id("visualise-question")
                    .test_support()
                    .aria_label(prompt.clone())
                    .text_title()
                    .text_color(palette.highlighted)
                    .child(prompt),
            )
            .child(self.answers(round, cx));
        if let Some(given) = self.given {
            let right = round.is_right(given);
            panel = panel
                .child(
                    widgets::StatusBanner::new(
                        if right { Tone::Win } else { Tone::Loss },
                        if right { icon("check") } else { icon("x") },
                        SharedString::new_static(if right {
                            text::practice::CORRECT_2.as_str()
                        } else {
                            text::practice::WRONG.as_str()
                        }),
                    )
                    .announce()
                    .detail(text::said(&round.answer.label()).into()),
                )
                .child(
                    Button::new("visualise-next")
                        .primary()
                        .icon(icon("arrow-right"))
                        .label(text::practice::NEXT)
                        .on_click(cx.listener(|this, _, _, cx| this.next_after_answer(cx))),
                );
        }
        panel = panel.child(
            Button::new("visualise-end")
                .ghost()
                .icon(icon("flag"))
                .label(text::practice::END_RUN)
                .on_click(cx.listener(|this, _, _, cx| this.finish(cx))),
        );
        panel
    }

    fn with_setup<E: ParentElement>(
        &self,
        mut panel: E,
        length: u32,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> E {
        panel = panel
            .child(h_flex().justify_row_end().child(widgets::view_toggles(cx)))
            .child(run::field(
                text::practice::LEVEL.as_str(),
                Select::new(&self.level_select)
                    .small()
                    .accessibility_label(text::practice::LEVEL),
                palette,
            ))
            .child(run::length_picker(
                "visualise-length",
                length,
                false,
                move |seconds, _, cx| {
                    crate::prefs::set(
                        cx,
                        crate::prefs::ViewPreference::VisualiseLength(Some(seconds)),
                    )
                },
                palette,
            ))
            .child(div().h(px(1.)).bg(palette.border));
        if self.run.stage() == Stage::Over {
            let is_best = self.run.is_best();
            panel = panel.child(
                widgets::StatusBanner::new(
                    if is_best { Tone::Win } else { Tone::Plain },
                    if is_best {
                        icon("trophy")
                    } else {
                        icon("timer")
                    },
                    text::practice::correct_accuracy(self.tally.score, self.tally.accuracy())
                        .into(),
                )
                .announce()
                .detail(
                    if self.run.untimed() {
                        text::practice::in_text(self.run.clock())
                    } else if is_best {
                        text::practice::NEW_PERSONAL_BEST.to_string()
                    } else {
                        let best = self.run.best_of_saved();
                        text::practice::best_so_far(&best.unwrap_or(f64::from(self.tally.score)))
                    }
                    .into(),
                ),
            );
        } else if length != 0 {
            let best = self.run.best(&self.record_variant(cx));
            panel = panel.child(widgets::caption(
                text::practice::best_2(
                    LEVELS[self.level].1,
                    run::length_label(length),
                    best.map_or_else(|| "—".to_string(), |best| best.to_string()),
                ),
                palette,
            ));
        }
        panel = panel.child(
            Button::new("visualise-start")
                .primary()
                .large()
                .w_full()
                .icon(icon("play"))
                .label(if self.run.stage() == Stage::Over {
                    text::practice::PLAY_AGAIN
                } else {
                    text::practice::START
                })
                .on_click(cx.listener(|this, _, window, cx| {
                    this.square_box.clear(window, cx);
                    this.start(cx)
                })),
        );
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::{LEVEL_PLIES, classic_game_moves};

    use kchess_domain::training::visualise::{Answer, Question, round};
    use kchess_testkit::random::{self, Rng};
    use shakmaty::Position as _;

    #[test]
    fn every_level_asks_rounds_from_the_famous_games() {
        random::check(32, |rng| {
            let mut draws = Rng::new(rng.next_u64());
            let mut draw = move || draws.below(1_000_000) as f64 / 1_000_000.;
            for plies in LEVEL_PLIES {
                let round = round(classic_game_moves(), plies, &mut draw).expect("a round");
                assert_eq!(round.moves.len(), plies);
                let mut position = round.start.clone();
                for m in &round.moves {
                    assert!(position.is_legal(*m), "{m:?}");
                    position.play_unchecked(*m);
                }
                assert_eq!(round.answer, round.question.answer(&position));
                if let Question::Where(piece) = round.question {
                    assert_eq!(position.board().by_piece(piece).count(), 1);
                } else {
                    assert!(round.choices.contains(&round.answer));
                }
                assert!(!matches!(round.answer, Answer::Square(_)) || round.choices.is_empty());
            }
        });
    }
}
