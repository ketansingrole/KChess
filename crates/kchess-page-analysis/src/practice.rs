use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::LibraryId;
use kchess_contracts::types::{Drill, Judgment, Named};
use kchess_domain::variant::Variant;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;
use shakmaty::{Color, Square};

use super::AnalysisPage;
use super::review::{classification_look, eval_chart};
use crate::core::AppCore;
use crate::game::tree::path_of;
use crate::theme::{Palette, judgment_color, radii};
use crate::widgets;
use kchess_ui::icon;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    Find,
    Wrong,
    Solved,
    Revealed,
    Done,
}

pub(crate) struct PracticeShapes {
    pub played: Option<(Square, Square)>,
    pub hint: Option<Square>,
}

pub(crate) struct Practice {
    pub key: String,
    positions: Vec<(usize, Drill)>,
    index: usize,
    pub status: Status,
    tried_san: String,
    hinted: bool,
    helped: bool,
    found_unhelped: Vec<bool>,
    orientation_before: Color,
}

fn san(variant: Variant, fen: &str, uci: &str) -> Option<String> {
    let position = kchess_domain::rules::setup_start(variant, fen)?;
    kchess_domain::position::play_uci(&position, uci).map(|played| played.san)
}

impl Practice {
    fn current(&self) -> Option<&(usize, Drill)> {
        self.positions.get(self.index)
    }

    fn answer(&self) -> Option<String> {
        self.current()?.1.solution.first().cloned()
    }

    pub(crate) fn hides_engine(&self) -> bool {
        matches!(self.status, Status::Find | Status::Wrong)
    }
}

impl AnalysisPage {
    pub(crate) fn start_practice(&mut self, key: &str, cx: &mut Context<Self>) {
        self.stop_quiz(cx);
        self.stop_computer_practice(cx);
        let prefix = format!("{key}:");
        let mut positions: Vec<(usize, Drill)> = self
            .review
            .mistakes
            .iter()
            .filter_map(|item| {
                let ply = item.id.strip_prefix(&prefix)?.parse().ok()?;
                Some((ply, item.clone()))
            })
            .collect();
        positions.sort_by_key(|(ply, _)| *ply);
        if positions.is_empty() {
            self.stop_practice(cx);
            return;
        }
        let orientation = self
            .practice
            .as_ref()
            .map_or(self.orientation, |practice| practice.orientation_before);
        self.practice = Some(Practice {
            key: key.to_string(),
            positions,
            index: 0,
            status: Status::Find,
            tried_san: String::new(),
            hinted: false,
            helped: false,
            found_unhelped: Vec::new(),
            orientation_before: orientation,
        });
        self.begin_position(cx);
    }

    pub(super) fn stop_practice(&mut self, cx: &mut Context<Self>) {
        if let Some(practice) = self.practice.take() {
            self.orientation = practice.orientation_before;
            self.redraw(cx);
        }
    }

    pub(super) fn check_practice(&mut self, cx: &mut Context<Self>) {
        let Some(key) = self.practice.as_ref().map(|practice| practice.key.clone()) else {
            return;
        };
        if self.mainline_key() != key && !self.reviewed_positions_remain(&key, cx) {
            self.stop_practice(cx);
        }
    }

    fn reviewed_positions_remain(&self, key: &str, cx: &App) -> bool {
        let last = self
            .practice
            .as_ref()
            .and_then(|practice| practice.positions.last())
            .map_or(0, |(ply, _)| *ply);
        self.review(cx)
            .is_some_and(|review| review.key == key && self.reviewed_plies(&review) >= last)
    }

    fn played(&self) -> Option<(String, String, Named<Judgment>, Color)> {
        let (ply, item) = self.practice.as_ref()?.current()?;
        let uci = self.mainline().get(*ply)?.clone();
        let fen = item.fen.as_str();
        let mut fields = fen.split(' ');
        let color = if fields.nth(1) == Some("b") {
            Color::Black
        } else {
            Color::White
        };
        let number = fen.split(' ').nth(5).unwrap_or("1");
        let label = format!(
            "{number}{} {}",
            if color == Color::Black { "…" } else { "." },
            san(self.root.variant(), fen, &uci)?
        );
        Some((uci, label, item.judgment.clone(), color))
    }

    fn at_position(&self) -> bool {
        self.practice
            .as_ref()
            .and_then(Practice::current)
            .is_some_and(|(ply, _)| {
                self.mainline()
                    .get(..*ply)
                    .is_some_and(|moves| self.path == path_of(moves))
            })
    }

    pub(super) fn practice_shapes(&self) -> Option<PracticeShapes> {
        let practice = self
            .practice
            .as_ref()
            .filter(|practice| self.assisted && practice.hides_engine())?;
        if !self.at_position() {
            return Some(PracticeShapes {
                played: None,
                hint: None,
            });
        }
        let square = |uci: &str, range: std::ops::Range<usize>| uci.get(range)?.parse().ok();
        let played = self
            .played()
            .and_then(|(uci, ..)| Some((square(&uci, 0..2)?, square(&uci, 2..4)?)));
        let hint = practice
            .hinted
            .then(|| practice.answer())
            .flatten()
            .and_then(|answer| square(&answer, 0..2));
        Some(PracticeShapes { played, hint })
    }

    fn show_position(&mut self, cx: &mut Context<Self>) {
        let Some(ply) = self
            .practice
            .as_ref()
            .and_then(Practice::current)
            .map(|(ply, _)| *ply)
        else {
            return;
        };
        if let Some((_, _, _, color)) = self.played() {
            self.orientation = color;
        }
        self.go_to_ply(ply, cx);
    }

    fn begin_position(&mut self, cx: &mut Context<Self>) {
        if let Some(practice) = &mut self.practice {
            practice.status = Status::Find;
            practice.tried_san.clear();
            practice.hinted = false;
            practice.helped = false;
        }
        self.show_position(cx);
    }

    pub(super) fn practice_attempt(&mut self, uci: &str, cx: &mut Context<Self>) -> Option<bool> {
        if !self.assisted
            || !self.at_position()
            || !self.practice.as_ref().is_some_and(Practice::hides_engine)
        {
            return None;
        }
        let variant = self.root.variant();
        let practice = self.practice.as_mut()?;
        let (_, item) = practice.current()?.clone();
        if Some(uci.to_string()) == practice.answer() {
            let clean = !practice.helped;
            let index = practice.index;
            if practice.found_unhelped.len() <= index {
                practice.found_unhelped.resize(index + 1, false);
            }
            practice.found_unhelped[index] = clean;
            practice.status = Status::Solved;
            self.answer_mistake(&item, clean, cx);
            return Some(self.play_move(uci, cx));
        }
        practice.tried_san = san(variant, &item.fen, uci).unwrap_or_else(|| uci.to_string());
        practice.helped = true;
        practice.status = Status::Wrong;
        self.redraw(cx);
        self.board.update(cx, |board, cx| board.undo_move(cx));
        Some(false)
    }

    pub(super) fn answer_mistake(&mut self, item: &Drill, clean: bool, cx: &mut Context<Self>) {
        let turn = self.review.mistake_answers.start();
        let answered = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AnswerMistake {
                id: LibraryId::new(item.id.clone())?,
                solved: clean,
            })
        }));
        cx.spawn(async move |this, cx| match answered.await {
            Ok(items) => {
                this.update(cx, |this, _| {
                    if this.review.mistake_answers.is_current(turn) {
                        this.review.mistakes = items;
                    }
                })
                .ok();
            }
            Err(cause) => crate::log::write(
                Level::Warn,
                "mistakes",
                &format!("saving drills failed: {}", cause.message),
            ),
        })
        .detach();
    }

    fn practice_hint(&mut self, cx: &mut Context<Self>) {
        if let Some(practice) = &mut self.practice {
            practice.hinted = true;
            practice.helped = true;
        }
        if self.at_position() {
            self.redraw(cx);
        } else {
            self.show_position(cx);
        }
    }

    fn practice_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(practice) = &mut self.practice else {
            return;
        };
        let (Some((_, item)), Some(answer)) = (practice.current().cloned(), practice.answer())
        else {
            return;
        };
        let index = practice.index;
        if practice.found_unhelped.len() <= index {
            practice.found_unhelped.resize(index + 1, false);
        }
        practice.found_unhelped[index] = false;
        practice.status = Status::Revealed;
        self.answer_mistake(&item, false, cx);
        self.show_position(cx);
        self.play_move(&answer, cx);
    }

    fn practice_next(&mut self, cx: &mut Context<Self>) {
        let Some(practice) = &mut self.practice else {
            return;
        };
        if practice.index + 1 >= practice.positions.len() {
            practice.status = Status::Done;
            self.redraw(cx);
            return;
        }
        practice.index += 1;
        self.begin_position(cx);
    }

    fn practice_again(&mut self, cx: &mut Context<Self>) {
        if let Some(key) = self.practice.as_ref().map(|practice| practice.key.clone()) {
            self.start_practice(&key, cx);
        }
    }

    pub(super) fn render_practice(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let Some(practice) = &self.practice else {
            return div().into_any_element();
        };
        let player = self.review.origin.as_ref().and_then(|origin| origin.player);
        let players = self.practice_players(player, palette);
        let count = practice.positions.len();
        let head = h_flex()
            .gap(space::S)
            .min_h(px(24.))
            .text_size(font::BODY)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text::PAGE_PRACTICE),
            )
            .when(practice.status != Status::Done, |head| {
                head.child(widgets::caption(
                    text::analysis::of(practice.index + 1, count),
                    palette,
                ))
            })
            .child(div().flex_1())
            .child(
                Button::new("stop-practice")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("x"))
                    .tooltip(text::analysis::STOP_PRACTICE)
                    .accessibility_label(text::analysis::STOP_PRACTICE)
                    .on_click(cx.listener(|this, _, _, cx| this.stop_practice(cx))),
            );
        let answer_san = practice
            .current()
            .and_then(|(_, item)| san(self.root.variant(), &item.fen, &practice.answer()?))
            .unwrap_or_default();
        let body: Vec<AnyElement> = if practice.status == Status::Done {
            practice_done(practice, count, palette, cx)
        } else {
            self.practice_ongoing(practice, player, &answer_san, palette, cx)
        };
        let chart = self.review_chart(cx).map(|(points, judgments)| {
            let current = self
                .review(cx)
                .and_then(|review| self.review_ply(self.reviewed_plies(&review)));
            eval_chart(points, judgments, current, cx.entity().downgrade(), palette)
        });
        v_flex()
            .gap(space::S)
            .child(head)
            .children(players)
            .children(body)
            .children(chart)
            .into_any_element()
    }

    fn practice_players(&self, player: Option<Color>, palette: &Palette) -> Option<Div> {
        let named = self.review.origin.is_some()
            || !self.header(kchess_domain::pgn::tag::WHITE).is_empty()
            || !self.header(kchess_domain::pgn::tag::BLACK).is_empty();
        named.then(|| {
            h_flex()
                .flex_wrap()
                .gap_x(space::L)
                .gap_y(space::XS)
                .text_size(font::BODY)
                .children([Color::White, Color::Black].map(|color| {
                    h_flex()
                        .gap(space::S)
                        .min_w_0()
                        .child(widgets::side_dot(color))
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(self.player_name(color)),
                        )
                        .when(player == Some(color), |row| {
                            row.child(
                                div()
                                    .px(space::XS)
                                    .rounded(radii::SMALL)
                                    .bg(palette.accented)
                                    .text_size(font::CAPTION)
                                    .text_color(palette.text_muted)
                                    .child(text::analysis::YOU),
                            )
                        })
                }))
        })
    }

    fn played_line(&self, player: Option<Color>, palette: &Palette) -> Option<AnyElement> {
        self.played().map(|(_, label, judgment, color)| {
            let (_, glyph, tone) = classification_look(judgment.as_str(), palette.dark);
            let mover = if player == Some(color) {
                text::analysis::YOU_2.to_string()
            } else {
                self.player_name(color)
            };
            h_flex()
                .flex_wrap()
                .gap(space::XS)
                .text_size(font::BODY)
                .text_color(palette.text_muted)
                .child(text::analysis::played(&mover))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tone)
                        .child(format!("{label}{glyph}")),
                )
                .child(text::analysis::played_judged(judgment.as_str()))
                .into_any_element()
        })
    }

    fn practice_ongoing(
        &self,
        practice: &Practice,
        player: Option<Color>,
        answer_san: &str,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        use kchess_ui::text::analysis::{
            BACK_TO_THE_POSITION, FIND_A_BETTER_MOVE, FINISH, HINT, NEXT_MISTAKE, SHOW_SOLUTION,
            SKIP,
        };
        let played = self.played_line(player, palette);
        let status = match practice.status {
            Status::Find => status_line(FIND_A_BETTER_MOVE.into_any_element(), palette.text),
            Status::Wrong => status_line(
                text::analysis::isnt_the_best_move_try_again(&practice.tried_san)
                    .into_any_element(),
                judgment_color("blunder", palette.dark),
            ),
            Status::Solved => status_line(
                h_flex()
                    .gap(space::XS)
                    .child(icon("check").size(icon_size::MEDIUM))
                    .child(text::analysis::is_the_best_move(answer_san))
                    .into_any_element(),
                palette.success,
            ),
            _ => status_line(
                text::analysis::the_best_move_was(answer_san).into_any_element(),
                palette.text,
            ),
        };
        let last = practice.index + 1 >= practice.positions.len();
        let actions = if practice.hides_engine() {
            if self.at_position() {
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .child(
                        Button::new("practice-hint")
                            .small()
                            .when(practice.hinted, |button| button.primary())
                            .when(!practice.hinted, |button| button.outline())
                            .label(HINT)
                            .on_click(cx.listener(|this, _, _, cx| this.practice_hint(cx))),
                    )
                    .child(
                        Button::new("practice-solution")
                            .outline()
                            .small()
                            .label(SHOW_SOLUTION)
                            .on_click(cx.listener(|this, _, _, cx| this.practice_reveal(cx))),
                    )
                    .child(
                        Button::new("practice-skip")
                            .ghost()
                            .small()
                            .label(SKIP)
                            .on_click(cx.listener(|this, _, _, cx| this.practice_next(cx))),
                    )
            } else {
                h_flex().child(
                    Button::new("practice-back")
                        .primary()
                        .small()
                        .label(BACK_TO_THE_POSITION)
                        .on_click(cx.listener(|this, _, _, cx| this.show_position(cx))),
                )
            }
        } else {
            h_flex().child(
                Button::new("practice-next")
                    .primary()
                    .small()
                    .label(if last { FINISH } else { NEXT_MISTAKE })
                    .on_click(cx.listener(|this, _, _, cx| this.practice_next(cx))),
            )
        };
        played
            .into_iter()
            .chain([status.into_any_element(), actions.into_any_element()])
            .collect()
    }
}

pub(super) fn status_line(text: AnyElement, color: Hsla) -> Div {
    div().text_label().text_color(color).child(text)
}

fn practice_done(
    practice: &Practice,
    count: usize,
    palette: &Palette,
    cx: &Context<AnalysisPage>,
) -> Vec<AnyElement> {
    let found = practice
        .found_unhelped
        .iter()
        .filter(|found| **found)
        .count();
    vec![
        status_line(
            text::analysis::you_found_of(found, count).into_any_element(),
            palette.text,
        )
        .into_any_element(),
        h_flex()
            .gap(space::S)
            .child(
                Button::new("practice-again")
                    .primary()
                    .small()
                    .label(text::analysis::PRACTICE_AGAIN)
                    .on_click(cx.listener(|this, _, _, cx| this.practice_again(cx))),
            )
            .child(
                Button::new("practice-done")
                    .outline()
                    .small()
                    .label(text::analysis::DONE)
                    .on_click(cx.listener(|this, _, _, cx| this.stop_practice(cx))),
            )
            .into_any_element(),
    ]
}
