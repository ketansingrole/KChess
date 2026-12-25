mod draw;

use crate::loading::Epoch;
use crate::prefs::{ViewPreference, ViewPreferences};
use kchess_domain::color::ColorChoice;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{CoordinateMode, RunKind, RunRecord, RunSummary};
use kchess_ui::direction::h_flex;
use shakmaty::{Color, Square};

use super::run::{self, Drill, DrillRun, Stage, Tally};
use super::under_board::{self, SquareBox};
use crate::board::{BoardEvent, BoardState, ChessBoard, Circle};
use crate::game::STANDARD_FEN;
use crate::theme::Palette;
use crate::voice::control::{BarSpec, Control, DrillLog};
use crate::voice::{Attempt, VoiceEvent, VoiceSource};
use crate::widgets::{self, Pill, Tone};
use kchess_games::random_unit;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

const FILES: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];
const RANKS: [&str; 8] = ["1", "2", "3", "4", "5", "6", "7", "8"];
const EMPTY_FEN: &str = "8/8/8/8/8/8/8/8 w - - 0 1";
const DEFAULT_SECONDS: u32 = 30;
const FLASH: Duration = Duration::from_millis(350);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Find,
    Name,
}

const MODES: [Mode; 2] = [Mode::Find, Mode::Name];

pub(crate) fn random_square(previous: Option<&str>, allowed: Option<&[String]>) -> String {
    let mut draws: Vec<f64> = Vec::new();
    loop {
        let Some(draw) = crate::game::drawn(random_unit()) else {
            return "e4".into();
        };
        draws.push(draw);
        if let Some(square) =
            kchess_domain::training::board_vision::random_square(previous, &draws, allowed)
        {
            return square;
        }
        if draws.len() > 64 {
            return "e4".into();
        }
    }
}

fn shadowed(text: String, size: Pixels, weight: FontWeight, opacity: f32) -> impl IntoElement {
    let copy = |dx: f32, dy: f32, alpha: f32| {
        div()
            .absolute()
            .top(px(dy))
            .inset_start(px(dx))
            .text_color(kchess_ui::theme::chess::over_board_halo().opacity(alpha))
            .child(text.clone())
    };
    div()
        .relative()
        .text_size(size)
        .font_weight(weight)
        .child(copy(0., 2., 0.45))
        .child(copy(-1., 0., 0.35))
        .child(copy(1., 0., 0.35))
        .child(copy(0., -1., 0.35))
        .child(
            div()
                .relative()
                .text_color(kchess_ui::theme::chess::over_board_text().opacity(opacity))
                .child(text.clone()),
        )
}

type Toggle = (
    fn(&ViewPreferences) -> Option<bool>,
    fn(Option<bool>) -> ViewPreference,
);

fn chosen(all: &[&str], stored: &[String]) -> Vec<String> {
    let list: Vec<String> = all
        .iter()
        .filter(|item| stored.iter().any(|stored| stored == *item))
        .map(|item| (*item).to_string())
        .collect();
    if list.is_empty() {
        all.iter().map(|item| (*item).to_string()).collect()
    } else {
        list
    }
}

fn toggled(list: &[String], item: &str) -> Vec<String> {
    if !list.iter().any(|entry| entry == item) {
        let mut next = list.to_vec();
        next.push(item.to_string());
        next
    } else if list.len() > 1 {
        list.iter()
            .filter(|entry| *entry != item)
            .cloned()
            .collect()
    } else {
        list.to_vec()
    }
}

fn squares_on(files: &[String], ranks: &[String]) -> Vec<String> {
    files
        .iter()
        .flat_map(|file| ranks.iter().map(move |rank| format!("{file}{rank}")))
        .collect()
}

fn record_base(mode: Mode, spoken: bool) -> &'static str {
    match mode {
        Mode::Find => "find",
        Mode::Name if spoken => "name-voice",
        Mode::Name => "name",
    }
}

fn record_name(mode: Mode, spoken: bool) -> text::Message {
    match mode {
        Mode::Find => text::practice::FIND_THE_SQUARE,
        Mode::Name if spoken => text::audio::VOICE,
        Mode::Name => text::practice::NAME_THE_SQUARE,
    }
}

#[derive(Debug, PartialEq)]
enum Press {
    File(String),
    Square(String),
    Nothing,
}

fn pressed(pending_file: Option<&str>, key: &str) -> Press {
    if FILES.contains(&key) {
        Press::File(key.to_string())
    } else if RANKS.contains(&key)
        && let Some(file) = pending_file
    {
        Press::Square(format!("{file}{key}"))
    } else {
        Press::Nothing
    }
}

fn side_scores(summary: Option<&RunSummary>, variant: &str) -> Vec<(&'static str, Vec<f64>, f64)> {
    let runs: Vec<&RunRecord> = summary
        .iter()
        .flat_map(|summary| &summary.recent)
        .filter(|entry| entry.variant == variant)
        .collect();
    ["white", "black"]
        .into_iter()
        .filter_map(|color| {
            let mut scores: Vec<f64> = runs
                .iter()
                .filter(|entry| kchess_ui_app::runs::text(entry, "side") == Some(color))
                .map(|entry| entry.score)
                .collect();
            scores.reverse();
            if scores.is_empty() {
                return None;
            }
            let average = scores.iter().sum::<f64>() / scores.len() as f64;
            Some((color, scores, (average * 100.).round() / 100.))
        })
        .collect()
}

pub struct Coordinates {
    mode: Mode,
    run: DrillRun,
    tally: Tally,
    side: ColorChoice,
    orientation: Color,
    target: String,
    upcoming: String,
    pending_file: Option<String>,
    flash: Option<(String, bool)>,
    run_limited: bool,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    flash_timer: Option<Task<()>>,
    square_box: SquareBox,
    voice: Control,
    voice_log: DrillLog,
    run_voice: bool,
    run_epoch: Epoch,
    question: u32,
    _subscriptions: Vec<Subscription>,
}

impl Coordinates {
    #[cfg(any(test, feature = "test-support"))]
    pub fn target_for_test(&self) -> &str {
        &self.target
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Coordinates {
        crate::prefs::observe(cx, |prefs| {
            (
                prefs.coordinates_length,
                prefs.coordinates_show,
                prefs.coordinates_on_squares,
                prefs.coordinates_pieces,
                prefs.coordinates_limited,
                prefs.coordinates_files.clone(),
                prefs.coordinates_ranks.clone(),
            )
        });
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let voice = crate::voice::handle(cx);
        let (square_box, typed) = SquareBox::new(Self::typed, window, cx);
        let subscriptions = vec![
            typed,
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Select(square) = event
                    && this.mode == Mode::Find
                {
                    this.answer(&square.to_string(), cx);
                }
            }),
            cx.subscribe(&voice, |this, _, event: &VoiceEvent, cx| {
                this.voice_heard(event, cx)
            }),
            cx.observe(&voice, |this, _, cx| {
                if this.voice.ready_to_start(cx) {
                    this.start(cx);
                }
                cx.notify();
            }),
        ];
        let mut drill = Coordinates {
            mode: Mode::Find,
            run: DrillRun::loaded(RunKind::Coordinates, cx),
            tally: Tally::default(),
            side: ColorChoice::White,
            orientation: Color::White,
            target: "e4".into(),
            upcoming: "d5".into(),
            pending_file: None,
            flash: None,
            run_limited: false,
            board,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            flash_timer: None,
            square_box,
            voice: Control::new(false, cx),
            voice_log: DrillLog::default(),
            run_voice: false,
            run_epoch: Epoch::default(),
            question: 0,
            _subscriptions: subscriptions,
        };
        drill.redraw(cx);
        drill
    }

    fn length(cx: &App) -> u32 {
        crate::prefs::get(cx)
            .coordinates_length
            .unwrap_or(DEFAULT_SECONDS)
    }

    fn files(cx: &App) -> Vec<String> {
        chosen(
            &FILES,
            crate::prefs::get(cx)
                .coordinates_files
                .as_deref()
                .unwrap_or_default(),
        )
    }

    fn ranks(cx: &App) -> Vec<String> {
        chosen(
            &RANKS,
            crate::prefs::get(cx)
                .coordinates_ranks
                .as_deref()
                .unwrap_or_default(),
        )
    }

    fn allowed(cx: &App) -> Option<Vec<String>> {
        crate::prefs::get(cx)
            .coordinates_limited
            .unwrap_or(false)
            .then(|| squares_on(&Self::files(cx), &Self::ranks(cx)))
    }

    fn spoken(&self) -> bool {
        match self.run.stage() {
            Stage::Idle => self.mode == Mode::Name && self.voice.enabled,
            Stage::Running | Stage::Over => self.run_voice,
        }
    }

    fn record_variant(&self, cx: &App) -> String {
        run::record_variant(
            record_base(self.mode, self.spoken()),
            Self::length(cx),
            DEFAULT_SECONDS,
        )
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.run.running() || self.voice.holds_start(cx) {
            cx.notify();
            return;
        }
        self.run_voice = self.mode == Mode::Name && self.voice.enabled;
        self.run_epoch.invalidate();
        self.question = 0;
        self.voice.feedback = None;
        if let Some(orientation) = crate::game::drawn(kchess_games::draw_color(self.side)) {
            self.orientation = orientation;
        }
        self.tally = Tally::default();
        self.pending_file = None;
        self.run_limited = crate::prefs::get(cx).coordinates_limited.unwrap_or(false);
        let allowed = Self::allowed(cx);
        self.target = random_square(None, allowed.as_deref());
        self.upcoming = random_square(Some(&self.target), allowed.as_deref());
        self.run.begin(Self::length(cx), cx);
        self.redraw(cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn timer_count(&self) -> usize {
        usize::from(self.run.ticking()) + usize::from(self.flash_timer.is_some())
    }

    fn answer(&mut self, square: &str, cx: &mut Context<Self>) {
        if !self.run.takes_answers() {
            return;
        }
        let correct = square == self.target;
        self.flash = Some((square.to_string(), correct));
        self.flash_timer = Some(kchess_ui_app::timer::after(FLASH, cx, |this, cx| {
            this.flash = None;
            this.redraw(cx);
        }));
        self.tally.record(correct);
        if correct {
            self.question += 1;
            let allowed = Self::allowed(cx);
            self.target = std::mem::take(&mut self.upcoming);
            self.upcoming = random_square(Some(&self.target), allowed.as_deref());
            self.pending_file = None;
        } else {
            self.pending_file = None;
            crate::sound::play_at(crate::sound::Sound::LowTime, 0.5, cx);
        }
        self.redraw(cx);
    }

    fn voice_heard(&mut self, event: &VoiceEvent, cx: &mut Context<Self>) {
        if !self.voice.owns(event) || !self.run.running() || self.mode != Mode::Name {
            return;
        }
        let asked = format!("{}:{}", self.run_epoch.current(), self.question);
        let target = self.target.clone();
        let (heard, missed) = match event {
            VoiceEvent::Heard { heard, .. } => (heard, false),
            VoiceEvent::Missed { heard, .. } => (heard, true),
        };
        let square = (!missed)
            .then(|| kchess_domain::voice::spoken_square(&heard.text))
            .flatten();
        let outcome = run::judged(missed, square.as_deref(), &target);
        let attempt = Attempt {
            source: VoiceSource::Coordinates,
            heard,
            outcome,
            parsed: square.as_deref(),
            expected: Some(&target),
            fen: None,
        };
        self.voice_log.log(&attempt, &asked, cx);
        if missed {
            return;
        }
        let Some(square) = square else {
            self.voice.feedback = Some(text::practice::SAY_ONE_SQUARE_SUCH_AS_E.into());
            cx.notify();
            return;
        };
        let verdict = if square == target {
            text::practice::RIGHT
        } else {
            text::practice::TRY_AGAIN
        };
        self.voice.feedback = Some(format!("{square} · {verdict}").into());
        self.answer(&square, cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hear_for_test(&mut self, text: &str, cx: &mut Context<Self>) {
        let heard = self.voice.hear_clearly(text);
        self.voice_heard(&heard, cx);
    }

    fn typed(&mut self, square: &str, cx: &mut Context<Self>) {
        if self.mode == Mode::Name {
            self.pending_file = None;
            self.answer(square, cx);
        }
    }

    fn press(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.mode != Mode::Name || !self.run.running() {
            return;
        }
        match pressed(self.pending_file.as_deref(), key) {
            Press::File(file) => {
                self.pending_file = Some(file);
                cx.notify();
            }
            Press::Square(square) => self.answer(&square, cx),
            Press::Nothing => {}
        }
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
        let key = event.keystroke.key.to_lowercase();
        if key.len() == 1 {
            self.press(&key, cx);
        }
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        let running = self.run.running();
        self.voice.sync(
            kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Coordinate).to_vec(),
            running && self.mode == Mode::Name,
            cx,
        );
        let show_pieces = crate::prefs::get(cx).coordinates_pieces.unwrap_or(false);
        let fen = if running && !show_pieces {
            EMPTY_FEN
        } else {
            STANDARD_FEN
        };
        let orientation = if running {
            self.orientation
        } else {
            match self.side {
                ColorChoice::Black => Color::Black,
                ColorChoice::White => Color::White,
                ColorChoice::Random => self.orientation,
            }
        };
        let position = kchess_domain::rules::setup_start(
            kchess_domain::variant::Variant::Standard,
            STANDARD_FEN,
        )
        .unwrap_or_default();
        let mut state = BoardState::of(&position, orientation, None, None);
        state.fen = fen.to_string();
        let show = crate::prefs::get(cx).coordinates_show.unwrap_or(false);
        let on_squares = crate::prefs::get(cx)
            .coordinates_on_squares
            .unwrap_or(false);
        let settings = crate::settings::frontend(cx).clone();
        state.coordinates = Some(if show || on_squares {
            if settings.coordinates == CoordinateMode::None {
                CoordinateMode::Inside
            } else {
                settings.coordinates
            }
        } else {
            CoordinateMode::None
        });
        state.square_names = on_squares;
        state.blindfold = settings.blindfold;
        if running
            && self.mode != Mode::Find
            && let Ok(square) = self.target.parse::<Square>()
        {
            state.circles.push(Circle::yellow(square));
        }
        if let Some((square, correct)) = &self.flash
            && let Ok(square) = square.parse::<Square>()
        {
            state.circles.push(if *correct {
                Circle::green(square)
            } else {
                Circle::red(square)
            });
        }
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    fn side_scores(&self, cx: &App) -> Vec<(&'static str, Vec<f64>, f64)> {
        side_scores(self.run.records.summary(), &self.record_variant(cx))
    }

    fn switch(
        id: &'static str,
        label: &'static str,
        (read, write): Toggle,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let page = cx.entity().downgrade();
        widgets::switch_row(
            id,
            label,
            read(crate::prefs::get(cx)).unwrap_or(false),
            disabled,
            move |on, _, cx| {
                crate::prefs::set(cx, write(Some(*on)));
                page.update(cx, |this, cx| this.redraw(cx)).ok();
            },
        )
        .text_size(font::LARGE)
    }

    fn file_rank_row(
        &self,
        items: &'static [&'static str; 8],
        chosen: Vec<String>,
        id: &'static str,
        write: fn(Option<Vec<String>>) -> ViewPreference,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        h_flex().gap(space::XS).children(items.iter().map(|item| {
            let on = chosen.iter().any(|entry| entry == item);
            let chosen = chosen.clone();
            Button::new(SharedString::from(format!("{id}-{item}")))
                .small()
                .flex_1()
                .when(on, |button| button.primary())
                .when(!on, |button| button.outline())
                .label(*item)
                .disabled(disabled)
                .on_click(cx.listener(move |this, _, _, cx| {
                    crate::prefs::set(cx, write(Some(toggled(&chosen, item))));
                    this.redraw(cx);
                }))
        }))
    }
}

impl Drill for Coordinates {
    fn run(&mut self) -> &mut DrillRun {
        &mut self.run
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        if !self.run.end() {
            return;
        }
        self.redraw(cx);
        if self.run.untimed() || self.run_limited {
            return;
        }
        let run = run::input(
            RunKind::Coordinates,
            self.record_variant(cx),
            f64::from(self.tally.score),
            [
                ("mistakes", self.tally.mistakes.into()),
                ("accuracy", self.tally.accuracy().into()),
                (
                    "side",
                    if self.orientation == Color::White {
                        "white"
                    } else {
                        "black"
                    }
                    .into(),
                ),
            ],
        );
        self.run.save(run, cx);
    }
}

impl Render for Coordinates {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let running = self.run.running();
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(under_board::height(), window, cx);
        let prompt = (running && self.mode == Mode::Find).then(|| self.render_prompt(board_size));
        let page = cx.entity().downgrade();
        let (row, voice_line) = self.render_row(page.clone(), running, &palette, cx);
        let board_column = under_board::column(
            "coordinates-column",
            board_size,
            div()
                .relative()
                .child(crate::board::resizable(&self.board))
                .children(prompt),
            row,
            voice_line,
        );
        let modes = self.mode_pills(page.clone(), running, &palette);
        let side_pills = self.side_pills(page, running, &palette);
        let limited = crate::prefs::get(cx).coordinates_limited.unwrap_or(false);
        let length = Self::length(cx);
        let drill = self.render_drill(&palette, cx);

        let panel = widgets::side_panel(&palette)
            .id("coordinates-panel")
            .test_support()
            .overflow_y_scroll()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .when(running, |panel| {
                panel.child(drill).child(div().h(px(1.)).bg(palette.border))
            })
            .child(
                v_flex()
                    .gap(space::S)
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_label()
                                    .text_color(palette.highlighted)
                                    .child(text::practice::MODE),
                            )
                            .child(widgets::view_toggles(cx)),
                    )
                    .child(modes),
            )
            .child(run::length_picker(
                "coordinates-length",
                length,
                running,
                move |seconds, _, cx| {
                    crate::prefs::set(cx, ViewPreference::CoordinatesLength(Some(seconds)))
                },
                &palette,
            ))
            .child(run::field(
                text::practice::BOARD_FROM_THE_SIDE_OF.as_str(),
                side_pills,
                &palette,
            ));
        let mut panel = self
            .with_board_settings(panel, limited, running, cx)
            .when(!running, |panel| {
                panel.child(div().h(px(1.)).bg(palette.border))
            });
        if !running {
            panel = self.with_results(panel, length, cx);
        }
        div().size_full().child(
            self.layout
                .render("coordinates", board_column, panel, window, cx),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::Drill as _;
    use super::FILES;
    use super::Mode;
    use super::Press;
    use super::chosen;
    use super::pressed;
    use super::random_square;
    use super::record_base;
    use super::record_name;
    use super::side_scores;
    use super::squares_on;
    use super::toggled;
    use kchess_contracts::calls;
    use kchess_contracts::types::RunKind;
    use kchess_contracts::types::RunSaved;
    use kchess_contracts::types::RunSummary;
    use serde_json::json;

    #[test]
    fn a_file_then_a_rank_names_a_square() {
        assert_eq!(pressed(None, "e"), Press::File("e".into()));
        assert_eq!(
            pressed(Some("e"), "d"),
            Press::File("d".into()),
            "a new file"
        );
        assert_eq!(pressed(Some("e"), "4"), Press::Square("e4".into()));
        assert_eq!(pressed(None, "4"), Press::Nothing, "a rank alone");
        assert_eq!(pressed(Some("e"), "9"), Press::Nothing);
        assert_eq!(pressed(Some("e"), "x"), Press::Nothing);
    }

    #[test]
    fn practising_some_files_and_ranks_asks_their_squares_alone() {
        let files = vec!["a".to_string(), "h".to_string()];
        let ranks = vec!["1".to_string(), "8".to_string()];
        assert_eq!(squares_on(&files, &ranks), ["a1", "a8", "h1", "h8"]);
        assert!(squares_on(&files, &[]).is_empty());
    }

    #[test]
    fn a_spoken_run_keeps_a_best_of_its_own() {
        assert_eq!(record_base(Mode::Find, true), "find");
        assert_eq!(record_base(Mode::Name, false), "name");
        assert_eq!(record_base(Mode::Name, true), "name-voice");
    }

    fn summary(runs: &[(&str, f64, Option<&str>)]) -> RunSummary {
        let recent: Vec<serde_json::Value> = runs
            .iter()
            .enumerate()
            .map(|(id, (variant, score, side))| {
                let detail = match side {
                    Some(side) => json!({ "side": side }),
                    None => json!({}),
                };
                json!({
                    "id": id, "kind": RunKind::Coordinates, "variant": variant, "score": score,
                    "detail": detail, "playedAt": 0,
                })
            })
            .collect();
        serde_json::from_value(json!({
            "kind": RunKind::Coordinates, "best": {}, "recent": recent, "total": runs.len(),
        }))
        .expect("a summary")
    }

    #[test]
    fn each_side_scores_its_own_runs_of_the_variant() {
        let runs = summary(&[
            ("find", 12., Some("black")),
            ("find", 10., Some("white")),
            ("name", 30., Some("white")),
            ("find", 11., Some("white")),
            ("find", 9., None),
            ("find", 14., Some("white")),
        ]);
        assert_eq!(
            side_scores(Some(&runs), "find"),
            [
                ("white", vec![14., 11., 10.], 11.67),
                ("black", vec![12.], 12.)
            ]
        );
        assert!(side_scores(Some(&runs), "find-60s").is_empty());
        assert!(side_scores(None, "find").is_empty());
    }

    #[gpui_kit::test]
    fn a_run_scores_each_square_named_and_saves_its_score(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::RunSummary>(summary(&[]));
        script.answer::<calls::SaveRun>(RunSaved {
            summary: summary(&[("name", 2., Some("white"))]),
            is_best: true,
        });
        let drill = app.with_window(|window, cx| cx.new(|cx| super::Coordinates::new(window, cx)));
        app.cx().run_until_parked();
        app.with_window(|_, cx| {
            drill.update(cx, |drill, cx| {
                drill.mode = Mode::Name;
                drill.press("e", cx);
                assert_eq!(drill.pending_file, None, "no run, no answer");
                drill.start(cx);
                assert!(drill.run.running());
                assert_ne!(drill.target, drill.upcoming, "the next square is another");
                let target = drill.target.clone();
                let upcoming = drill.upcoming.clone();
                let (file, rank) = target.split_at(1);
                drill.press(file, cx);
                assert_eq!(drill.pending_file.as_deref(), Some(file));
                drill.press(rank, cx);
                assert_eq!((drill.tally.score, drill.tally.mistakes), (1, 0));
                assert_eq!(drill.target, upcoming, "the next square is asked");
                assert_eq!(drill.pending_file, None);
                let wrong = if drill.target == "a1" { "h8" } else { "a1" };
                drill.typed(wrong, cx);
                assert_eq!((drill.tally.score, drill.tally.mistakes), (1, 1));
                assert_eq!(drill.target, upcoming, "a wrong square asks again");
                let spoken = drill.target.clone();
                drill.hear_for_test(&spoken, cx);
                assert_eq!(
                    (drill.tally.score, drill.tally.mistakes),
                    (2, 1),
                    "said aloud"
                );
                drill.hear_for_test("hello", cx);
                assert_eq!(
                    (drill.tally.score, drill.tally.mistakes),
                    (2, 1),
                    "no square"
                );
                drill.finish(cx);
                assert!(!drill.run.running());
            })
        });
        app.cx().run_until_parked();
        let saved = script.calls::<calls::SaveRun>();
        assert_eq!(saved.len(), 1, "{saved:?}");
        assert_eq!(saved[0][0]["variant"], "name");
        assert_eq!(saved[0][0]["kind"], json!(RunKind::Coordinates));
        app.with_window(|_, cx| {
            let drill = drill.read(cx);
            assert!(drill.run.is_best(), "the core's answer is kept");
            assert_eq!(drill.side_scores(cx).len(), 1);
        });
    }

    #[test]
    fn random_squares_never_repeat_and_stay_allowed() {
        let allowed = vec!["a1".to_string(), "b2".to_string()];
        for _ in 0..20 {
            let square = random_square(Some("a1"), Some(&allowed));
            assert_eq!(square, "b2");
        }
        assert_eq!(random_square(None, None).len(), 2);
    }

    #[test]
    fn at_least_one_file_stays_chosen() {
        let all = chosen(&FILES, &[]);
        assert_eq!(all.len(), 8);
        let one = vec!["c".to_string()];
        assert_eq!(toggled(&one, "c"), one);
        assert_eq!(toggled(&one, "d"), vec!["c", "d"]);
    }

    #[gpui_kit::test]
    fn the_drill_speaks_the_chosen_language(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        use kchess_ui::text::{Language, use_language_on_this_thread};
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script.answer::<calls::RunSummary>(summary(&[]));
        let drill = app.with_window(|window, cx| cx.new(|cx| super::Coordinates::new(window, cx)));
        app.cx().run_until_parked();
        use_language_on_this_thread(Some(Language::German));
        let (target, said) = app.with_window(|_, cx| {
            drill.update(cx, |drill, cx| {
                drill.mode = Mode::Name;
                drill.start(cx);
                let target = drill.target.clone();
                drill.hear_for_test(&target, cx);
                (target, drill.voice.feedback.clone())
            })
        });
        let names = [(Mode::Find, false), (Mode::Name, false), (Mode::Name, true)]
            .map(|(mode, spoken)| record_name(mode, spoken).text());
        use_language_on_this_thread(None);
        assert_eq!(said, Some(format!("{target} · richtig").into()));
        assert_eq!(names, ["Finde das Feld", "Benenne das Feld", "Stimme"]);
    }
}
