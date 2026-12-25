use crate::loading::{Epoch, Turn};
use kchess_contracts::calls;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{
    LocalLadderQuery, LocalLadderQueryFields, RunKind, RunRecord, RunSaved,
};
use kchess_domain::training::data::data;
use kchess_domain::training::rush::{
    RushChoice, RushConfig, RushEnd, RushVariant, combo_progress, format_run_clock,
};
use kchess_games::controller::{Controller as _, SessionId};
use kchess_games::rush::{RushContext, RushController, RushEffect, RushInput};
use kchess_ui::direction::h_flex;
use kchess_ui_app::runs::Records;

use super::stats::PuzzleStats;
use crate::core::AppCore;
use crate::game::puzzle::PuzzleStatus;
use crate::puzzle_board::{PuzzleBoard, PuzzleBoardEvent};
use crate::theme::{Palette, Tint, radii, tint};
use crate::widgets::{self, KeyboardFocus as _, Tone};
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

static RUNS: AtomicU64 = AtomicU64::new(1);

const OPPONENT_REPLY: Duration = Duration::from_millis(250);
const PAUSE_AFTER_SOLVE: Duration = Duration::from_millis(250);
const PAUSE_AFTER_MISS: Duration = Duration::from_millis(750);
const BONUS_SHOWN: Duration = Duration::from_millis(1200);

fn runs() -> (
    &'static BTreeMap<RushChoice, RushConfig>,
    &'static [RushChoice],
) {
    (&data().rush_configs, &data().rush_choices)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RushAction {
    Start,
    Skip,
    End,
    Again,
    Back,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Menu,
    Loading,
    Running,
    Over,
}

pub(crate) struct PuzzleRush {
    configs: &'static BTreeMap<RushChoice, RushConfig>,
    choices: &'static [RushChoice],
    choice: RushChoice,
    pub(crate) stage: Stage,
    error: Option<kchess_contracts::said::Said>,
    run: Option<RushController>,
    clock: Instant,
    summaries: BTreeMap<RunKind, Records>,
    saved: Option<RunSaved>,
    bonus: Option<f64>,
    generation: Epoch,
    board: Entity<PuzzleBoard>,
    layout: PlayLayout,
    timers: Vec<Task<()>>,
    stats: Entity<PuzzleStats>,
    _subscriptions: Vec<Subscription>,
}

impl PuzzleRush {
    pub(crate) fn new(
        stats: Entity<PuzzleStats>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PuzzleRush {
        let (configs, choices) = runs();
        let board = cx.new(|cx| {
            let mut board = PuzzleBoard::new(false, window, cx);
            board.for_runs(OPPONENT_REPLY);
            board
        });
        let subscriptions = vec![
            cx.subscribe(
                &board,
                |this, _, event: &PuzzleBoardEvent, cx| match event {
                    PuzzleBoardEvent::Move { correct, .. } => {
                        this.step(RushInput::Moved { correct: *correct }, cx)
                    }
                    PuzzleBoardEvent::Done => this.on_done(cx),
                    PuzzleBoardEvent::Outcome { .. } | PuzzleBoardEvent::Next => {}
                },
            ),
            cx.observe(&board, |_, _, cx| cx.notify()),
            cx.observe(&stats, |_, _, cx| cx.notify()),
        ];
        let mut rush = PuzzleRush {
            configs,
            choices,
            choice: RushChoice::Storm,
            stage: Stage::Menu,
            error: None,
            run: None,
            clock: Instant::now(),
            summaries: BTreeMap::new(),
            saved: None,
            bonus: None,
            generation: Epoch::default(),
            board,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            timers: Vec::new(),
            stats,
            _subscriptions: subscriptions,
        };
        rush.load_summaries(cx);
        rush
    }

    fn config(&self) -> Option<&'static RushConfig> {
        self.configs.get(&self.choice)
    }

    fn title_of(&self, key: RushChoice) -> String {
        self.configs
            .get(&key)
            .map_or(key.as_str(), |config| config.title.as_str())
            .to_string()
    }

    fn load_summaries(&mut self, cx: &mut Context<Self>) {
        for kind in [RunKind::Storm, RunKind::Streak, RunKind::Rush] {
            self.summaries.entry(kind).or_default().load(
                kind,
                "puzzles",
                move |this: &mut Self| this.records(kind),
                cx,
            );
        }
    }

    fn records(&mut self, kind: RunKind) -> &mut Records {
        self.summaries.entry(kind).or_default()
    }

    fn best_of(&self, key: RushChoice) -> Option<f64> {
        let config = self.configs.get(&key)?;
        self.summaries
            .get(&RunKind::from(config.mode))?
            .best(config.variant.as_str())
    }

    fn stop_timers(&mut self) {
        self.generation.invalidate();
        self.timers.clear();
        self.bonus = None;
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let Some(config) = self.config() else {
            return;
        };
        self.stop_timers();
        let generation = self.generation.current();
        self.error = None;
        self.stage = Stage::Loading;
        cx.notify();
        let ladder = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::LocalLadder {
                query: LocalLadderQuery::new(LocalLadderQueryFields {
                    from: config.ladder.from as u32,
                    to: config.ladder.to as u32,
                    count: config.ladder.count as u32,
                })?,
            })
        }));
        cx.spawn(async move |this, cx| {
            let ladder = ladder.await;
            this.update(cx, |this, cx| {
                if !this.generation.is_current(generation) {
                    return;
                }
                let ladder = match ladder {
                    Ok(ladder) if ladder.len() >= 10 => ladder,
                    Ok(_) => {
                        this.error = Some(text::puzzles::THE_PUZZLE_DATABASE_IS_TOO_SMALL.into());
                        this.stage = Stage::Menu;
                        cx.notify();
                        return;
                    }
                    Err(cause) => {
                        this.error = Some(kchess_ui_app::loading::failed("puzzle-rush", &cause));
                        this.stage = Stage::Menu;
                        cx.notify();
                        return;
                    }
                };
                let session = SessionId::new(RUNS.fetch_add(1, Ordering::Relaxed));
                let now = this.now();
                this.run = Some(RushController::new(session, config.clone(), ladder, now));
                this.saved = None;
                this.stage = Stage::Running;
                this.step(RushInput::Begin, cx);
                if config.duration_ms.is_some() {
                    this.run_clock(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64() * 1000.
    }

    fn step(&mut self, input: RushInput, cx: &mut Context<Self>) {
        let context = RushContext { now: self.now() };
        let Some(run) = self.run.as_mut().filter(|_| self.stage == Stage::Running) else {
            return;
        };
        for issued in run.step(input, &context).effects {
            self.perform(issued.effect, cx);
        }
        cx.notify();
    }

    fn perform(&mut self, effect: RushEffect, cx: &mut Context<Self>) {
        match effect {
            RushEffect::Show(puzzle) => self.board.update(cx, |board, cx| {
                board.start(*puzzle, None, cx);
                board.set_frozen(false, cx);
            }),
            RushEffect::Pause { after, solved } => {
                self.board
                    .update(cx, |board, cx| board.set_frozen(true, cx));
                let pause = if solved {
                    PAUSE_AFTER_SOLVE
                } else {
                    PAUSE_AFTER_MISS
                };
                self.after(pause, cx, move |this, cx| {
                    this.step(RushInput::Next { after }, cx)
                });
            }
            RushEffect::Bonus(bonus) => {
                self.bonus = Some(bonus);
                self.after(BONUS_SHOWN, cx, |this, cx| {
                    this.bonus = None;
                    cx.notify();
                });
            }
            RushEffect::LowTime => crate::sound::play(crate::sound::Sound::LowTime, cx),
            RushEffect::Ended => self.run_ended(cx),
        }
    }

    fn after(
        &mut self,
        wait: Duration,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let generation = self.generation.current();
        self.timers
            .push(kchess_ui_app::timer::after(wait, cx, move |this, cx| {
                if this.generation.is_current(generation) {
                    then(this, cx);
                }
            }));
    }

    fn run_clock(&mut self, cx: &mut Context<Self>) {
        let generation = self.generation.current();
        self.timers.push(crate::timer::every(
            crate::timer::TICK,
            cx,
            move |this, cx| {
                if !this.generation.is_current(generation) || this.stage != Stage::Running {
                    return false;
                }
                this.step(RushInput::Tick, cx);
                true
            },
        ));
    }

    pub(crate) fn running(&self) -> bool {
        self.stage == Stage::Running
    }

    fn on_done(&mut self, cx: &mut Context<Self>) {
        let solved = self.board.read(cx).status() == PuzzleStatus::Solved;
        self.step(RushInput::Done { solved }, cx);
    }

    fn run_ended(&mut self, cx: &mut Context<Self>) {
        self.stop_timers();
        let generation = self.generation.current();
        self.stage = Stage::Over;
        self.board
            .update(cx, |board, cx| board.set_frozen(true, cx));
        let (Some(config), Some(ended)) = (self.config(), &self.run) else {
            return;
        };
        let kind = RunKind::from(config.mode);
        let state = ended.state();
        let run = kchess_ui_app::runs::input(
            kind,
            config.variant.as_str(),
            state.score,
            [
                ("moves", state.moves.into()),
                ("mistakes", state.mistakes.into()),
                ("accuracy", state.accuracy().into()),
                ("maxCombo", state.max_combo.into()),
                ("highest", state.highest.into()),
                ("seconds", (ended.elapsed() / 1000.).round().into()),
            ],
        );
        self.records(kind).save(
            run,
            "rush",
            move |this: &mut Self| this.records(kind),
            move |this, saved, cx| {
                this.run_saved(generation, saved.map_err(|cause| cause.said), cx)
            },
            cx,
        );
        cx.notify();
    }

    fn run_saved(
        &mut self,
        generation: Turn,
        saved: Result<RunSaved, kchess_contracts::said::Said>,
        cx: &mut Context<Self>,
    ) {
        if !self.generation.is_current(generation) {
            return;
        }
        match saved {
            Ok(saved) => self.saved = Some(saved),
            Err(message) => self.error = Some(message),
        }
        cx.notify();
    }

    fn clock_text(ms: f64) -> String {
        format_run_clock(ms)
    }

    fn render_choice(
        &self,
        key: RushChoice,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let chosen = key == self.choice;
        let best = self.best_of(key);
        v_flex()
            .id(SharedString::from(format!("rush-{}", key.as_str())))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(self.title_of(key))
            .aria_selected(chosen)
            .min_w(px(150.))
            .flex_1()
            .gap(space::XXS)
            .px(space::M)
            .py(space::S)
            .rounded(radii::BOX)
            .border_1()
            .text_size(font::BODY)
            .cursor_pointer()
            .when(chosen, |choice| {
                choice
                    .border_color(palette.primary)
                    .bg(tint(palette.primary, Tint::Faint))
            })
            .when(!chosen, |choice| {
                choice.border_color(palette.border).bg(palette.bg)
            })
            .when(self.stage == Stage::Menu, |choice| {
                choice.on_click(cx.listener(move |this, _, _, cx| {
                    this.choice = key;
                    cx.notify();
                }))
            })
            .child(
                h_flex()
                    .gap(space::S_NUDGE)
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.title_of(key)),
                    )
                    .children(self.configs.get(&key).map(|config| {
                        widgets::info_tip(
                            SharedString::from(format!("rush-about-{}", key.as_str())),
                            config.rules.clone(),
                            palette,
                        )
                    })),
            )
            .children(best.map(|best| widgets::caption(text::puzzles::best_2(&best), palette)))
    }

    fn render_recent(&self, kind: RunKind, title: &str, palette: &Palette) -> Option<Div> {
        let mode = kind.as_str();
        let recent: Vec<RunRecord> = self
            .summaries
            .get(&kind)
            .and_then(Records::summary)
            .map(|summary| summary.recent.iter().take(6).cloned().collect())
            .unwrap_or_default();
        (!recent.is_empty()).then(|| {
            let cell = |text: String, width: f32| div().w(px(width)).child(text);
            v_flex()
                .gap(space::XS)
                .mt(space::M)
                .child(widgets::heading(
                    text::puzzles::your_recent_runs(mode),
                    palette,
                ))
                .child(
                    h_flex()
                        .text_size(font::CAPTION)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(div().flex_1().child(text::settings::WHEN.heading()))
                        .child(cell(text::puzzles::KIND.heading().into(), 90.))
                        .child(cell(text::puzzles::SCORE.heading().into(), 60.))
                        .child(cell(text::puzzles::ACCURACY.heading().into(), 80.)),
                )
                .children(recent.iter().map(|run| {
                    let when = crate::dates::local_format(
                        run.played_at as f64,
                        kchess_ui::locale::Form::DateTime,
                    );
                    let variant = run.variant.as_str();
                    let standard = RushVariant::from_key(variant) == Some(RushVariant::Standard);
                    h_flex()
                        .py(space::XS)
                        .text_size(font::BODY)
                        .border_t_1()
                        .border_color(palette.border)
                        .child(div().flex_1().child(when))
                        .child(cell(
                            if standard {
                                title.to_string()
                            } else {
                                variant.to_string()
                            },
                            90.,
                        ))
                        .child(cell(run.score.to_string(), 60.))
                        .child(cell(
                            kchess_ui_app::runs::number(run, "accuracy")
                                .map_or_else(|| "—".into(), |accuracy| format!("{accuracy}%")),
                            80.,
                        ))
                }))
        })
    }

    fn with_running<E: ParentElement>(
        &self,
        mut panel: E,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> E {
        let Some(run) = &self.run else {
            return panel;
        };
        let config = self.config();
        let state = run.state();
        let combo_on = config.is_some_and(|config| config.combo);
        let left = state.time_left_ms;
        let low = left.is_some_and(|left| left < 10_000.);
        let hud = h_flex()
            .justify_between()
            .items_end()
            .children(left.map(|left| {
                crate::widgets::timer(Self::clock_text(left), px(32.)).text_color(if low {
                    palette.error
                } else {
                    palette.highlighted
                })
            }))
            .child(
                h_flex()
                    .gap(space::S)
                    .items_baseline()
                    .child(div().text_display().child(state.score.to_string()))
                    .child(
                        div()
                            .text_color(palette.text_muted)
                            .child(text::puzzles::SOLVED_3),
                    ),
            );
        let combo = combo_on.then(|| {
            let progress = combo_progress(state.combo);
            v_flex()
                .gap(space::XS)
                .child(
                    h_flex()
                        .justify_between()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child(text::puzzles::COMBO)
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .child(state.combo.to_string()),
                        ),
                )
                .child(widgets::progress_bar(
                    "rush-progress",
                    Some(progress as f32),
                    palette,
                ))
        });
        let strikes = config
            .and_then(|config| config.strikes)
            .filter(|strikes| *strikes > 1.)
            .map(|strikes| strikes_row(strikes, state.mistakes, palette));
        let rating = run.puzzle().map(|puzzle| puzzle.rating).unwrap_or_default();
        let skips = state.skips_left;
        panel = panel
            .child(hud)
            .children(combo)
            .children(strikes)
            .child(widgets::hint(
                text::puzzles::puzzle_rating(run.index() + 1, &rating),
                palette,
            ))
            .child(
                h_flex()
                    .gap(space::S)
                    .when(config.is_some_and(|config| config.skips > 0.), |row| {
                        row.child(
                            Button::new("rush-skip")
                                .outline()
                                .icon(icon("skip-forward"))
                                .label(text::puzzles::skip(&skips))
                                .disabled(!run.can_skip())
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.step(RushInput::Skip, cx)),
                                ),
                        )
                    })
                    .child(
                        Button::new("rush-end")
                            .outline()
                            .icon(icon("flag"))
                            .label(text::puzzles::END_RUN)
                            .on_click(cx.listener(|this, _, _, cx| this.step(RushInput::End, cx))),
                    ),
            );
        panel
    }

    fn with_result<E: ParentElement>(
        &self,
        mut panel: E,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> E {
        let Some(run) = &self.run else {
            return panel;
        };
        let config = self.config();
        let state = run.state();
        let combo_on = config.is_some_and(|config| config.combo);
        let best = self.saved.as_ref().is_some_and(|saved| saved.is_best);
        let over = match state.over {
            Some(RushEnd::Time) => text::puzzles::TIMES_UP.to_string(),
            Some(RushEnd::Strikes) if config.and_then(|config| config.strikes) == Some(1.) => {
                text::puzzles::STREAK_OVER.into()
            }
            Some(RushEnd::Strikes) => text::puzzles::OUT_OF_STRIKES.into(),
            Some(RushEnd::Complete) => text::puzzles::EVERY_PUZZLE_CLEARED.into(),
            Some(RushEnd::Ended) | None => text::puzzles::RUN_ENDED.into(),
        };
        let detail = if best {
            text::puzzles::NEW_PERSONAL_BEST.to_string()
        } else if self.saved.is_some() {
            text::puzzles::SAVED_ON_THIS_COMPUTER.into()
        } else if let Some(error) = &self.error {
            text::puzzles::not_saved(text::said(error))
        } else {
            text::puzzles::SAVING.into()
        };
        let accuracy = state.accuracy();
        let highest = state.highest;
        panel = panel
            .child(
                widgets::StatusBanner::new(
                    if best { Tone::Win } else { Tone::Plain },
                    if best { icon("trophy") } else { icon("flag") },
                    over.into(),
                )
                .announce()
                .enter()
                .detail(detail.into()),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(space::M)
                    .child(result_figure(
                        text::puzzles::SCORE.as_str(),
                        state.score.to_string(),
                        palette,
                    ))
                    .child(result_figure(
                        text::puzzles::MOVES_2.as_str(),
                        state.moves.to_string(),
                        palette,
                    ))
                    .child(result_figure(
                        text::puzzles::ACCURACY.as_str(),
                        format!("{accuracy}%"),
                        palette,
                    ))
                    .when(combo_on, |row| {
                        row.child(result_figure(
                            text::puzzles::BEST_COMBO.as_str(),
                            state.max_combo.to_string(),
                            palette,
                        ))
                    })
                    .child(result_figure(
                        text::puzzles::HARDEST_SOLVED.as_str(),
                        if highest > 0. {
                            highest.to_string()
                        } else {
                            "—".into()
                        },
                        palette,
                    ))
                    .child(result_figure(
                        text::puzzles::TIME.as_str(),
                        Self::clock_text(run.elapsed()),
                        palette,
                    )),
            )
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        Button::new("rush-again")
                            .primary()
                            .icon(icon("rotate-ccw"))
                            .label(text::puzzles::PLAY_AGAIN)
                            .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
                    )
                    .child(
                        Button::new("rush-back")
                            .outline()
                            .label(text::GO_BACK)
                            .on_click(cx.listener(|this, _, _, cx| this.act(RushAction::Back, cx))),
                    ),
            );
        panel
    }

    fn render_menu(
        &self,
        storm: AnyElement,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let config = self.config();
        let db_ready = cx
            .global::<crate::puzzle_db::PuzzleDbHandle>()
            .0
            .read(cx)
            .installed(cx);
        let choices = h_flex().flex_wrap().gap(space::S).children(
            self.choices
                .iter()
                .map(|key| self.render_choice(*key, palette, cx)),
        );
        let kind = config.map_or(RunKind::Storm, |config| RunKind::from(config.mode));
        let title = config
            .map(|config| config.title.clone())
            .unwrap_or_default();
        let recent_table = self.render_recent(kind, &title, palette);
        let play = widgets::card(palette)
            .flex_1()
            .min_w(px(320.))
            .gap(space::M)
            .child(widgets::heading(text::puzzles::PLAY_A_RUN, palette))
            .child(choices)
            .child(
                div()
                    .text_size(font::BODY)
                    .line_height(relative(1.55))
                    .text_color(palette.toned)
                    .child(
                        config
                            .map(|config| config.rules.clone())
                            .unwrap_or_default(),
                    ),
            )
            .children(self.error.as_ref().map(|error| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(text::said(error))
            }))
            .child(
                h_flex().child(
                    Button::new("rush-start")
                        .primary()
                        .large()
                        .icon(icon("play"))
                        .label(text::puzzles::start(&title))
                        .loading(self.stage == Stage::Loading)
                        .disabled(!db_ready || self.stage == Stage::Loading)
                        .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
                ),
            )
            .when(!db_ready, |card| {
                card.child(crate::puzzle_db::card(false, cx, palette))
            })
            .children(recent_table);
        let stacked = kchess_ui_nav::size_class::SizeClass::of_page(window).is_compact();
        div()
            .id("puzzle-rush")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .child(
                if stacked {
                    v_flex()
                } else {
                    h_flex().items_start()
                }
                .gap(space::XL)
                .px(kchess_ui_nav::play_layout::side_padding(window))
                .pt(space::XL)
                .pb(kchess_ui_nav::play_layout::PAGE_BOTTOM)
                .child(play)
                .child(div().flex_1().min_w(px(300.)).child(storm)),
            )
            .into_any_element()
    }

    fn render_run(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let config = self.config();
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(self.board.read(cx).around(), window, cx);
        let board_column = div()
            .relative()
            .w(board_size)
            .flex_none()
            .child(self.board.clone())
            .children(self.bonus.map(|bonus| {
                div()
                    .absolute()
                    .top(px(12.))
                    .inset_end(px(12.))
                    .px(space::M)
                    .py(space::XS)
                    .rounded_full()
                    .bg(palette.primary)
                    .text_color(palette.inverted)
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!("+{}s", bonus / 1000.))
            }));
        let title = config
            .map(|config| config.title.clone())
            .unwrap_or_default();
        let panel = widgets::side_panel(palette)
            .id("rush-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(widgets::heading(title, palette));
        let panel = if self.stage == Stage::Running {
            self.with_running(panel, palette, cx)
        } else {
            self.with_result(panel, palette, cx)
        };
        self.layout
            .render("puzzle-rush-run", board_column, panel, window, cx)
            .into_any_element()
    }

    fn render_stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = *cx.global::<Palette>();
        match self.stage {
            Stage::Menu | Stage::Loading => {
                let storm = PuzzleStats::storm_panel(&self.stats, cx, &palette);
                self.render_menu(storm, window, cx, &palette)
            }
            Stage::Running | Stage::Over => self.render_run(window, cx, &palette),
        }
    }

    pub(crate) fn actions(&self, cx: &App) -> Vec<RushAction> {
        match self.stage {
            Stage::Menu => {
                let ready = cx
                    .global::<crate::puzzle_db::PuzzleDbHandle>()
                    .0
                    .read(cx)
                    .installed(cx);
                if ready {
                    vec![RushAction::Start]
                } else {
                    Vec::new()
                }
            }
            Stage::Loading => Vec::new(),
            Stage::Running => {
                let mut actions = Vec::new();
                if self.run.as_ref().is_some_and(RushController::can_skip) {
                    actions.push(RushAction::Skip);
                }
                actions.push(RushAction::End);
                actions
            }
            Stage::Over => vec![RushAction::Again, RushAction::Back],
        }
    }

    pub(crate) fn act(&mut self, action: RushAction, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            RushAction::Start | RushAction::Again => self.start(cx),
            RushAction::Skip => self.step(RushInput::Skip, cx),
            RushAction::End => self.step(RushInput::End, cx),
            RushAction::Back => {
                self.stage = Stage::Menu;
                cx.notify();
            }
        }
    }

    pub(crate) fn leave(&mut self, cx: &mut Context<Self>) {
        if self.stage == Stage::Loading {
            self.stop_timers();
            self.stage = Stage::Menu;
            cx.notify();
        }
        self.step(RushInput::End, cx);
    }
}

fn strikes_row(strikes: f64, mistakes: f64, palette: &Palette) -> Div {
    let (strikes, used) = (strikes as u64, mistakes as u64);
    h_flex()
        .gap(space::S)
        .children((0..strikes).map(|slot| {
            if slot < used {
                icon("circle-x")
                    .size(icon_size::LARGE)
                    .text_color(palette.error)
            } else {
                icon("circle")
                    .size(icon_size::LARGE)
                    .text_color(palette.text_muted)
            }
        }))
        .child(widgets::caption(text::puzzles::STRIKES, palette))
}

fn result_figure(label: &str, value: String, palette: &Palette) -> Div {
    v_flex()
        .min_w(px(100.))
        .child(widgets::caption(label.to_string(), palette))
        .child(div().text_heading().child(value))
}

impl Render for PuzzleRush {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_stage(window, cx)
    }
}
