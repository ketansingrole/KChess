use kchess_contracts::types::{ReviewCurrent, ReviewSource, StoredReview};
use kchess_domain::coach::ReviewMoment;
use kchess_domain::review::{Classification, GameAnalysis, PhaseAccuracy};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::collections::HashMap;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use serde_json::Number;
use shakmaty::Color;

use super::{Analysed, ReviewMark, classification_look, eval_chart};
use crate::AnalysisPage;
use crate::reviews::ReviewHandle;
use crate::theme::{Palette, radii};
use crate::widgets;
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;

impl AnalysisPage {
    pub(crate) fn render_review(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let key = self.mainline_key();
        let review = self.review(cx);
        let status = self.review_status(&key, review.as_deref(), cx);
        let head = self.render_review_head(review.as_deref(), &status, palette, cx);
        let progress_row = status
            .progress
            .as_ref()
            .map(|current| progress_row(current, palette));
        let analysis = self.game_analysis(cx);
        let table = self.render_summary(review.as_deref(), analysis.as_deref(), cx, palette);
        let can_practice = status.complete
            && self.practice.is_none()
            && analysis
                .as_deref()
                .is_some_and(|(analysis, _)| self.mistakes_to_practice(&key, analysis));
        let chart = self.render_eval_chart(review.as_deref(), cx, palette);
        let engine_status_known = self.engine.local_ready().is_some();
        v_flex()
            .gap(space::S)
            .child(head)
            .children(progress_row)
            .children(status_note(&status, palette))
            .children(table)
            .children(self.render_moment(cx, palette))
            .when(can_practice, |panel| {
                panel.child(self.practice_mistakes_button(cx))
            })
            .children(
                self.review
                    .practice_feedback
                    .as_ref()
                    .map(|said| review_note(text::said(said), false, palette)),
            )
            .when(self.practice.is_none(), |panel| panel.children(chart))
            .when(
                review.is_none() && !self.can_review() && engine_status_known,
                |panel| {
                    panel
                        .child(review_note(
                            kchess_ui_nav::engine_setup::detail(
                                text::analysis::TO_REVIEW_GAMES.as_str(),
                            ),
                            false,
                            palette,
                        ))
                        .child(kchess_ui_nav::engine_setup::actions(
                            "review-engine-setup",
                            None,
                        ))
                },
            )
            .into_any_element()
    }

    fn review_status(&self, key: &str, review: Option<&StoredReview>, cx: &App) -> ReviewStatus {
        let store = cx.global::<ReviewHandle>().0.read(cx);
        let progress = store.progress(key).cloned();
        let failure = store
            .failure(key)
            .or_else(|| self.review.request_error.as_ref().map(text::said));
        let complete = review.is_some_and(|review| review.complete && self.review_whole(review));
        let queued =
            self.review.requested == key && progress.is_none() && !complete && failure.is_none();
        ReviewStatus {
            progress,
            failure,
            complete,
            queued,
        }
    }

    fn render_review_head(
        &self,
        review: Option<&StoredReview>,
        status: &ReviewStatus,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let running = status.progress.is_some();
        let reviewed = review.map_or(0, |review| self.reviewed_plies(review));
        let source = review_source(review, reviewed, running);
        let start = (!running && !status.queued && !status.complete).then_some(
            if review.is_some() && reviewed > 0 {
                text::analysis::FINISH_REVIEW
            } else {
                text::analysis::REVIEW_GAME
            },
        );
        review_head(
            source,
            running || status.queued,
            start.map(kchess_ui::text::Message::as_str),
            self.can_review(),
            palette,
            cx,
        )
    }

    fn render_summary(
        &self,
        review: Option<&StoredReview>,
        analysis: Option<&Analysed>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let marks = self.review_marks(cx);
        review
            .filter(|review| self.review_whole(review))
            .zip(analysis)
            .map(|(review, (analysis, _))| {
                self.render_review_table(review, analysis, &marks, cx, palette)
            })
    }

    fn render_eval_chart(
        &self,
        review: Option<&StoredReview>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        self.review_chart(cx).map(|(points, judgments)| {
            let current = review.and_then(|review| self.review_ply(self.reviewed_plies(review)));
            eval_chart(points, judgments, current, cx.entity().downgrade(), palette)
                .into_any_element()
        })
    }

    fn practice_mistakes_button(&self, cx: &Context<Self>) -> Button {
        Button::new("practice-review-mistakes")
            .outline()
            .w_full()
            .icon(icon("target"))
            .label(
                if self
                    .review
                    .origin
                    .as_ref()
                    .is_some_and(|origin| origin.player.is_some())
                {
                    text::analysis::PRACTICE_YOUR_MISTAKES
                } else {
                    text::analysis::PRACTICE_MISTAKES
                },
            )
            .on_click(cx.listener(|this, _, _, cx| this.practice_mistakes(cx)))
    }

    pub(crate) fn shown_moment(&self, cx: &App) -> Option<(ReviewMoment, Color)> {
        if self.practice.is_some() {
            return None;
        }
        let review = self.review(cx)?;
        let ply = self.review_ply(self.reviewed_plies(&review))?;
        let index = ply.checked_sub(1)?;
        let analysed = self.game_analysis(cx)?;
        analysed.0.moves.get(index)?.judgment?;
        let moment = kchess_domain::coach::review_moment(&review, index)?;
        let mover = if moment.request.fen.contains(" w ") {
            Color::White
        } else {
            Color::Black
        };
        Some((moment, mover))
    }

    fn render_moment(&self, cx: &App, palette: &Palette) -> Option<AnyElement> {
        let (moment, _) = self.shown_moment(cx)?;
        let people = self.what_people_play(&moment, cx);
        let (reason, moment) = (moment.reason, moment.request);
        let request = kchess_contracts::types::AiRequestFields {
            kind: kchess_contracts::types::AiKind::Move,
            fen: moment.fen,
            played: Some(moment.played),
            moves: Vec::new(),
            best: moment.best,
            refutation: moment.refutation,
            mate_before: moment.mate_before.map(f64::from),
            mate_after: moment.mate_after.map(f64::from),
        };
        Some(
            v_flex()
                .gap(space::S_NUDGE)
                .children(
                    reason.map(|reason| div().text_size(font::BODY).child(text::said(&reason))),
                )
                .children(people.map(|people| {
                    div()
                        .id("review-people")
                        .role(Role::Label)
                        .aria_label(people.clone())
                        .test_support()
                        .child(review_note(people, false, palette))
                }))
                .children(crate::ai::explain_block(
                    "review",
                    text::analysis::EXPLAIN.as_str(),
                    &self.explainer,
                    request,
                    self.orientation,
                    None,
                    cx,
                    palette,
                ))
                .into_any_element(),
        )
    }

    fn render_review_table(
        &self,
        review: &StoredReview,
        analysis: &GameAnalysis,
        marks: &HashMap<String, ReviewMark>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let names = self.names_row();
        let accuracy = accuracy_row(analysis, palette);
        let acpl = acpl_row(analysis, palette);
        let phase_rows = phase_rows(review, palette);
        let group = |rows: Vec<AnyElement>| {
            v_flex()
                .pt(space::S_NUDGE)
                .gap(space::XS)
                .border_t_1()
                .border_color(palette.border)
                .children(rows)
        };
        v_flex()
            .gap(space::XS)
            .child(names)
            .child(accuracy)
            .child(group(
                count_rows(analysis, marks, palette, cx)
                    .into_iter()
                    .chain(std::iter::once(acpl.into_any_element()))
                    .collect(),
            ))
            .when(!phase_rows.is_empty(), |table| {
                table.child(group(phase_rows))
            })
            .into_any_element()
    }

    fn names_row(&self) -> Div {
        h_flex()
            .items_end()
            .child(div().flex_1())
            .children(SIDES.map(|color| {
                table_cell(
                    v_flex()
                        .items_center()
                        .gap(space::XS)
                        .max_w_full()
                        .child(widgets::side_dot(color))
                        .child(
                            div()
                                .max_w_full()
                                .truncate()
                                .text_size(font::BODY)
                                .child(self.player_name(color)),
                        )
                        .into_any_element(),
                )
            }))
    }
}

struct ReviewStatus {
    progress: Option<ReviewCurrent>,
    failure: Option<String>,
    complete: bool,
    queued: bool,
}

fn status_note(status: &ReviewStatus, palette: &Palette) -> Option<Div> {
    if status.progress.is_some() {
        None
    } else if status.queued {
        Some(review_note(
            text::analysis::WAITING_FOR_ANOTHER_REVIEW_TO_FINISH.into(),
            false,
            palette,
        ))
    } else {
        status
            .failure
            .clone()
            .map(|failure| review_note(failure, true, palette))
    }
}

fn review_source(
    review: Option<&StoredReview>,
    reviewed: usize,
    reviewing: bool,
) -> Option<&'static str> {
    match review {
        Some(review) if reviewed > 0 => {
            if review.source == ReviewSource::Lichess {
                Some(text::analysis::FROM_LICHESS.as_str())
            } else if !review.complete && !reviewing {
                Some(text::analysis::PARTLY_REVIEWED.as_str())
            } else {
                None
            }
        }
        _ => None,
    }
}

fn review_head(
    source: Option<&'static str>,
    stop: bool,
    start: Option<&'static str>,
    can_review: bool,
    palette: &Palette,
    cx: &Context<AnalysisPage>,
) -> Div {
    h_flex()
        .gap(space::S)
        .min_h(px(24.))
        .child(
            div()
                .text_size(font::BODY)
                .font_weight(FontWeight::MEDIUM)
                .child(text::analysis::GAME_REVIEW),
        )
        .children(source.map(|source| widgets::caption(source, palette)))
        .child(div().flex_1())
        .when(stop, |head| {
            head.child(
                Button::new("review-stop")
                    .ghost()
                    .small()
                    .icon(icon("square"))
                    .label(text::analysis::STOP)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_review(cx))),
            )
        })
        .when_some(start, |head, start| {
            head.child(
                Button::new("review-start")
                    .primary()
                    .small()
                    .icon(icon("chart-line"))
                    .label(start)
                    .tooltip(if can_review {
                        text::analysis::LABEL_EACH_MOVE_AND_SCORE_BOTH
                    } else {
                        text::analysis::STOCKFISH_ISNT_SET_UP_DOWNLOAD_IT
                    })
                    .disabled(!can_review)
                    .on_click(cx.listener(|this, _, _, cx| this.request_review(cx))),
            )
        })
}

fn review_note(text: String, error: bool, palette: &Palette) -> Div {
    div()
        .text_size(font::SMALL)
        .text_color(if error {
            palette.error
        } else {
            palette.text_muted
        })
        .child(text)
}

fn progress_row(current: &ReviewCurrent, palette: &Palette) -> Div {
    let done = current.done as f64;
    let total = (current.total as f64).max(1.);
    h_flex()
        .gap(space::S)
        .text_size(font::CAPTION)
        .text_color(palette.text_muted)
        .child(text::analysis::REVIEWING)
        .child(
            div()
                .flex_1()
                .h(px(6.))
                .rounded_full()
                .bg(palette.accented)
                .child(
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(palette.primary)
                        .w(relative((done / total).clamp(0., 1.) as f32)),
                ),
        )
}

const SIDES: [Color; 2] = [Color::White, Color::Black];

fn percent(value: Option<f64>) -> String {
    value.map_or_else(|| "—".to_string(), widgets::format_percent)
}

fn brilliant(marks: &HashMap<String, ReviewMark>, color: Color) -> usize {
    marks
        .values()
        .filter(|mark| {
            mark.color == color && mark.classification == Some(Classification::Brilliant)
        })
        .count()
}

fn table_label(text: String, color: Option<Hsla>, palette: &Palette) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .text_size(font::BODY)
        .font_weight(FontWeight::MEDIUM)
        .text_color(color.unwrap_or(palette.text_muted))
        .child(text)
}

fn table_cell(content: AnyElement) -> Div {
    div()
        .w(relative(0.33))
        .flex()
        .justify_center()
        .text_size(font::BODY)
        .font_weight(FontWeight::MEDIUM)
        .child(content)
}

fn accuracy_row(analysis: &GameAnalysis, palette: &Palette) -> Div {
    h_flex()
        .pb(space::S_NUDGE)
        .child(table_label(
            text::analysis::ACCURACY.into(),
            Some(palette.text),
            palette,
        ))
        .children(SIDES.map(|color| {
            table_cell(
                div()
                    .text_title()
                    .child(percent(
                        analysis
                            .side(color)
                            .accuracy
                            .as_ref()
                            .and_then(Number::as_f64),
                    ))
                    .into_any_element(),
            )
        }))
}

fn acpl_row(analysis: &GameAnalysis, palette: &Palette) -> Div {
    h_flex()
        .pb(space::S_NUDGE)
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(space::XS)
                .child(
                    table_label(text::analysis::AVERAGE_CENTIPAWN_LOSS.into(), None, palette)
                        .flex_none(),
                )
                .child(widgets::info_tip(
                    "acpl-about",
                    text::analysis::HOW_MUCH_A_SIDE_LOST_ON,
                    palette,
                )),
        )
        .children(SIDES.map(|color| {
            table_cell(
                div()
                    .child(
                        analysis
                            .side(color)
                            .acpl
                            .as_ref()
                            .and_then(Number::as_f64)
                            .map_or_else(|| "—".to_string(), |acpl| acpl.to_string()),
                    )
                    .into_any_element(),
            )
        }))
}

fn count_rows(
    analysis: &GameAnalysis,
    marks: &HashMap<String, ReviewMark>,
    palette: &Palette,
    cx: &Context<AnalysisPage>,
) -> Vec<AnyElement> {
    let dark = palette.dark;
    let any_brilliant = SIDES.iter().any(|color| brilliant(marks, *color) > 0);
    [
        (Classification::Brilliant, text::analysis::BRILLIANT),
        (Classification::Inaccuracy, text::analysis::INACCURACIES),
        (Classification::Mistake, text::analysis::MISTAKES),
        (Classification::Blunder, text::analysis::BLUNDERS),
    ]
    .into_iter()
    .filter(|(kind, _)| *kind != Classification::Brilliant || any_brilliant)
    .map(|(kind, title)| {
        let (_, _, color) = classification_look(kind.as_str(), dark);
        h_flex()
            .child(table_label(title.into(), Some(color), palette))
            .children(SIDES.map(|side| {
                let counts = analysis.side(side);
                let count = match kind {
                    Classification::Inaccuracy => counts.inaccuracy as usize,
                    Classification::Mistake => counts.mistake as usize,
                    Classification::Blunder => counts.blunder as usize,
                    _ => brilliant(marks, side),
                };
                table_cell(
                    div()
                        .id(SharedString::from(format!(
                            "count-{}-{side:?}",
                            kind.as_str()
                        )))
                        .test_support()
                        .role(Role::Button)
                        .keyboard_focus(palette.primary)
                        .aria_label(text::analysis::next(title, count))
                        .min_w(px(30.))
                        .px(space::S_NUDGE)
                        .py(space::HAIRLINE)
                        .rounded(radii::SMALL)
                        .flex()
                        .justify_center()
                        .when(count > 0, |button| {
                            button
                                .text_color(color)
                                .cursor_pointer()
                                .pressable(palette)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.next_labelled(side, kind, cx)
                                }))
                        })
                        .when(count == 0, |button| {
                            button
                                .text_color(palette.dimmed)
                                .font_weight(FontWeight::NORMAL)
                        })
                        .child(count.to_string())
                        .into_any_element(),
                )
            }))
            .into_any_element()
    })
    .collect()
}

fn phase_rows(review: &StoredReview, palette: &Palette) -> Vec<AnyElement> {
    let phases = kchess_domain::review::phases(review).unwrap_or_default();
    [
        (
            text::analysis::OPENING,
            (|p| p.opening) as fn(&PhaseAccuracy) -> Option<f64>,
        ),
        (text::analysis::MIDDLEGAME, |p| p.middlegame),
        (text::analysis::ENDGAME, |p| p.endgame),
    ]
    .into_iter()
    .filter(|(_, figure)| {
        SIDES
            .iter()
            .any(|color| figure(phases.side(*color)).is_some())
    })
    .map(|(title, figure)| {
        h_flex()
            .child(table_label(title.into(), None, palette))
            .children(SIDES.map(|color| {
                table_cell(
                    div()
                        .child(percent(figure(phases.side(color))))
                        .into_any_element(),
                )
            }))
            .into_any_element()
    })
    .collect()
}
