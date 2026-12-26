use crate::loading::Loading;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Icon, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{ActivityMax, Username};
use kchess_contracts::types::{
    Puzzle, PuzzleActivityEntry, PuzzleAttempt, PuzzleProgress, PuzzleProgressQuery,
    PuzzleProgressQueryFields, PuzzleWrongMove, Reply,
};
use kchess_ui::direction::h_flex;
use kchess_ui::locale::Form;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui_app::log::ResultExt as _;

use super::{Theme, ViewPreference, theme_name};
use crate::core::AppCore;
use crate::theme::{Palette, radii};
use crate::widgets::{self, Choice, Look, Pill};
use kchess_contracts::types::PuzzleHistoryFilter;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::Measured;

const FILTERS: [(PuzzleHistoryFilter, kchess_ui::text::Message); 5] = [
    (PuzzleHistoryFilter::All, text::puzzles::ALL),
    (PuzzleHistoryFilter::Practice, text::PAGE_PRACTICE),
    (PuzzleHistoryFilter::Offline, text::puzzles::DOWNLOADED),
    (PuzzleHistoryFilter::Rated, text::puzzles::RATED),
    (PuzzleHistoryFilter::Lichess, text::NAV_LICHESS),
];
const COLUMNS_WIDTH: f32 = 96. + 120. + 130. + 80. + 110. + 120. + 6. * 12. + 24. + 160.;
const CARD_PADDING: f32 = 40.;
const ESTIMATED_ROW: Pixels = px(44.);
fn compact(card: Pixels) -> bool {
    let laid_out = card > px(0.);
    laid_out && card - px(CARD_PADDING) < px(COLUMNS_WIDTH)
}

const SAME_ATTEMPT_MS: f64 = 15. * 60_000.;

pub(crate) enum HistoryEvent {
    Retry(Puzzle),
    Analyse(Puzzle, Vec<PuzzleWrongMove>),
    Train,
    Reconnect,
}

impl EventEmitter<HistoryEvent> for PuzzleHistory {}

struct Row {
    at: f64,
    badge: (&'static str, Look),
    solved: bool,
    moves: Option<String>,
    puzzle: Puzzle,
    wrong: Vec<PuzzleWrongMove>,
    mode: &'static str,
    played_in: &'static str,
}

fn badge_of(outcome: &str) -> (&'static str, Look) {
    match outcome {
        "solved" => (text::puzzles::SOLVED.as_str(), Look::Success),
        "hinted" => (text::puzzles::WITH_HINT.as_str(), Look::Success),
        "partial" => (text::puzzles::PARTIAL.as_str(), Look::Info),
        "missed" => (text::puzzles::MISSED.as_str(), Look::Error),
        _ => (text::puzzles::REVEALED.as_str(), Look::NeutralSubtle),
    }
}

fn mode_look(mode: &str) -> (&'static str, Icon, &'static str) {
    match mode {
        "offline" => (
            text::puzzles::DOWNLOADED.as_str(),
            icon("hard-drive"),
            text::puzzles::FROM_THE_PUZZLE_DATABASE_ON_THIS.as_str(),
        ),
        "rated" => (
            text::puzzles::RATED.as_str(),
            icon("cloud-upload"),
            text::puzzles::COUNTED_IN_YOUR_LICHESS_PUZZLE_RATING.as_str(),
        ),
        "retry" => (
            text::puzzles::RETRIED.as_str(),
            icon("rotate-ccw"),
            text::puzzles::TRIED_AGAIN_NOT_COUNTED.as_str(),
        ),
        "lichess" => (
            text::NAV_LICHESS.as_str(),
            icon("cloud-download"),
            text::puzzles::RECORDED_BY_LICHESS_ONLY_THE_RESULT.as_str(),
        ),
        _ => (
            text::PAGE_PRACTICE.as_str(),
            icon("dumbbell"),
            text::puzzles::LICHESS_PUZZLE_UNRATED.as_str(),
        ),
    }
}

fn rows_of(local: &[PuzzleAttempt], lichess: &[PuzzleActivityEntry]) -> Vec<Row> {
    let mut rows: Vec<Row> = local
        .iter()
        .map(|attempt| {
            let wrong = attempt.wrong;
            let moves = if wrong > 0 {
                text::puzzles::moves_found_wrong(attempt.found, attempt.total, wrong)
            } else {
                text::puzzles::moves_found(attempt.found, attempt.total)
            };
            let mode = attempt.mode.as_str();
            let outcome = attempt.outcome.as_str();
            Row {
                at: attempt.at as f64,
                badge: badge_of(outcome),
                solved: matches!(outcome, "solved" | "hinted"),
                moves: Some(moves),
                puzzle: attempt.puzzle.clone(),
                wrong: attempt.wrong_moves.clone().unwrap_or_default(),
                mode: if attempt.retry { "retry" } else { mode },
                played_in: mode,
            }
        })
        .collect();
    for entry in lichess {
        let date = entry.date.unwrap_or_default() as f64;
        let kept = local.iter().any(|attempt| {
            attempt.puzzle.id == entry.puzzle.id
                && (attempt.at as f64 - date).abs() < SAME_ATTEMPT_MS
        });
        if kept {
            continue;
        }
        rows.push(Row {
            at: date,
            badge: if entry.win {
                badge_of("solved")
            } else {
                badge_of("missed")
            },
            solved: entry.win,
            moves: None,
            puzzle: entry.puzzle.clone(),
            wrong: Vec::new(),
            mode: "lichess",
            played_in: "lichess",
        });
    }
    rows.sort_by(|a, b| b.at.total_cmp(&a.at));
    rows
}

fn played_text(at: f64, now: &jiff::ZonedDateTime) -> String {
    let Some(played) = crate::dates::local(at) else {
        return String::new();
    };
    let today = now.date();
    let format = |form| kchess_ui::locale::format(form, played.datetime());
    if played.date() == today {
        format(Form::Time)
    } else if today.yesterday().ok() == Some(played.date()) {
        text::puzzles::yesterday(format(Form::Time))
    } else if played.year() == now.year() {
        format(Form::MonthDay)
    } else {
        format(Form::Date)
    }
}

pub(crate) struct PuzzleHistory {
    progress: PuzzleProgress,
    pub(crate) progress_known: bool,
    progress_reads: crate::loading::Epoch,
    activity: Vec<PuzzleActivityEntry>,
    pub(crate) account: String,
    pub(crate) loading: Loading,
    loaded: String,
    themes: Vec<Theme>,
    filter: Entity<SelectState<Vec<Choice>>>,
    area: Measured,
    rows: widgets::LongRows,
    _subscriptions: Vec<Subscription>,
}

impl PuzzleHistory {
    pub(crate) fn new(
        themes: Vec<Theme>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PuzzleHistory {
        crate::prefs::observe(cx, |prefs| {
            (prefs.puzzle_history_filter, prefs.puzzle_history_unsolved)
        });
        let chosen = crate::prefs::get(cx)
            .puzzle_history_filter
            .unwrap_or(PuzzleHistoryFilter::All);
        let filter = cx.new(|cx| {
            kchess_ui::relabel::select(
                |_| {
                    FILTERS
                        .iter()
                        .map(|(value, label)| Choice::new(value.as_str(), *label))
                        .collect()
                },
                None,
                window,
                cx,
            )
        });
        filter.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(chosen.as_str()), window, cx)
        });
        let subscriptions =
            vec![
                cx.subscribe(&filter, |_, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        crate::prefs::set(
                            cx,
                            ViewPreference::PuzzleHistoryFilter(PuzzleHistoryFilter::from_key(
                                value,
                            )),
                        );
                        cx.notify();
                    }
                }),
            ];
        PuzzleHistory {
            progress: PuzzleProgress::default(),
            progress_known: false,
            progress_reads: crate::loading::Epoch::default(),
            activity: Vec::new(),
            account: String::new(),
            loading: Loading::default(),
            loaded: String::new(),
            themes,
            filter,
            area: Measured::default(),
            rows: widgets::LongRows::default(),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn leave(&self) {
        self.rows.to_top();
    }

    pub(crate) fn shown(&mut self, account: String, cx: &mut Context<Self>) {
        let today = crate::dates::today_iso();
        let read = self.progress_reads.start();
        let progress = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PuzzleProgress {
                query: PuzzleProgressQuery::new(PuzzleProgressQueryFields { today, limit: 200 })?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let progress = progress.await.warn_on_err();
            this.update(cx, |this, cx| {
                if !this.progress_reads.is_current(read) {
                    return;
                }
                if let Some(progress) = progress {
                    this.progress = progress;
                }
                this.progress_known = true;
                cx.notify();
            })
            .ok();
        });
        self.progress_reads.hold(task);
        if account != self.account {
            self.account = account;
            self.activity.clear();
            self.loaded.clear();
        }
        self.load_activity(false, cx);
    }

    fn load_activity(&mut self, force: bool, cx: &mut Context<Self>) {
        let who = self.account.clone();
        if who.is_empty() {
            self.loading.stop();
            return;
        }
        if !force && self.loaded == who {
            return;
        }
        let activity = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PuzzleActivity {
                account: Username::new(who.clone())?,
                max: ActivityMax::new(100)?,
            })
        }));
        self.loading.load_reply(
            cx,
            "puzzles",
            |this: &mut Self| &mut this.loading,
            activity,
            |this, answer, _| {
                if let Ok(Reply::Done(activity)) = answer {
                    this.activity = activity;
                    this.loaded = who;
                }
            },
        );
        cx.notify();
    }

    fn summary(&self, palette: &Palette) -> Option<Div> {
        let (all, today) = (&self.progress.all, &self.progress.today);
        let attempts = Some(all.attempts as f64).filter(|attempts| *attempts > 0.)?;
        let found = all.moves_found as f64;
        let tried = all.moves_tried as f64;
        let accuracy = (tried > 0.).then(|| (found / tried * 100.).round());
        let solved_share = ((all.solved + all.hinted) as f64 / attempts * 100.).round();
        let partial = all.partial as f64;
        let card = |label: &str, value: String, sub: String| {
            widgets::card(palette)
                .flex_1()
                .min_w(px(150.))
                .child(widgets::stat_tile(
                    label.to_string(),
                    value,
                    Some(sub.into_any_element()),
                    widgets::StatSize::Headline,
                    palette,
                ))
        };
        Some(
            h_flex()
                .flex_wrap()
                .gap(space::M)
                .child(card(
                    text::puzzles::TODAY.as_str(),
                    widgets::format_count(today.attempts as f64),
                    text::puzzles::solved_moves(
                        today.solved + today.hinted,
                        today.moves_found,
                        today.moves_tried,
                    ),
                ))
                .child(card(
                    text::puzzles::ALL_TIME.as_str(),
                    widgets::format_count(attempts),
                    if partial > 0. {
                        text::puzzles::solved_partial(&solved_share, widgets::format_count(partial))
                    } else {
                        text::puzzles::solved_2(&solved_share)
                    },
                ))
                .child(card(
                    text::puzzles::MOVE_ACCURACY.as_str(),
                    accuracy.map_or_else(|| "—".into(), |accuracy| format!("{accuracy}%")),
                    text::puzzles::of_moves_right(
                        widgets::format_count(found),
                        widgets::format_count(tried),
                    ),
                ))
                .child(card(
                    text::puzzles::DAYS_IN_A_ROW.as_str(),
                    format!("{}", self.progress.day_streak),
                    text::puzzles::best(self.progress.best_day_streak),
                )),
        )
    }
}

impl Render for PuzzleHistory {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let page = div()
            .id("puzzle-history")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(self.rows.scroll());
        if !self.progress_known {
            return page.child(
                div()
                    .px(kchess_ui_nav::play_layout::side_padding(window))
                    .pt(space::XL)
                    .child(crate::widgets::loading_rows(
                        "puzzles-history-loading",
                        text::puzzles::LOADING_PUZZLES,
                        6,
                        &palette,
                    )),
            );
        }
        let filter = crate::prefs::get(cx)
            .puzzle_history_filter
            .unwrap_or(PuzzleHistoryFilter::All);
        let all_rows = rows_of(&self.progress.recent, &self.activity);
        let any = !all_rows.is_empty();
        let unsolved_only = crate::prefs::get(cx)
            .puzzle_history_unsolved
            .unwrap_or(false);
        let rows: Vec<Row> = all_rows
            .into_iter()
            .filter(|row| filter == PuzzleHistoryFilter::All || row.played_in == filter.as_str())
            .collect();
        let unsolved = rows.iter().filter(|row| !row.solved).count();
        let shown_count = rows.len();
        let rows: Vec<Row> = rows
            .into_iter()
            .filter(|row| !unsolved_only || !row.solved)
            .collect();
        let result_pills = result_pills(shown_count, unsolved, unsolved_only, &palette);
        let has_account = !self.account.is_empty();
        let header = self.render_header(any.then_some(result_pills), has_account, cx);
        let body: AnyElement = if self.loading.busy() && rows.is_empty() {
            crate::widgets::loading_rows(
                "puzzles-lichess-loading",
                text::puzzles::LOADING_FROM_LICHESS,
                6,
                &palette,
            )
            .into_any_element()
        } else if any && rows.is_empty() && unsolved_only && shown_count > 0 {
            div()
                .text_size(font::BODY)
                .text_color(palette.text_muted)
                .child(text::puzzles::EVERY_ONE_SOLVED)
                .into_any_element()
        } else if any && rows.is_empty() {
            let label = mode_look(filter.as_str()).0;
            div()
                .text_size(font::BODY)
                .text_color(palette.text_muted)
                .child(text::puzzles::no_puzzles_yet(label))
                .into_any_element()
        } else if rows.is_empty() {
            widgets::empty_state(
                icon("puzzle"),
                text::puzzles::NO_PUZZLES_YET_2,
                text::puzzles::EACH_PUZZLE_YOU_SOLVE_OR_MISS,
                &palette,
            )
            .child(
                h_flex().mt(space::S).child(
                    Button::new("puzzle-history-train")
                        .primary()
                        .icon(icon("puzzle"))
                        .label(text::NAV_TRAIN)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(HistoryEvent::Train))),
                ),
            )
            .into_any_element()
        } else {
            self.render_table(&rows, &palette, window, cx)
        };
        let notes = self.render_notes(has_account, &palette, cx);
        page.child(
            v_flex()
                .gap(space::L)
                .px(kchess_ui_nav::play_layout::side_padding(window))
                .pt(space::XL)
                .pb(kchess_ui_nav::play_layout::PAGE_BOTTOM)
                .children(self.summary(&palette))
                .child(
                    widgets::card(&palette)
                        .relative()
                        .child(self.area.probe(cx))
                        .child(header)
                        .children(notes)
                        .child(body),
                ),
        )
    }
}

impl PuzzleHistory {
    fn render_header(
        &self,
        pills: Option<impl IntoElement>,
        has_account: bool,
        cx: &Context<Self>,
    ) -> Div {
        h_flex()
            .justify_between()
            .mb(space::S)
            .child(
                h_flex()
                    .gap(space::M)
                    .flex_wrap()
                    .child(div().w(px(160.)).when(pills.is_some(), |slot| {
                        slot.child(
                            Select::new(&self.filter)
                                .accessibility_label(text::puzzles::PUZZLE_MODE),
                        )
                    }))
                    .children(pills),
            )
            .when(has_account, |row| {
                row.child(
                    Button::new("puzzle-history-refresh")
                        .outline()
                        .icon(icon("refresh-cw"))
                        .label(text::puzzles::REFRESH)
                        .tooltip(text::puzzles::LOAD_THE_LATEST_PUZZLE_HISTORY_FROM)
                        .loading(self.loading.busy())
                        .on_click(cx.listener(|this, _, _, cx| this.load_activity(true, cx))),
                )
            })
    }

    fn render_table(
        &self,
        rows: &[Row],
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let now = jiff::ZonedDateTime::now();
        let muted = palette.text_muted;
        let compact = compact(self.area.size().width);
        let head = (!compact).then(|| {
            h_flex()
                .px(space::M)
                .pb(space::S)
                .gap(space::M)
                .text_size(font::CAPTION)
                .font_weight(FontWeight::MEDIUM)
                .text_color(muted)
                .child(div().w(px(96.)).child(text::history::RESULT.heading()))
                .child(div().w(px(120.)).child(text::puzzles::MODE.heading()))
                .child(div().flex_1().child(text::puzzles::THEMES.heading()))
                .child(div().w(px(130.)).child(text::puzzles::MOVES_2.heading()))
                .child(div().w(px(80.)).child(text::puzzles::RATING.heading()))
                .child(div().w(px(110.)).child(text::puzzles::PLAYED.heading()))
                .child(div().w(px(120.)))
        });
        let list = self.rows.draw(
            rows.len(),
            (Pixels::ZERO, ESTIMATED_ROW),
            window,
            cx,
            |index, cx| {
                self.render_row(index, &rows[index], compact, &now, palette, cx)
                    .into_any_element()
            },
        );
        v_flex().children(head).child(list).into_any_element()
    }

    fn render_row(
        &self,
        index: usize,
        row: &Row,
        compact: bool,
        now: &jiff::ZonedDateTime,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let muted = palette.text_muted;
        let (label, glyph, tip) = mode_look(row.mode);
        let themes: Vec<String> = row
            .puzzle
            .themes
            .iter()
            .map(|theme| theme_name(theme, &self.themes))
            .collect();
        let rating = format!("{}", row.puzzle.rating);
        let played = played_text(row.at, now);
        let badge = div().w(px(96.)).flex_none().child(
            widgets::badge(row.badge.0, row.badge.1, palette)
                .w(px(80.))
                .justify_center(),
        );
        let mode = h_flex()
            .id(("puzzle-mode", index))
            .flex_none()
            .gap(space::S)
            .text_color(muted)
            .tooltip(move |window, cx| {
                let tip = if compact {
                    format!("{label}: {tip}")
                } else {
                    tip.to_string()
                };
                gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
            })
            .child(glyph.size(icon_size::SMALL))
            .when(compact, |mode| mode.aria_label(label))
            .when(!compact, |mode| mode.w(px(120.)).child(label));
        let actions = row_actions(index, row, &self.rows, cx);
        let line = h_flex()
            .id(("puzzle-attempt", index))
            .px(space::M)
            .py(space::S)
            .gap(space::M)
            .rounded(radii::BOX)
            .text_size(font::BODY)
            .hover(|row| row.bg(palette.accented))
            .child(badge)
            .child(mode);
        if compact {
            let details = [row.moves.clone(), Some(rating), Some(played)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            line.child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(themes.join(", ")))
                    .child(
                        div()
                            .truncate()
                            .text_size(font::SMALL)
                            .text_color(muted)
                            .child(details),
                    ),
            )
            .child(actions)
        } else {
            line.child(div().flex_1().min_w_0().truncate().child(themes.join(", ")))
                .child(
                    div()
                        .w(px(130.))
                        .text_color(if row.moves.is_some() {
                            muted
                        } else {
                            palette.border_accented
                        })
                        .child(row.moves.clone().unwrap_or_else(|| "—".into())),
                )
                .child(div().w(px(80.)).child(rating))
                .child(div().w(px(110.)).text_color(muted).child(played))
                .child(actions)
        }
    }

    fn render_notes(
        &self,
        has_account: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        if has_account && self.loading.needs_reconnect() {
            Some(
                h_flex()
                    .justify_between()
                    .gap(space::M)
                    .mb(space::S)
                    .child(
                        div()
                            .text_size(font::BODY)
                            .text_color(palette.text_muted)
                            .child(text::puzzles::LICHESS_NEEDS_YOUR_PERMISSION_TO_SHOW),
                    )
                    .child(
                        Button::new("puzzle-history-reconnect")
                            .outline()
                            .small()
                            .icon(icon("log-in"))
                            .label(text::puzzles::RECONNECT)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(HistoryEvent::Reconnect))),
                    )
                    .into_any_element(),
            )
        } else {
            self.loading.error().filter(|_| has_account).map(|error| {
                div()
                    .mb(space::S)
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
                    .into_any_element()
            })
        }
    }
}

fn row_actions(
    index: usize,
    row: &Row,
    rows: &widgets::LongRows,
    cx: &Context<PuzzleHistory>,
) -> Div {
    let (retry, analysed, wrong) = (row.puzzle.clone(), row.puzzle.clone(), row.wrong.clone());
    h_flex()
        .w(px(120.))
        .flex_none()
        .gap(space::XS)
        .child(
            Button::new(("puzzle-retry", index))
                .track_focus(&rows.focus_of(index, "retry", cx))
                .outline()
                .small()
                .label(text::TRY_AGAIN)
                .on_click(
                    cx.listener(move |_, _, _, cx| cx.emit(HistoryEvent::Retry(retry.clone()))),
                ),
        )
        .child(
            Button::new(("puzzle-analyse", index))
                .track_focus(&rows.focus_of(index, "analyse", cx))
                .ghost()
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(icon("microscope"))
                .tooltip(text::PAGE_ANALYSIS)
                .accessibility_label(text::puzzles::OPEN_ON_THE_ANALYSIS_BOARD)
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(HistoryEvent::Analyse(analysed.clone(), wrong.clone()))
                })),
        )
}

fn result_pills(
    shown_count: usize,
    unsolved: usize,
    unsolved_only: bool,
    palette: &Palette,
) -> impl IntoElement {
    let empty_and_not_chosen = unsolved == 0 && !unsolved_only;
    widgets::pills(
        "puzzle-history-result",
        vec![
            Pill {
                icon: None,
                label: text::puzzles::ALL.into(),
                badge: Some(shown_count.to_string().into()),
                disabled: false,
            },
            Pill {
                icon: None,
                label: text::puzzles::NOT_SOLVED.into(),
                badge: Some(unsolved.to_string().into()),
                disabled: empty_and_not_chosen,
            },
        ],
        usize::from(unsolved_only),
        |index, _, cx| {
            crate::prefs::set(cx, ViewPreference::PuzzleHistoryUnsolved(Some(index == 1)))
        },
        true,
        palette,
    )
}

#[cfg(test)]
mod tests {
    use super::rows_of;

    use serde_json::json;

    #[test]
    fn lichess_records_of_attempts_kept_here_are_left_out() {
        let puzzle =
            |id: &str| json!({ "id": id, "fen": "", "solution": [], "rating": 1500, "themes": [] });
        let local = vec![
            serde_json::from_value(json!({
                "id": 1, "at": 1_000_000, "day": "1970-01-01", "outcome": "partial",
                "mode": "rated", "retry": false, "hinted": false, "found": 1, "total": 3,
                "wrong": 2, "puzzle": puzzle("abc")
            }))
            .expect("an attempt"),
        ];
        let lichess = vec![
            serde_json::from_value(
                json!({ "date": 1_060_000, "win": false, "puzzle": puzzle("abc") }),
            )
            .expect("an entry"),
            serde_json::from_value(
                json!({ "date": 2_000_000, "win": true, "puzzle": puzzle("def") }),
            )
            .expect("an entry"),
        ];
        let rows = rows_of(&local, &lichess);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].mode, "lichess");
        assert_eq!(rows[1].moves.as_deref(), Some("1/3 moves · 2 wrong"));
        assert_eq!(rows[1].badge.0, "Partial");
    }
}
