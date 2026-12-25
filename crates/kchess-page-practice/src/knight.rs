use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{IndexPath, Sizable as _};
use gpui_kit::*;
use kchess_contracts::types::{CoordinateMode, RunKind};
use kchess_ui::direction::h_flex;
use shakmaty::{Color, Square};

use super::run::{self, Drill, DrillRun, Stage};
use super::under_board::{self, SquareBox};
use crate::board::{BoardEvent, BoardState, ChessBoard, Circle};
use crate::theme::Palette;
use crate::voice::control::{BarSpec, Control, DrillLog};
use crate::voice::{Attempt, VoiceEvent, VoiceOutcome, VoiceSource};
use crate::widgets::{self, Tone};
use kchess_games::random_unit;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

const DEFAULT_SECONDS: u32 = 60;
const PAUSE_BEFORE_NEXT_ROUND: Duration = Duration::from_millis(450);

const LEVELS: [(&str, kchess_ui::text::Message, u32, u32); 3] = [
    ("easy", text::practice::EASY_23_JUMPS, 2, 3),
    ("medium", text::practice::MEDIUM_34_JUMPS, 3, 4),
    ("hard", text::practice::HARD_46_JUMPS, 4, 6),
];

use kchess_domain::training::board_vision::knight_moves;

fn knight_challenge(min: u32, max: u32) -> (String, String, u32) {
    let mut draws: Vec<f64> = Vec::new();
    for _ in 0..64 {
        let (Some(first), Some(second)) = (
            crate::game::drawn(random_unit()),
            crate::game::drawn(random_unit()),
        ) else {
            break;
        };
        draws.extend([first, second]);
        if let Some(found) = kchess_domain::training::board_vision::knight_challenge(
            f64::from(min),
            f64::from(max),
            &draws,
        ) {
            return (found.from, found.to, found.best.unwrap_or(0));
        }
    }
    ("b1".into(), "c3".into(), 1)
}

fn arrival(jumps: u32, best: u32) -> (bool, String) {
    if jumps <= best {
        (true, text::practice::SHORTEST_PATH.into())
    } else {
        (
            false,
            text::practice::reached_it_in_the_shortest_was(jumps, best),
        )
    }
}

#[derive(Debug, PartialEq)]
enum Heard {
    NoSquare,
    NotAJump(String),
    Jump(String),
}

fn heard_jump(knight: &str, text: &str) -> Heard {
    match kchess_domain::voice::spoken_square(text) {
        None => Heard::NoSquare,
        Some(square) if !knight_moves(knight).contains(&square) => Heard::NotAJump(square),
        Some(square) => Heard::Jump(square),
    }
}

impl Heard {
    fn feedback(&self, knight: &str) -> String {
        match self {
            Heard::NoSquare => text::practice::SAY_A_SQUARE_SUCH_AS_F.to_string(),
            Heard::NotAJump(square) => text::practice::not_a_knight_jump_from(square, knight),
            Heard::Jump(square) => square.clone(),
        }
    }
}

pub struct KnightPaths {
    level: usize,
    run: DrillRun,
    knight: String,
    goal: String,
    best: u32,
    jumps: u32,
    optimal: u32,
    reached: u32,
    missed: u32,
    notice: Option<String>,
    level_select: Entity<SelectState<Vec<SharedString>>>,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    advance: Option<Task<()>>,
    square_box: SquareBox,
    voice: Control,
    voice_log: DrillLog,
    round: u32,
    _subscriptions: Vec<Subscription>,
}

impl KnightPaths {
    #[cfg(any(test, feature = "test-support"))]
    pub fn knight_for_test(&self) -> &str {
        &self.knight
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn goal_for_test(&self) -> &str {
        &self.goal
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> KnightPaths {
        crate::prefs::observe(cx, |prefs| prefs.knight_length);
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let level_select = cx.new(|cx| {
            kchess_ui::relabel::select(
                |_| {
                    LEVELS
                        .iter()
                        .map(|(_, label, _, _)| SharedString::from(*label))
                        .collect()
                },
                Some(IndexPath::new(1)),
                window,
                cx,
            )
        });
        let (square_box, typed) = SquareBox::new(Self::jump, window, cx);
        let subscriptions = vec![
            typed,
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event
                    && let Some(to) = uci.get(2..4)
                {
                    this.jump(to, cx);
                }
            }),
            cx.subscribe(
                &crate::voice::handle(cx),
                |this, _, event: &VoiceEvent, cx| this.voice_heard(event, cx),
            ),
            cx.observe(&crate::voice::handle(cx), |this, _, cx| {
                if this.voice.ready_to_start(cx) {
                    this.start(cx);
                }
                cx.notify();
            }),
            cx.subscribe(
                &level_select,
                |this, state, _: &SelectEvent<Vec<SharedString>>, cx| {
                    this.level = state
                        .read(cx)
                        .selected_index(cx)
                        .map_or(1, |index| index.row);
                    cx.notify();
                },
            ),
        ];
        let mut drill = KnightPaths {
            level: 1,
            run: DrillRun::loaded(RunKind::KnightPath, cx),
            knight: "e4".into(),
            goal: "e4".into(),
            best: 0,
            jumps: 0,
            optimal: 0,
            reached: 0,
            missed: 0,
            notice: None,
            level_select,
            board,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            advance: None,
            square_box,
            voice: Control::new(false, cx),
            voice_log: DrillLog::default(),
            round: 0,
            _subscriptions: subscriptions,
        };
        drill.redraw(cx);
        drill
    }

    fn length(cx: &App) -> u32 {
        crate::prefs::get(cx)
            .knight_length
            .unwrap_or(DEFAULT_SECONDS)
    }

    fn best_line(&self, length: u32, cx: &App) -> String {
        let best = self.run.best(&self.record_variant(cx));
        text::practice::best_2(
            LEVELS[self.level].1,
            run::length_label(length),
            best.map_or_else(|| "—".to_string(), |best| best.to_string()),
        )
    }

    fn record_variant(&self, cx: &App) -> String {
        run::record_variant(LEVELS[self.level].0, Self::length(cx), DEFAULT_SECONDS)
    }

    fn next_round(&mut self, cx: &mut Context<Self>) {
        self.advance = None;
        self.round += 1;
        let (_, _, min, max) = LEVELS[self.level];
        let (from, to, best) = knight_challenge(min, max);
        self.knight = from;
        self.goal = to;
        self.best = best;
        self.jumps = 0;
        self.redraw(cx);
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.run.running() || self.voice.holds_start(cx) {
            cx.notify();
            return;
        }
        self.voice.feedback = None;
        self.optimal = 0;
        self.reached = 0;
        self.missed = 0;
        self.notice = None;
        self.next_round(cx);
        self.run.begin(Self::length(cx), cx);
        self.redraw(cx);
    }

    fn jump(&mut self, to: &str, cx: &mut Context<Self>) {
        if !self.run.takes_answers()
            || self.knight == self.goal
            || !knight_moves(&self.knight).iter().any(|square| square == to)
        {
            self.redraw(cx);
            return;
        }
        self.knight = to.to_string();
        self.jumps += 1;
        crate::sound::play(crate::sound::Sound::Move, cx);
        if self.knight == self.goal {
            self.reached += 1;
            let (shortest, notice) = arrival(self.jumps, self.best);
            if shortest {
                self.optimal += 1;
            } else {
                self.missed += 1;
            }
            self.notice = Some(notice);
            self.advance = Some(kchess_ui_app::timer::after(
                PAUSE_BEFORE_NEXT_ROUND,
                cx,
                |this, cx| this.next_round(cx),
            ));
        }
        self.redraw(cx);
    }

    fn voice_heard(&mut self, event: &VoiceEvent, cx: &mut Context<Self>) {
        if !self.voice.owns(event) || !self.run.running() {
            return;
        }
        let (heard, missed) = match event {
            VoiceEvent::Heard { heard, .. } => (heard, false),
            VoiceEvent::Missed { heard, .. } => (heard, true),
        };
        let asked = format!("{}:{}", self.round, self.jumps);
        let goal = self.goal.clone();
        let log = |this: &mut Self,
                   outcome: VoiceOutcome,
                   parsed: Option<&str>,
                   cx: &mut Context<Self>| {
            let attempt = Attempt {
                source: VoiceSource::KnightPath,
                heard,
                outcome,
                parsed,
                expected: Some(&goal),
                fen: None,
            };
            this.voice_log.log(&attempt, &asked, cx);
        };
        if missed {
            return log(self, VoiceOutcome::Unclear, None, cx);
        }
        if self.knight == self.goal {
            return;
        }
        let heard_jump = heard_jump(&self.knight, &heard.text);
        let feedback = heard_jump.feedback(&self.knight);
        match heard_jump {
            Heard::NoSquare => log(self, VoiceOutcome::Invalid, None, cx),
            Heard::NotAJump(square) => log(self, VoiceOutcome::Invalid, Some(&square), cx),
            Heard::Jump(square) => {
                log(self, VoiceOutcome::Played, Some(&square), cx);
                self.jump(&square, cx);
            }
        }
        self.voice.feedback = Some(feedback.into());
        cx.notify();
    }

    fn skip(&mut self, cx: &mut Context<Self>) {
        if self.knight != self.goal {
            self.missed += 1;
            self.notice = Some(text::practice::skipped_the_shortest_path_was_jumps(
                self.best,
            ));
        }
        self.next_round(cx);
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        let running = self.run.running();
        self.voice.sync(
            kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Coordinate).to_vec(),
            running,
            cx,
        );
        let fen = kchess_domain::training::board_vision::knight_fen(&self.knight);
        let position = kchess_domain::rules::setup_start(
            kchess_domain::variant::Variant::Standard,
            crate::game::STANDARD_FEN,
        )
        .unwrap_or_default();
        let movable = running && self.knight != self.goal;
        let mut state = BoardState::of(&position, Color::White, None, None);
        state.fen = fen;
        if movable && let Ok(from) = self.knight.parse::<Square>() {
            state.movable = Some(Color::White);
            state.dests = [(
                from,
                knight_moves(&self.knight)
                    .iter()
                    .filter_map(|square| square.parse().ok())
                    .collect(),
            )]
            .into_iter()
            .collect();
        }
        let frontend = crate::settings::frontend(cx).clone();
        state.coordinates = Some(if frontend.coordinates == CoordinateMode::None {
            CoordinateMode::Inside
        } else {
            frontend.coordinates
        });
        state.blindfold = frontend.blindfold;
        if running && let Ok(goal) = self.goal.parse::<Square>() {
            state.circles.push(Circle::green(goal));
        }
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }
}

impl Drill for KnightPaths {
    fn run(&mut self) -> &mut DrillRun {
        &mut self.run
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if !self.run.end() {
            return;
        }
        self.advance = None;
        self.redraw(cx);
        if self.run.untimed() {
            return;
        }
        let run = run::input(
            RunKind::KnightPath,
            self.record_variant(cx),
            f64::from(self.optimal),
            [
                ("reached", self.reached.into()),
                ("skipped", self.missed.into()),
            ],
        );
        self.run.save(run, cx);
    }
}

impl Render for KnightPaths {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let running = self.run.running();
        let target = text::practice::reach_in(
            &self.goal,
            text::practice::jumps_count(text::Count::of(self.best as f64)),
        );
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(under_board::height(), window, cx);
        let length = Self::length(cx);
        let mut panel = widgets::side_panel(&palette)
            .id("knight-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(
                h_flex()
                    .justify_between()
                    .gap(space::S)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .child(text::practice::REACH_THE_GREEN_SQUARE_IN_THE),
                    )
                    .child(widgets::view_toggles(cx)),
            )
            .child(run::field(
                text::practice::DIFFICULTY.as_str(),
                Select::new(&self.level_select)
                    .small()
                    .disabled(running)
                    .accessibility_label(text::practice::DIFFICULTY),
                &palette,
            ))
            .child(run::length_picker(
                "knight-length",
                length,
                running,
                move |seconds, _, cx| {
                    crate::prefs::set(
                        cx,
                        crate::prefs::ViewPreference::KnightLength(Some(seconds)),
                    )
                },
                &palette,
            ))
            .child(div().h(px(1.)).bg(palette.border));
        panel = if running {
            self.with_run(panel, target, &palette, cx)
        } else {
            self.with_results(panel, length, &palette, cx)
        };
        let (voice, voice_line) = self.voice.board_bar(
            cx.entity().downgrade(),
            |this: &mut Self| &mut this.voice,
            BarSpec {
                id: "knight-voice",
                hint: text::practice::SAY_THE_SQUARE_TO_JUMP_TO.as_str(),
                active: running,
                grammar: kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Coordinate)
                    .to_vec(),
            },
            cx,
        );
        let movable = running && self.knight != self.goal;
        let row = under_board::row(Some((&self.square_box, movable)), Some(voice), &palette);
        let board_column = under_board::column(
            "knight-column",
            board_size,
            crate::board::resizable(&self.board),
            row,
            voice_line,
        );
        div().size_full().child(
            self.layout
                .render("knight-paths", board_column, panel, window, cx),
        )
    }
}

impl KnightPaths {
    fn with_run<E: ParentElement>(
        &self,
        mut panel: E,
        target: String,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> E {
        panel = panel
            .child(run::hud(
                &self.run,
                f64::from(self.optimal),
                text::practice::SHORTEST_PATHS.as_str(),
                palette,
            ))
            .child(
                h_flex()
                    .items_baseline()
                    .justify_between()
                    .gap(space::S)
                    .text_size(font::HEADING)
                    .child(
                        div()
                            .id("knight-target")
                            .test_support()
                            .aria_label(target.clone())
                            .font_weight(FontWeight::MEDIUM)
                            .child(target),
                    )
                    .child(
                        div()
                            .text_color(palette.text_muted)
                            .child(text::practice::so_far(self.jumps)),
                    ),
            )
            .children(self.notice.clone().map(|notice| {
                div()
                    .id("knight-notice")
                    .test_support()
                    .aria_label(notice.clone())
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .child(notice)
            }))
            .child(
                Button::new("knight-skip")
                    .outline()
                    .icon(icon("skip-forward"))
                    .label(text::practice::SKIP)
                    .on_click(cx.listener(|this, _, _, cx| this.skip(cx))),
            )
            .child(
                Button::new("knight-end")
                    .ghost()
                    .icon(icon("flag"))
                    .label(text::practice::END_RUN)
                    .on_click(cx.listener(|this, _, _, cx| this.finish(cx))),
            );
        panel
    }

    fn with_results<E: ParentElement>(
        &self,
        mut panel: E,
        length: u32,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> E {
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
                    text::practice::shortest_paths_reached(self.optimal, self.reached).into(),
                )
                .announce()
                .detail(
                    if self.run.untimed() {
                        text::practice::in_text(self.run.clock())
                    } else if is_best {
                        text::practice::NEW_PERSONAL_BEST.to_string()
                    } else {
                        let best = self.run.best_of_saved();
                        text::practice::best_so_far_2(&best.unwrap_or(f64::from(self.optimal)))
                    }
                    .into(),
                ),
            );
        } else if length != 0 {
            panel = panel.child(widgets::caption(self.best_line(length, cx), palette));
        }
        panel = panel.child(
            Button::new("knight-start")
                .primary()
                .large()
                .w_full()
                .icon(icon("play"))
                .label(if self.run.stage() == Stage::Over {
                    text::practice::PLAY_AGAIN
                } else {
                    text::practice::START
                })
                .loading(self.voice.waiting_to_start())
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
    use super::Drill as _;
    use super::Heard;
    use super::arrival;
    use super::heard_jump;
    use super::knight_challenge;
    use super::knight_moves;
    use kchess_contracts::calls;
    use kchess_contracts::types::RunKind;
    use kchess_contracts::types::RunSaved;
    use kchess_contracts::types::RunSummary;
    use serde_json::json;

    #[test]
    fn reaching_the_goal_says_whether_the_path_was_a_shortest_one() {
        assert_eq!(arrival(2, 2), (true, "Shortest path".into()));
        assert_eq!(arrival(1, 2), (true, "Shortest path".into()));
        assert_eq!(
            arrival(4, 2),
            (false, "Reached it in 4; the shortest was 2".into())
        );
    }

    #[test]
    fn a_square_said_is_a_jump_only_when_the_knight_reaches_it() {
        assert_eq!(heard_jump("b1", "c3"), Heard::Jump("c3".into()));
        assert_eq!(heard_jump("b1", "c4"), Heard::NotAJump("c4".into()));
        assert_eq!(heard_jump("b1", "hello"), Heard::NoSquare);
        assert_eq!(
            Heard::NotAJump("c4".into()).feedback("b1"),
            "c4 · not a knight jump from b1"
        );
        assert_eq!(Heard::Jump("c3".into()).feedback("b1"), "c3");
        assert!(Heard::NoSquare.feedback("b1").starts_with("Say a square"));
    }

    fn summary() -> RunSummary {
        serde_json::from_value(json!({
            "kind": RunKind::KnightPath, "best": {}, "recent": [], "total": 0,
        }))
        .expect("a summary")
    }

    #[gpui_kit::test]
    fn a_run_scores_shortest_paths_and_skips(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::RunSummary>(summary());
        script.answer::<calls::SaveRun>(RunSaved {
            summary: summary(),
            is_best: true,
        });
        let drill = app.with_window(|window, cx| cx.new(|cx| super::KnightPaths::new(window, cx)));
        app.cx().run_until_parked();
        let round = |drill: &mut super::KnightPaths, knight: &str, goal: &str, best: u32| {
            drill.knight = knight.into();
            drill.goal = goal.into();
            drill.best = best;
            drill.jumps = 0;
        };
        app.with_window(|_, cx| {
            drill.update(cx, |drill, cx| {
                drill.start(cx);
                round(drill, "b1", "e4", 2);
                drill.jump("b3", cx);
                assert_eq!((drill.knight_for_test(), drill.jumps), ("b1", 0), "no jump");
                drill.jump("c3", cx);
                let heard = drill.voice.hear_clearly("e4");
                drill.voice_heard(&heard, cx);
                assert_eq!(drill.knight_for_test(), drill.goal_for_test());
                assert_eq!((drill.optimal, drill.reached, drill.missed), (1, 1, 0));
                assert_eq!(drill.notice.as_deref(), Some("Shortest path"));
                assert!(drill.advance.is_some(), "the next round comes by itself");
            })
        });
        app.cx()
            .executor()
            .advance_clock(std::time::Duration::from_secs(5));
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            drill.update(cx, |drill, cx| {
                assert_eq!(drill.jumps, 0, "a new round");
                round(drill, "b1", "e4", 2);
                for square in ["a3", "c4", "d2", "d3"] {
                    let heard = drill.voice.hear_clearly(square);
                    drill.voice_heard(&heard, cx);
                }
                assert_eq!(drill.knight_for_test(), "d2", "d3 is no jump from d2");
                assert_eq!(
                    drill.voice.feedback.as_deref(),
                    Some("d3 · not a knight jump from d2")
                );
                drill.jump("e4", cx);
                assert_eq!((drill.optimal, drill.reached, drill.missed), (1, 2, 1));
                assert_eq!(
                    drill.notice.as_deref(),
                    Some("Reached it in 4; the shortest was 2")
                );
                round(drill, "b1", "e4", 2);
                drill.skip(cx);
                assert_eq!(drill.missed, 2);
                assert_eq!(
                    drill.notice.as_deref(),
                    Some("Skipped — the shortest path was 2 jumps")
                );
                drill.finish(cx);
            })
        });
        app.cx().run_until_parked();
        let saved = script.calls::<calls::SaveRun>();
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(saved[0][0]["score"], 1);
        assert_eq!(saved[0][0]["detail"], json!({ "reached": 2, "skipped": 2 }));
    }

    #[test]
    fn challenges_have_the_asked_length() {
        for _ in 0..10 {
            let (from, to, best) = knight_challenge(3, 4);
            assert_ne!(from, to);
            assert!((3..=4).contains(&best), "{from} to {to} in {best}");
        }
        assert_eq!(knight_moves("a1").len(), 2);
    }

    #[gpui_kit::test]
    fn the_best_run_names_its_difficulty_as_the_picker_does(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use kchess_ui::text::{Language, use_language_on_this_thread};
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::RunSummary>(summary());
        let drill = app.with_window(|window, cx| cx.new(|cx| super::KnightPaths::new(window, cx)));
        app.cx().run_until_parked();
        use_language_on_this_thread(Some(Language::German));
        let line = app.with_window(|_, cx| {
            drill.update(cx, |drill, _| drill.level = 1);
            drill.read(cx).best_line(60, cx)
        });
        use_language_on_this_thread(None);
        assert!(
            line.starts_with("Bestwert (Mittel · 3–4 Sprünge, "),
            "{line}"
        );
    }
}
