use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{IndexPath, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_domain::trainer::questions::{
    Answer, HINTS, MOST_POINTS, Question, earned, has_questions, question_in, questions,
    with_question,
};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::theme::{font, icon_size};
use kchess_ui::{icon, space, text};
use shakmaty::Color;

use super::AnalysisPage;
use super::position::position_of;
use super::practice::{Status, status_line};
use crate::game::tree::{moves_of, path_of};
use crate::theme::{Palette, judgment_color};
use crate::widgets::{self, Choice};
use shakmaty::Position as _;

pub(super) struct Quiz {
    questions: Vec<(String, Question)>,
    index: usize,
    status: Status,
    tried_san: String,
    found_san: String,
    feedback: String,
    hints: usize,
    wrong: u32,
    earned: u32,
    navigation: u64,
    orientation_before: Color,
}

impl Quiz {
    fn current(&self) -> Option<&(String, Question)> {
        self.questions.get(self.index)
    }

    pub(super) fn hides_answer(&self) -> bool {
        matches!(self.status, Status::Find | Status::Wrong)
    }

    fn possible(&self) -> u32 {
        self.questions
            .iter()
            .filter_map(|(_, question)| question.best())
            .map(|answer| answer.points)
            .sum()
    }
}

fn parent_of(path: &str) -> Option<(String, String)> {
    let mut moves = moves_of(path);
    let uci = moves.pop()?;
    Some((path_of(&moves), uci))
}

impl AnalysisPage {
    pub(super) fn has_questions(&self) -> bool {
        has_questions(&self.root)
    }

    pub(super) fn start_quiz(&mut self, cx: &mut Context<Self>) {
        let questions = questions(&self.root);
        if questions.is_empty() {
            return;
        }
        self.stop_practice(cx);
        self.stop_computer_practice(cx);
        let orientation_before = self
            .quiz
            .as_ref()
            .map_or(self.orientation, |quiz| quiz.orientation_before);
        self.quiz = Some(Quiz {
            questions,
            index: 0,
            status: Status::Find,
            tried_san: String::new(),
            found_san: String::new(),
            feedback: String::new(),
            hints: 0,
            wrong: 0,
            earned: 0,
            navigation: self.navigation,
            orientation_before,
        });
        self.show_question(cx);
    }

    pub(super) fn stop_quiz(&mut self, cx: &mut Context<Self>) {
        if let Some(quiz) = self.quiz.take() {
            self.orientation = quiz.orientation_before;
            self.engine_changed(cx);
        }
    }

    pub(super) fn check_quiz(&mut self, cx: &mut Context<Self>) {
        let gone = self.quiz.as_ref().is_some_and(|quiz| {
            quiz.navigation != self.navigation
                || quiz
                    .current()
                    .is_some_and(|(path, _)| self.root.existing_path(path) != *path)
        });
        if gone {
            self.stop_quiz(cx);
        }
    }

    fn at_question(&self) -> bool {
        self.quiz
            .as_ref()
            .and_then(Quiz::current)
            .is_some_and(|(path, _)| self.path == *path)
    }

    fn show_question(&mut self, cx: &mut Context<Self>) {
        let Some((path, _)) = self.quiz.as_ref().and_then(Quiz::current).cloned() else {
            return;
        };
        if let Some(position) = position_of(self.root.variant(), &self.root.node_at(&path).fen) {
            self.orientation = position.turn();
        }
        self.go_to(&path, cx);
    }

    pub(super) fn quiz_hint(&self) -> Option<Option<shakmaty::Square>> {
        let quiz = self.quiz.as_ref().filter(|quiz| quiz.hides_answer())?;
        let (_, question) = quiz.current()?;
        let hint = (self.at_question() && quiz.hints > question.hints.len())
            .then(|| question.best()?.uci.get(0..2)?.parse().ok())
            .flatten();
        Some(hint)
    }

    pub(super) fn quiz_attempt(&mut self, uci: &str, cx: &mut Context<Self>) -> Option<bool> {
        if !self.at_question() {
            return None;
        }
        let position = position_of(self.root.variant(), &self.node().fen)?;
        let played = kchess_domain::position::play_uci(&position, uci)?;
        let quiz = self.quiz.as_mut().filter(|quiz| quiz.hides_answer())?;
        let (_, question) = quiz.current()?;
        let Some(answer) = question.answer(&played.uci).cloned() else {
            quiz.tried_san = played.san;
            quiz.wrong += 1;
            quiz.status = Status::Wrong;
            self.redraw(cx);
            self.board.update(cx, |board, cx| board.undo_move(cx));
            return Some(false);
        };
        let helped = u32::try_from(quiz.hints).unwrap_or(u32::MAX) + quiz.wrong;
        quiz.earned += earned(answer.points, helped);
        quiz.status = Status::Solved;
        quiz.found_san = played.san;
        quiz.feedback = answer.feedback;
        Some(self.play_move(uci, cx))
    }

    fn quiz_help(&mut self, cx: &mut Context<Self>) {
        if let Some(quiz) = &mut self.quiz {
            quiz.hints += 1;
        }
        self.redraw(cx);
    }

    fn quiz_reveal(&mut self, cx: &mut Context<Self>) {
        self.show_question(cx);
        let position = position_of(self.root.variant(), &self.node().fen);
        let Some(quiz) = &mut self.quiz else { return };
        let Some(answer) = quiz
            .current()
            .and_then(|(_, question)| question.best())
            .cloned()
        else {
            return;
        };
        quiz.found_san = position
            .and_then(|position| kchess_domain::position::play_uci(&position, &answer.uci))
            .map(|played| played.san)
            .unwrap_or_default();
        quiz.feedback = answer.feedback;
        quiz.status = Status::Revealed;
        self.play_move(&answer.uci, cx);
    }

    fn quiz_next(&mut self, cx: &mut Context<Self>) {
        let Some(quiz) = &mut self.quiz else { return };
        if quiz.index + 1 >= quiz.questions.len() {
            quiz.status = Status::Done;
            self.redraw(cx);
            return;
        }
        quiz.index += 1;
        quiz.status = Status::Find;
        quiz.hints = 0;
        quiz.wrong = 0;
        self.show_question(cx);
    }

    pub(super) fn render_quiz(
        &self,
        quiz: &Quiz,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let count = quiz.questions.len();
        let done = quiz.status == Status::Done;
        let head = h_flex()
            .gap(space::S)
            .min_h(px(24.))
            .text_size(font::BODY)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(text::analysis::TRAINING_QUESTION),
            )
            .when(!done, |head| {
                head.child(widgets::caption(
                    text::analysis::of(quiz.index + 1, count),
                    palette,
                ))
            })
            .child(div().flex_1())
            .child(
                Button::new("stop-quiz")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("x"))
                    .tooltip(text::analysis::STOP_THE_QUESTIONS)
                    .accessibility_label(text::analysis::STOP_THE_QUESTIONS)
                    .on_click(cx.listener(|this, _, _, cx| this.stop_quiz(cx))),
            );
        let points = text::analysis::points_of(quiz.earned, quiz.possible());
        let body = match quiz.current() {
            Some((_, question)) if !done => self.quiz_ongoing(quiz, question, palette, cx),
            _ => vec![
                status_line(points.clone().into_any_element(), palette.text)
                    .id("quiz-points")
                    .test_support()
                    .aria_label(points)
                    .into_any_element(),
                h_flex()
                    .gap(space::S)
                    .child(
                        Button::new("quiz-again")
                            .primary()
                            .small()
                            .label(text::analysis::ANSWER_AGAIN)
                            .on_click(cx.listener(|this, _, _, cx| this.start_quiz(cx))),
                    )
                    .child(
                        Button::new("quiz-done")
                            .outline()
                            .small()
                            .label(text::analysis::DONE)
                            .on_click(cx.listener(|this, _, _, cx| this.stop_quiz(cx))),
                    )
                    .into_any_element(),
            ],
        };
        v_flex()
            .flex_none()
            .gap(space::S)
            .child(head)
            .children(body)
            .into_any_element()
    }

    fn quiz_buttons(more_hints: bool, cx: &Context<Self>) -> AnyElement {
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .when(more_hints, |row| {
                row.child(
                    Button::new("quiz-hint")
                        .outline()
                        .small()
                        .label(text::analysis::HINT)
                        .on_click(cx.listener(|this, _, _, cx| this.quiz_help(cx))),
                )
            })
            .child(
                Button::new("quiz-solution")
                    .outline()
                    .small()
                    .label(text::analysis::SHOW_SOLUTION)
                    .on_click(cx.listener(|this, _, _, cx| this.quiz_reveal(cx))),
            )
            .child(
                Button::new("quiz-skip")
                    .ghost()
                    .small()
                    .label(text::analysis::SKIP)
                    .on_click(cx.listener(|this, _, _, cx| this.quiz_next(cx))),
            )
            .into_any_element()
    }

    fn quiz_ongoing(
        &self,
        quiz: &Quiz,
        question: &Question,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let asked = if question.text.is_empty() {
            text::analysis::FIND_THE_MOVE.to_string()
        } else {
            question.text.clone()
        };
        let mut lines = vec![
            status_line(asked.clone().into_any_element(), palette.text)
                .id("quiz-question")
                .test_support()
                .aria_label(asked)
                .into_any_element(),
        ];
        let said = match quiz.status {
            Status::Wrong => Some((
                text::analysis::isnt_it_try_again(&quiz.tried_san).into_any_element(),
                judgment_color("blunder", palette.dark),
            )),
            Status::Solved => Some((
                h_flex()
                    .gap(space::XS)
                    .child(icon("check").size(icon_size::MEDIUM))
                    .child(text::analysis::is_right(&quiz.found_san))
                    .into_any_element(),
                palette.success,
            )),
            Status::Revealed => Some((
                text::analysis::the_move_was(&quiz.found_san).into_any_element(),
                palette.text,
            )),
            Status::Find | Status::Done => None,
        };
        lines.extend(said.map(|(said, color)| status_line(said, color).into_any_element()));
        let note = |note: &str| {
            div()
                .text_size(font::BODY)
                .text_color(palette.text_muted)
                .child(note.to_string())
                .into_any_element()
        };
        if !quiz.hides_answer() {
            let last = quiz.index + 1 >= quiz.questions.len();
            lines.extend((!quiz.feedback.is_empty()).then(|| note(&quiz.feedback)));
            lines.push(
                h_flex()
                    .child(
                        Button::new("quiz-next")
                            .primary()
                            .small()
                            .label(if last {
                                text::analysis::FINISH
                            } else {
                                text::analysis::NEXT_QUESTION
                            })
                            .on_click(cx.listener(|this, _, _, cx| this.quiz_next(cx))),
                    )
                    .into_any_element(),
            );
            return lines;
        }
        lines.extend(
            question
                .hints
                .iter()
                .enumerate()
                .take(quiz.hints)
                .map(|(index, hint)| {
                    div()
                        .id(("quiz-hint-shown", index))
                        .test_support()
                        .aria_label(hint.clone())
                        .child(note(hint))
                        .into_any_element()
                }),
        );
        if !self.at_question() {
            lines.push(
                h_flex()
                    .child(
                        Button::new("quiz-back")
                            .primary()
                            .small()
                            .label(text::analysis::BACK_TO_THE_POSITION)
                            .on_click(cx.listener(|this, _, _, cx| this.show_question(cx))),
                    )
                    .into_any_element(),
            );
            return lines;
        }
        lines.push(Self::quiz_buttons(quiz.hints <= question.hints.len(), cx));
        lines
    }

    pub(super) fn open_question(
        &mut self,
        path: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((parent, uci)) = parent_of(path) else {
            return;
        };
        let known = question_in(
            self.root
                .node_at(&parent)
                .comments
                .as_deref()
                .unwrap_or_default(),
        )
        .unwrap_or_default();
        let page = cx.entity().downgrade();
        let dialog = cx.new(|cx| QuestionDialog::new(page, (parent, uci), known, window, cx));
        widgets::open_dialog(window, cx, move |modal, _, _| {
            let submit = dialog.clone();
            modal
                .title(text::analysis::TRAINING_QUESTION)
                .w(DialogSize::Small)
                .child(dialog.clone())
                .on_ok(move |_, window, cx| {
                    submit.update(cx, |dialog, cx| dialog.save(window, cx));
                    false
                })
        });
    }

    fn set_question(&mut self, path: &str, question: Option<&Question>, cx: &mut Context<Self>) {
        if self.root.existing_path(path) != path {
            return;
        }
        let node = self.root.node_at_mut(path);
        let comment = node.comments.take().unwrap_or_default().join("\n\n");
        let next = with_question(&comment, question);
        node.comments = (!next.is_empty()).then(|| vec![next]);
        self.changed(cx);
    }
}

struct QuestionDialog {
    page: WeakEntity<AnalysisPage>,
    path: String,
    uci: String,
    known: Question,
    question: Entity<InputState>,
    hints: [Entity<InputState>; HINTS],
    feedback: Entity<InputState>,
    points: Entity<SelectState<Vec<Choice>>>,
}

impl QuestionDialog {
    fn new(
        page: WeakEntity<AnalysisPage>,
        (path, uci): (String, String),
        known: Question,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let answer = known.answer(&uci).cloned();
        let points = answer.as_ref().map_or(MOST_POINTS, |answer| answer.points);
        let mut field = |value: String, hint: text::Message| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder_in_language(hint, window, cx)
                    .default_value(value)
            })
        };
        let question = field(known.text.clone(), text::analysis::FIND_THE_MOVE);
        let hint = |index: usize| known.hints.get(index).cloned().unwrap_or_default();
        let hints = [
            field(hint(0), text::analysis::FIRST_HINT),
            field(hint(1), text::analysis::SECOND_HINT),
        ];
        let feedback = field(
            answer.map(|answer| answer.feedback).unwrap_or_default(),
            text::analysis::SAID_WHEN_FOUND,
        );
        let choices: Vec<Choice> = (1..=MOST_POINTS)
            .map(|points| Choice::new(points.to_string(), points.to_string()))
            .collect();
        let row = points.clamp(1, MOST_POINTS) as usize - 1;
        let points = cx.new(|cx| SelectState::new(choices, Some(IndexPath::new(row)), window, cx));
        question.update(cx, |input, cx| input.focus(window, cx));
        QuestionDialog {
            page,
            path,
            uci,
            known,
            question,
            hints,
            feedback,
            points,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = |field: &Entity<InputState>| field.read(cx).value().trim().to_string();
        let points = self
            .points
            .read(cx)
            .selected_index(cx)
            .map_or(MOST_POINTS, |index| index.row as u32 + 1);
        let asked = Question {
            text: typed(&self.question),
            hints: self
                .hints
                .iter()
                .map(typed)
                .filter(|hint| !hint.is_empty())
                .collect(),
            answers: self.known.answers.clone(),
        }
        .with_answer(Answer {
            uci: self.uci.clone(),
            feedback: typed(&self.feedback),
            points,
        });
        self.keep(Some(asked), window, cx);
    }

    fn keep(&mut self, asked: Option<Question>, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        self.page
            .update(cx, |page, cx| {
                page.set_question(&self.path, asked.as_ref(), cx)
            })
            .ok();
    }
}

impl Render for QuestionDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let field = |label: text::Message, input: &Entity<InputState>| {
            v_flex()
                .gap(space::XS)
                .child(widgets::caption(label, &palette))
                .child(Input::new(input).aria_label(label))
        };
        let remove = self.known.answer(&self.uci).is_some().then(|| {
            Button::new("question-remove")
                .ghost()
                .danger()
                .label(text::analysis::REMOVE_QUESTION)
                .on_click(cx.listener(|this, _, window, cx| {
                    let left = this.known.clone().without_answer(&this.uci);
                    this.keep(left, window, cx);
                }))
                .into_any_element()
        });
        v_flex()
            .gap(space::M)
            .child(field(text::analysis::QUESTION, &self.question))
            .child(field(text::analysis::FIRST_HINT, &self.hints[0]))
            .child(field(text::analysis::SECOND_HINT, &self.hints[1]))
            .child(field(text::analysis::SAID_WHEN_FOUND, &self.feedback))
            .child(crate::widgets::setting_row(
                div().flex_1().child(text::analysis::POINTS),
                div().w(px(80.)).child(
                    Select::new(&self.points)
                        .small()
                        .accessibility_label(text::analysis::POINTS),
                ),
            ))
            .child(widgets::dialog_footer(
                None,
                remove,
                [
                    Button::new("question-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("question-save")
                        .primary()
                        .label(text::analysis::SAVE_QUESTION)
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}
