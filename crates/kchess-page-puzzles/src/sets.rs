use std::time::{Duration, Instant};

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{Disableable as _, IndexPath, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::CoreError;
use kchess_contracts::calls;
use kchess_contracts::check::PuzzleSetId;
use kchess_contracts::said::Said;
use kchess_contracts::types::{
    LocalPuzzleQuery, LocalPuzzleQueryFields, Puzzle, PuzzleSet, PuzzleSetAnswer,
    PuzzleSetAnswerFields, PuzzleSetRound,
};
use kchess_domain::training::rush::format_run_clock;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_app::loading::Loading;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

use super::themes::{Theme, ThemeChoices, theme_choices, theme_name};
use super::{AUTO_NEXT_DELAY, status_panel};
use crate::core::AppCore;
use crate::puzzle_board::{PuzzleBoard, PuzzleBoardEvent};
use crate::theme::Palette;
use crate::widgets::{self, Tone};

const SIZES: [u32; 4] = [50, 100, 200, 300];
const RATINGS: [(Option<u32>, Option<u32>); 6] = [
    (None, None),
    (None, Some(999)),
    (Some(1000), Some(1399)),
    (Some(1400), Some(1799)),
    (Some(1800), Some(2199)),
    (Some(2200), None),
];
const LONGEST: Duration = Duration::from_secs(10 * 60);

fn rating_label(range: (Option<u32>, Option<u32>)) -> String {
    match range {
        (None, None) => text::puzzles::ANY_RATING.to_string(),
        (None, Some(max)) => text::puzzles::below_rating((max + 1).to_string()),
        (Some(min), None) => text::puzzles::rating_and_up(min.to_string()),
        (Some(min), Some(max)) => format!("{min}–{max}"),
    }
}

#[derive(Default)]
struct Stopwatch {
    before: Duration,
    since: Option<Instant>,
}

impl Stopwatch {
    fn started() -> Stopwatch {
        Stopwatch {
            before: Duration::ZERO,
            since: Some(Instant::now()),
        }
    }

    fn spent(&self) -> Duration {
        let running = self.since.map(|since| since.elapsed()).unwrap_or_default();
        (self.before + running).min(LONGEST)
    }

    fn pause(&mut self) {
        self.before = self.spent();
        self.since = None;
    }

    fn resume(&mut self) {
        self.since.get_or_insert_with(Instant::now);
    }
}

enum Answer {
    Awaited,
    Saving(PuzzleSetAnswerFields),
    Unsaved(PuzzleSetAnswerFields, Said),
    Saved,
}

struct Playing {
    set: PuzzleSet,
    round: u32,
    puzzles: Vec<Puzzle>,
    clock: Stopwatch,
    answer: Answer,
    next_wanted: bool,
}

impl Playing {
    fn round_over(&self) -> bool {
        self.set.round() != self.round
    }
}

pub(crate) struct PuzzleSets {
    sets: Vec<PuzzleSet>,
    listed: Loading,
    opened: Loading,
    asked: Option<String>,
    changing: Loading,
    playing: Option<Playing>,
    board: Entity<PuzzleBoard>,
    themes: Vec<Theme>,
    theme: Entity<SelectState<ThemeChoices>>,
    rating: usize,
    size: u32,
    layout: PlayLayout,
    timer: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl PuzzleSets {
    pub(crate) fn new(
        themes: Vec<Theme>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PuzzleSets {
        let board = cx.new(|cx| {
            let mut board = PuzzleBoard::new(true, window, cx);
            board.take_next();
            board
        });
        let theme = cx.new(|cx| {
            kchess_ui::relabel::select(theme_choices, Some(IndexPath::default()), window, cx)
                .searchable(true)
        });
        let puzzle_db = cx.global::<crate::puzzle_db::PuzzleDbHandle>().0.clone();
        let subscriptions = vec![
            cx.subscribe(
                &board,
                |this, _, event: &PuzzleBoardEvent, cx| match event {
                    PuzzleBoardEvent::Outcome { win, .. } => this.answered(*win, cx),
                    PuzzleBoardEvent::Done => this.done(cx),
                    PuzzleBoardEvent::Next => this.next(cx),
                    PuzzleBoardEvent::Move { .. } => {}
                },
            ),
            cx.observe(&board, |_, _, cx| cx.notify()),
            cx.observe(&puzzle_db, |_, _, cx| cx.notify()),
        ];
        PuzzleSets {
            sets: Vec::new(),
            listed: Loading::default(),
            opened: Loading::default(),
            asked: None,
            changing: Loading::default(),
            playing: None,
            board,
            themes,
            theme,
            rating: 0,
            size: 100,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            timer: None,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn shown(&mut self, cx: &mut Context<Self>) {
        if let Some(playing) = &mut self.playing {
            if matches!(playing.answer, Answer::Awaited) {
                playing.clock.resume();
            }
            return;
        }
        let sets = cx.global::<AppCore>().lookup(calls::PuzzleSets {});
        self.listed.load(
            cx,
            "puzzles",
            |this| &mut this.listed,
            sets,
            |this, sets, _| {
                if let Ok(sets) = sets {
                    this.sets = sets;
                }
            },
        );
    }

    pub(crate) fn leave(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        if let Some(playing) = &mut self.playing {
            playing.clock.pause();
        }
        if self.playing.as_ref().is_some_and(Playing::round_over) {
            self.stop(cx);
        }
    }

    pub(crate) fn shown_board(&self) -> Option<(Entity<PuzzleBoard>, bool)> {
        let playing = self.playing.as_ref().filter(|it| !self.finished(it))?;
        Some((
            self.board.clone(),
            !matches!(playing.answer, Answer::Awaited),
        ))
    }

    fn finished(&self, playing: &Playing) -> bool {
        playing.round_over() && playing.next_wanted
    }

    fn make(&mut self, cx: &mut Context<Self>) {
        let (min_rating, max_rating) = RATINGS[self.rating];
        let theme = self
            .theme
            .read(cx)
            .selected_value()
            .map(ToString::to_string);
        let size = self.size;
        let made = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::PuzzleSetMake {
                id: PuzzleSetId::new(kchess_ui_app::saves::key())?,
                query: LocalPuzzleQuery::new(LocalPuzzleQueryFields {
                    theme,
                    min_rating,
                    max_rating,
                    count: size,
                })?,
            })
        }));
        self.changing.load(
            cx,
            "puzzles",
            |this| &mut this.changing,
            made,
            |this, made, cx| {
                if let Ok(set) = made {
                    this.sets.insert(0, set.clone());
                    this.play(set, cx);
                }
            },
        );
    }

    fn delete(&mut self, id: String, cx: &mut Context<Self>) {
        let deleted = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::PuzzleSetDelete {
                id: PuzzleSetId::new(id.clone())?,
            })
        }));
        self.changing.load(
            cx,
            "puzzles",
            |this| &mut this.changing,
            deleted,
            move |this, deleted, _| {
                if deleted.is_ok() {
                    this.sets.retain(|set| set.id != id);
                }
            },
        );
    }

    fn play(&mut self, set: PuzzleSet, cx: &mut Context<Self>) {
        let id = set.id.clone();
        self.asked = Some(id.clone());
        let puzzles = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PuzzleSetPuzzles {
                id: PuzzleSetId::new(id)?,
            })
        }));
        self.opened.load(
            cx,
            "puzzles",
            |this| &mut this.opened,
            puzzles,
            |this, puzzles, cx| {
                if let Ok(puzzles) = puzzles {
                    this.start_round(set, puzzles, cx);
                }
            },
        );
    }

    fn try_again(&mut self, cx: &mut Context<Self>) {
        if self.listed.error().is_some() {
            return self.shown(cx);
        }
        let asked = self
            .sets
            .iter()
            .find(|set| Some(&set.id) == self.asked.as_ref());
        match asked.cloned() {
            Some(set) => self.play(set, cx),
            None => self.opened.clear_error(),
        }
        cx.notify();
    }

    fn start_round(&mut self, set: PuzzleSet, puzzles: Vec<Puzzle>, cx: &mut Context<Self>) {
        self.playing = Some(Playing {
            round: set.round(),
            set,
            puzzles,
            clock: Stopwatch::default(),
            answer: Answer::Awaited,
            next_wanted: false,
        });
        self.show_puzzle(cx);
    }

    fn show_puzzle(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        let Some(playing) = &mut self.playing else {
            return;
        };
        let Some(puzzle) = playing.puzzles.get(playing.set.place() as usize).cloned() else {
            return self.stop(cx);
        };
        playing.clock = Stopwatch::started();
        playing.answer = Answer::Awaited;
        playing.next_wanted = false;
        self.board
            .update(cx, |board, cx| board.start(puzzle, None, cx));
        cx.notify();
    }

    fn answered(&mut self, solved: bool, cx: &mut Context<Self>) {
        let Some(playing) = &mut self.playing else {
            return;
        };
        if !matches!(playing.answer, Answer::Awaited) {
            return;
        }
        playing.clock.pause();
        let answer = PuzzleSetAnswerFields {
            set: playing.set.id.clone(),
            round: playing.round,
            place: playing.set.place(),
            solved,
            ms: playing.clock.spent().as_millis() as u32,
        };
        self.save(answer, cx);
    }

    fn save(&mut self, answer: PuzzleSetAnswerFields, cx: &mut Context<Self>) {
        let Some(playing) = &mut self.playing else {
            return;
        };
        playing.answer = Answer::Saving(answer.clone());
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let sent = PuzzleSetAnswer::new(answer.clone());
        cx.spawn(async move |this, cx| {
            let saved = match sent {
                Ok(sent) => {
                    kchess_ui_app::saves::resent_until_answered(&core, cx, || {
                        calls::PuzzleSetAnswer {
                            answer: sent.clone(),
                        }
                    })
                    .await
                }
                Err(cause) => Err(cause),
            };
            this.update(cx, |this, cx| this.saved(answer, saved, cx))
                .ok();
        })
        .detach();
    }

    fn saved(
        &mut self,
        answer: PuzzleSetAnswerFields,
        saved: Result<PuzzleSet, CoreError>,
        cx: &mut Context<Self>,
    ) {
        if let Ok(set) = &saved
            && let Some(listed) = self.sets.iter_mut().find(|listed| listed.id == set.id)
        {
            *listed = set.clone();
        }
        let Some(playing) = &mut self.playing else {
            return cx.notify();
        };
        if !matches!(&playing.answer, Answer::Saving(sent) if *sent == answer) {
            return cx.notify();
        }
        match saved {
            Ok(set) => {
                playing.set = set;
                playing.answer = Answer::Saved;
                if playing.next_wanted {
                    self.next(cx);
                }
            }
            Err(cause) => {
                playing.answer =
                    Answer::Unsaved(answer, kchess_ui_app::loading::failed("puzzles", &cause));
            }
        }
        cx.notify();
    }

    fn done(&mut self, cx: &mut Context<Self>) {
        let solved = self.board.read(cx).outcome() == Some(true);
        if !solved || !crate::settings::frontend(cx).puzzle_auto_next {
            return;
        }
        self.timer = Some(kchess_ui_app::timer::after(
            AUTO_NEXT_DELAY,
            cx,
            |this, cx| this.next(cx),
        ));
    }

    pub(crate) fn next(&mut self, cx: &mut Context<Self>) {
        let Some(playing) = &mut self.playing else {
            return;
        };
        match playing.answer {
            Answer::Awaited | Answer::Unsaved(..) => {}
            Answer::Saving(_) => playing.next_wanted = true,
            Answer::Saved if playing.round_over() => {
                self.timer = None;
                playing.next_wanted = true;
                cx.notify();
            }
            Answer::Saved => self.show_puzzle(cx),
        }
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        self.playing = None;
        self.board.update(cx, |board, cx| board.clear(cx));
        self.shown(cx);
        cx.notify();
    }

    fn title(&self, set: &PuzzleSet) -> String {
        let theme = theme_name(&set.theme, &self.themes);
        if (set.min_rating, set.max_rating) == (None, None) {
            theme
        } else {
            let rating = rating_label((set.min_rating, set.max_rating));
            format!("{theme} · {rating}")
        }
    }

    fn render_form(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let ready = cx
            .global::<crate::puzzle_db::PuzzleDbHandle>()
            .0
            .read(cx)
            .installed(cx);
        let choices = |id: &'static str, label: text::Message| {
            h_flex()
                .id(id)
                .role(Role::RadioGroup)
                .aria_label(label.as_str())
                .flex_wrap()
                .gap(space::XS)
        };
        widgets::card(palette)
            .flex_1()
            .min_w(px(300.))
            .gap(space::M)
            .child(widgets::heading(text::puzzles::NEW_SET, palette))
            .child(widgets::hint(
                text::puzzles::THE_SAME_PUZZLES_EVERY_ROUND,
                palette,
            ))
            .child(widgets::caption(text::puzzles::SET_THEME, palette))
            .child(Select::new(&self.theme).accessibility_label(text::puzzles::SET_THEME))
            .child(widgets::caption(text::puzzles::SET_RATING, palette))
            .child(choices("set-rating", text::puzzles::SET_RATING).children(
                RATINGS.iter().enumerate().map(|(index, range)| {
                    widgets::toggle_button(
                        ("set-rating", index),
                        rating_label(*range),
                        self.rating == index,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.rating = index;
                        cx.notify();
                    }))
                }),
            ))
            .child(widgets::caption(text::puzzles::NUMBER_OF_PUZZLES, palette))
            .child(
                choices("set-size", text::puzzles::NUMBER_OF_PUZZLES).children(SIZES.map(|size| {
                    widgets::toggle_button(
                        ("set-size", size as usize),
                        size.to_string(),
                        self.size == size,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.size = size;
                        cx.notify();
                    }))
                })),
            )
            .children(self.changing.error().map(|error| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error.clone())
            }))
            .child(
                h_flex().child(
                    Button::new("set-make")
                        .primary()
                        .icon(icon("plus"))
                        .label(text::puzzles::MAKE_SET)
                        .loading(self.changing.busy())
                        .disabled(!ready || self.changing.busy())
                        .on_click(cx.listener(|this, _, _, cx| this.make(cx))),
                ),
            )
            .when(!ready, |card| {
                card.child(crate::puzzle_db::card(false, cx, palette))
            })
    }

    fn render_set(
        &self,
        index: usize,
        set: &PuzzleSet,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> Div {
        let round = set.round().to_string();
        let place = set.place();
        let start = if place == 0 {
            text::puzzles::start_round(&round)
        } else {
            text::puzzles::continue_round(&round)
        };
        let played = set.clone();
        let id = set.id.clone();
        let page = cx.entity().downgrade();
        widgets::card(palette)
            .gap(space::S)
            .child(
                h_flex()
                    .justify_between()
                    .gap(space::S)
                    .child(widgets::heading(self.title(set), palette).min_w_0())
                    .child(
                        Button::new(("set-delete", index))
                            .ghost()
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .icon(icon("trash-2"))
                            .tooltip(text::puzzles::DELETE_SET)
                            .accessibility_label(text::puzzles::DELETE_SET)
                            .on_click(move |_, window, cx| {
                                let (page, id) = (page.clone(), id.clone());
                                widgets::confirm_danger(
                                    window,
                                    cx,
                                    text::puzzles::DELETE_THIS_PUZZLE_SET,
                                    text::puzzles::ITS_PUZZLES_AND_ROUNDS,
                                    text::puzzles::DELETE_SET,
                                    move |_, cx| {
                                        page.update(cx, |page, cx| page.delete(id.clone(), cx))
                                            .ok();
                                    },
                                );
                            }),
                    ),
            )
            .children(rounds_table(set, palette))
            .child(
                h_flex().child(
                    Button::new(("set-play", index))
                        .outline()
                        .icon(icon("play"))
                        .label(start)
                        .disabled(self.opened.busy())
                        .on_click(cx.listener(move |this, _, _, cx| this.play(played.clone(), cx))),
                ),
            )
    }

    fn render_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let error = self.listed.error().or_else(|| self.opened.error());
        let sets: Vec<Div> = self
            .sets
            .iter()
            .enumerate()
            .map(|(index, set)| self.render_set(index, set, cx, palette))
            .collect();
        let stacked = kchess_ui_nav::size_class::SizeClass::of_page(window).is_compact();
        div()
            .id("puzzle-sets")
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
                .child(self.render_form(cx, palette))
                .when(!sets.is_empty() || error.is_some(), |page| {
                    page.child(
                        v_flex()
                            .flex_1()
                            .min_w(px(300.))
                            .gap(space::M)
                            .children(error.map(|error| {
                                widgets::retry_line(
                                    "sets-retry",
                                    error,
                                    palette.error,
                                    cx.listener(|this, _, _, cx| this.try_again(cx)),
                                )
                            }))
                            .children(sets),
                    )
                }),
            )
            .into_any_element()
    }

    fn render_playing(
        &self,
        playing: &Playing,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(self.board.read(cx).around(), window, cx);
        let board_column = div().w(board_size).flex_none().child(self.board.clone());
        let total = playing.puzzles.len() as u32;
        let round = playing
            .set
            .rounds
            .get(playing.round as usize - 1)
            .copied()
            .unwrap_or_default();
        let panel = widgets::side_panel(palette)
            .id("sets-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(widgets::heading(self.title(&playing.set), palette));
        let panel = if self.finished(playing) {
            self.with_result(panel, playing, cx, palette)
        } else {
            let place = text::puzzles::done_of(round.answered.to_string(), total.to_string());
            let next: Option<super::panel::NextPuzzle> =
                (!matches!(playing.answer, Answer::Awaited)).then(|| {
                    let page = cx.entity().downgrade();
                    Box::new(move |_: &mut Window, cx: &mut App| {
                        page.update(cx, |page, cx| page.next(cx)).ok();
                    }) as super::panel::NextPuzzle
                });
            panel
                .child(
                    h_flex()
                        .justify_between()
                        .text_size(font::BODY)
                        .text_color(palette.text_muted)
                        .child(text::puzzles::round(playing.round.to_string()))
                        .child(
                            div()
                                .id("sets-place")
                                .test_support()
                                .aria_label(place.clone())
                                .child(place),
                        ),
                )
                .child(widgets::progress_bar(
                    "sets-progress",
                    Some(round.answered as f32 / total.max(1) as f32),
                    palette,
                ))
                .child(status_panel(
                    &self.board,
                    &self.themes,
                    next,
                    false,
                    cx,
                    palette,
                ))
                .children(self.render_unsaved(playing, cx, palette))
                .child(
                    h_flex().child(
                        Button::new("sets-stop")
                            .ghost()
                            .label(text::puzzles::STOP_FOR_NOW)
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                    ),
                )
        };
        self.layout
            .render("puzzle-set-round", board_column, panel, window, cx)
            .into_any_element()
    }

    fn render_unsaved(
        &self,
        playing: &Playing,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> Option<Div> {
        let Answer::Unsaved(answer, error) = &playing.answer else {
            return None;
        };
        let answer = answer.clone();
        Some(widgets::retry_line(
            "sets-save-again",
            text::puzzles::not_saved(text::said(error)),
            palette.error,
            cx.listener(move |this, _, _, cx| this.save(answer.clone(), cx)),
        ))
    }

    fn with_result<E: ParentElement>(
        &self,
        panel: E,
        playing: &Playing,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> E {
        let detail = compared(&playing.set, playing.round);
        let better = detail.is_some();
        let again = playing.set.clone();
        panel
            .child(
                widgets::StatusBanner::new(
                    if better { Tone::Win } else { Tone::Plain },
                    icon(if better { "trophy" } else { "check" }),
                    text::puzzles::ROUND_COMPLETE.text(),
                )
                .announce()
                .when_some(detail, |banner, detail| banner.detail(detail.into())),
            )
            .children(rounds_table(&playing.set, palette))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .child(
                        Button::new("sets-again")
                            .primary()
                            .icon(icon("repeat"))
                            .label(text::puzzles::start_round((playing.round + 1).to_string()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.play(again.clone(), cx);
                            })),
                    )
                    .child(
                        Button::new("sets-back")
                            .outline()
                            .label(text::GO_BACK)
                            .on_click(cx.listener(|this, _, _, cx| this.stop(cx))),
                    ),
            )
    }
}

fn compared(set: &PuzzleSet, round: u32) -> Option<String> {
    let now = set.rounds.get(round.checked_sub(1)? as usize)?;
    let before = set.rounds.get(round.checked_sub(2)? as usize)?;
    let faster = before.ms - now.ms;
    let parts: Vec<String> = [
        (now.solved > before.solved)
            .then(|| text::puzzles::more_solved(text::Count::from(now.solved - before.solved))),
        (faster >= 1000).then(|| {
            text::puzzles::faster_than_round(
                (round - 1).to_string(),
                format_run_clock(faster as f64),
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn round_summary(round: &PuzzleSetRound, puzzles: u32) -> String {
    let each = round.ms as f64 / f64::from(round.answered.max(1));
    [
        (round.answered < puzzles)
            .then(|| text::puzzles::done_of(round.answered.to_string(), puzzles.to_string())),
        Some(widgets::format_percent(
            f64::from(round.solved) * 100. / f64::from(round.answered.max(1)),
        )),
        Some(format_run_clock(round.ms as f64)),
        Some(text::puzzles::time_a_puzzle(format_run_clock(each))),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

fn rounds_table(set: &PuzzleSet, palette: &Palette) -> Option<Div> {
    (!set.rounds.is_empty()).then(|| {
        v_flex().children(set.rounds.iter().enumerate().map(|(index, round)| {
            h_flex()
                .flex_wrap()
                .justify_between()
                .gap_x(space::M)
                .py(space::XS)
                .text_size(font::BODY)
                .when(index > 0, |row| {
                    row.border_t_1().border_color(palette.border)
                })
                .child(text::puzzles::round((index + 1).to_string()))
                .child(
                    div()
                        .text_color(palette.text_muted)
                        .child(round_summary(round, set.puzzles)),
                )
        }))
    })
}

impl Render for PuzzleSets {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        match &self.playing {
            Some(playing) => self.render_playing(playing, window, cx, &palette),
            None => self.render_menu(window, cx, &palette),
        }
    }
}
