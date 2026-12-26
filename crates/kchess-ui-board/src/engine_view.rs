use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::chess;
use kchess_ui::theme::font;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{EngineLine, GameResult};
use kchess_ui::direction::h_flex;
use shakmaty::Color;

use crate::game::tree::{format_eval, pv_san, winning_chances};
use crate::theme::{Palette, Tint, radii, tint};
use crate::widgets::KeyboardFocus as _;
use crate::widgets::Pressable as _;
use kchess_domain::rules::lines_possible;
use kchess_domain::tree::PvMove;
use kchess_ui::theme::elevation::{Elevate as _, Elevation};
use kchess_ui::theme::font::TextRole as _;

pub const EVAL_BAR: Pixels = px(14.);
const PV_ROW: Pixels = px(34.);
const TARGET: Pixels = px(24.);
const PENDING_WIDTHS: [f32; 3] = [0.62, 0.48, 0.55];

pub(crate) type PlayLine = Rc<dyn Fn(&[String], usize, &mut Window, &mut App)>;

pub fn result_score(result: GameResult) -> &'static str {
    match result {
        GameResult::Draw => "½-½",
        result => result.as_str(),
    }
}

pub fn eval_said(line: Option<&EngineLine>, result: Option<GameResult>) -> String {
    if let Some(result) = result {
        return text::board::game_over(result_score(result));
    }
    let Some(line) = line else {
        return text::board::WAITING_FOR_THE_ENGINE.into();
    };
    let score = format_eval(Some(line));
    if let Some(moves) = score.strip_prefix("#−") {
        return text::board::black_mates_in(moves);
    }
    if let Some(moves) = score.strip_prefix('#') {
        return text::board::white_mates_in(moves);
    }
    let chances = winning_chances(Some(line));
    let leader = if chances > 0.05 {
        text::board::WHITE_IS_BETTER
    } else if chances < -0.05 {
        text::board::BLACK_IS_BETTER
    } else {
        text::board::EQUAL
    };
    format!("{score}, {leader}")
}

pub fn eval_bar(
    line: Option<&EngineLine>,
    orientation: Color,
    result: Option<GameResult>,
) -> Stateful<Div> {
    let known = line.is_some() || result.is_some();
    let white = match result {
        Some(GameResult::WhiteWins) => 1.,
        Some(GameResult::BlackWins) => 0.,
        Some(_) => 0.5,
        None => 0.5 + 0.5 * winning_chances(line),
    };
    let meter = div()
        .id("eval-bar")
        .role(Role::Meter)
        .aria_label(text::board::EVALUATION)
        .aria_value(eval_said(line, result))
        .aria_min_numeric_value(0.)
        .aria_max_numeric_value(100.)
        .when(known, |meter| {
            meter.aria_numeric_value((f64::from(white) * 100.).round())
        })
        .w(EVAL_BAR)
        .h_full()
        .flex_none();
    let bar = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let dark = chess::eval_black();
            window.paint_quad(fill(bounds, dark).corner_radii(radii::SMALL));
            if !known {
                let step = 8.;
                let height = bounds.size.height.as_f32();
                let width = bounds.size.width.as_f32();
                let mut offset = -width;
                while offset < height {
                    let mut stripe = PathBuilder::fill();
                    let end = radii::SMALL.as_f32().min(height / 2.);
                    let at = |x: f32, y: f32| {
                        point(
                            bounds.origin.x + px(x),
                            bounds.origin.y + px(y.clamp(end, height - end)),
                        )
                    };
                    stripe.move_to(at(0., offset + 4.));
                    stripe.line_to(at(0., offset + step));
                    stripe.line_to(at(width, offset + step - width));
                    stripe.line_to(at(width, offset + 4. - width));
                    stripe.close();
                    if let Ok(path) = stripe.build() {
                        window.paint_path(path, chess::eval_tick());
                    }
                    offset += step;
                }
                return;
            }
            let fill_height = bounds.size.height * white;
            let (white_part, ends) = if orientation == Color::White {
                (
                    Bounds::new(
                        point(bounds.origin.x, bounds.bottom() - fill_height),
                        size(bounds.size.width, fill_height),
                    ),
                    Corners {
                        bottom_left: radii::SMALL,
                        bottom_right: radii::SMALL,
                        ..Corners::default()
                    },
                )
            } else {
                (
                    Bounds::new(bounds.origin, size(bounds.size.width, fill_height)),
                    Corners {
                        top_left: radii::SMALL,
                        top_right: radii::SMALL,
                        ..Corners::default()
                    },
                )
            };
            window.paint_quad(fill(white_part, chess::eval_white()).corner_radii(ends));
            let middle = Bounds::new(
                point(bounds.origin.x, bounds.center().y - px(1.)),
                size(bounds.size.width, px(2.)),
            );
            window.paint_quad(fill(middle, chess::eval_middle()));
        },
    )
    .size_full();
    meter.child(bar)
}

pub struct EngineLines<'a> {
    pub beside: bool,
    pub fen: &'a str,
    pub variant: kchess_domain::variant::Variant,
    pub orientation: Color,
    pub lines: &'a [EngineLine],
    pub wanted: usize,
    pub searching: bool,
    pub ended: Option<&'static str>,
}

pub fn engine_lines(
    shown: EngineLines<'_>,
    on_play: PlayLine,
    palette: &Palette,
    figurine: crate::notation::Figurine,
) -> AnyElement {
    let EngineLines {
        beside,
        fen,
        variant,
        lines,
        wanted,
        searching,
        ended,
        orientation,
    } = shown;
    let awaited = if searching {
        lines_possible(variant, fen, wanted)
    } else {
        0
    };
    LinesView {
        beside,
        fen: fen.to_string(),
        variant,
        orientation,
        lines: lines.to_vec(),
        wanted,
        awaited,
        ended,
        on_play,
        palette: *palette,
        figurine,
    }
    .into_any_element()
}

const SCORE_CHIP_WIDTH: f32 = 55.;
const MOVES_X: Pixels = px(8. + SCORE_CHIP_WIDTH + 8.);

#[derive(Default)]
struct LinePreview {
    shown: Option<(usize, Vec<String>)>,
    board: Option<Entity<crate::board::ChessBoard>>,
}

impl LinePreview {
    fn show(
        &mut self,
        line: usize,
        moves: Vec<String>,
        state: crate::board::BoardState,
        cx: &mut Context<Self>,
    ) {
        if self.shown.as_ref() == Some(&(line, moves.clone())) {
            return;
        }
        self.shown = Some((line, moves));
        match &self.board {
            Some(board) => board.update(cx, |board, cx| board.set_state(state, cx)),
            None => self.board = Some(cx.new(|_| crate::board::ChessBoard::new(state))),
        }
        cx.notify();
    }

    fn hide(&mut self, cx: &mut Context<Self>) {
        if self.shown.take().is_some() {
            cx.notify();
        }
    }
}

#[derive(IntoElement)]
struct LinesView {
    beside: bool,
    fen: String,
    variant: kchess_domain::variant::Variant,
    orientation: Color,
    lines: Vec<EngineLine>,
    wanted: usize,
    awaited: usize,
    ended: Option<&'static str>,
    on_play: PlayLine,
    palette: Palette,
    figurine: crate::notation::Figurine,
}

impl LinesView {
    fn rows(
        &self,
        previewed: Option<(usize, usize)>,
        preview: &Entity<LinePreview>,
    ) -> Vec<AnyElement> {
        let palette = &self.palette;
        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(ended) = self.ended {
            rows.push(
                h_flex()
                    .h(PV_ROW * self.wanted.max(1) as f32)
                    .justify_center()
                    .text_color(palette.text_muted)
                    .child(ended)
                    .into_any_element(),
            );
        } else {
            for (index, line) in self.lines.iter().enumerate() {
                rows.push(self.line_row(index, line, previewed, preview));
            }
            for index in self.lines.len()..self.awaited {
                rows.push(pending_row(index, palette));
            }
            if rows.len() < self.wanted {
                let empty = self.wanted - rows.len();
                rows.push(div().h(PV_ROW * empty as f32).into_any_element());
            }
        }
        rows
    }

    fn line_row(
        &self,
        index: usize,
        line: &EngineLine,
        previewed: Option<(usize, usize)>,
        preview: &Entity<LinePreview>,
    ) -> AnyElement {
        let palette = &self.palette;
        let pv = line.pv.clone();
        let moves = pv_san(&self.fen, &pv, 12, self.variant);
        let eval_pv = pv.clone();
        h_flex()
            .h(PV_ROW)
            .gap(space::S)
            .px(space::S)
            .when(index > 0, |row| {
                row.border_t_1().border_color(palette.border)
            })
            .child(
                div()
                    .id((
                        if self.beside {
                            "second-pv-eval"
                        } else {
                            "pv-eval"
                        },
                        index,
                    ))
                    .test_support()
                    .role(Role::Button)
                    .keyboard_focus(palette.primary)
                    .aria_label(text::board::play_line(format_eval(Some(line))))
                    .w(px(SCORE_CHIP_WIDTH))
                    .flex_none()
                    .h(TARGET)
                    .flex()
                    .items_center()
                    .justify_center()
                    .px(space::S_NUDGE)
                    .rounded(radii::BOX)
                    .bg(palette.accented)
                    .font_weight(FontWeight::MEDIUM)
                    .font_features(crate::widgets::tabular())
                    .text_center()
                    .cursor_pointer()
                    .pressable_fill(tint(palette.primary, Tint::Soft), palette)
                    .on_click({
                        let on_play = self.on_play.clone();
                        move |_, window, cx| on_play(&eval_pv, 0, window, cx)
                    })
                    .child(format_eval(Some(line))),
            )
            .child(
                h_flex()
                    .min_w_0()
                    .overflow_hidden()
                    .children(moves.into_iter().enumerate().map(|(at, played)| {
                        self.move_chip(index, at, played, &pv, previewed, preview)
                    })),
            )
            .into_any_element()
    }

    fn move_chip(
        &self,
        index: usize,
        at: usize,
        played: PvMove,
        pv: &[String],
        previewed: Option<(usize, usize)>,
        preview: &Entity<LinePreview>,
    ) -> impl IntoElement + use<> {
        let palette = &self.palette;
        let (pv, on_play) = (pv.to_vec(), self.on_play.clone());
        let fill = tint(palette.primary, Tint::Soft);
        let state = crate::board::BoardState::preview(
            &played.fen,
            self.variant,
            self.orientation,
            Some(&played.uci),
        );
        let reached = pv[..(at + 1).min(pv.len())].to_vec();
        let preview = preview.clone();
        div()
            .id(SharedString::from(format!(
                "{}-{index}-{at}",
                if self.beside { "second-pv" } else { "pv" }
            )))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(played.label.clone())
            .flex_none()
            .h(TARGET)
            .min_w(TARGET)
            .flex()
            .items_center()
            .justify_center()
            .px(space::XXS)
            .rounded(radii::SMALL)
            .text_color(palette.toned)
            .cursor_pointer()
            .when(previewed == Some((index, at)), |shown| shown.bg(fill))
            .pressable_fill(fill, palette)
            .on_hover(move |&hovered, _, cx| {
                if hovered {
                    preview.update(cx, |preview, cx| {
                        preview.show(index, reached.clone(), state.clone(), cx)
                    });
                }
            })
            .on_click(move |_, window, cx| on_play(&pv, at, window, cx))
            .child(crate::notation::shown(
                &played.label,
                &self
                    .figurine
                    .as_ref()
                    .map(|figurine| figurine.in_color(palette.toned)),
            ))
    }
}

fn pending_row(index: usize, palette: &Palette) -> AnyElement {
    h_flex()
        .id(("pv-pending", index))
        .test_support()
        .role(Role::Status)
        .aria_label(text::board::LINE_STILL_CALCULATING)
        .h(PV_ROW)
        .gap(space::S)
        .px(space::S)
        .when(index > 0, |row| {
            row.border_t_1().border_color(palette.border)
        })
        .child(
            Skeleton::new()
                .w(px(SCORE_CHIP_WIDTH))
                .h(px(18.))
                .flex_none()
                .rounded(radii::BOX),
        )
        .child(
            Skeleton::new()
                .secondary()
                .w(relative(PENDING_WIDTHS[index % PENDING_WIDTHS.len()]))
                .h(px(10.))
                .rounded(radii::SMALL),
        )
        .into_any_element()
}

impl RenderOnce for LinesView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (fen, variant, lines, ended) = (&self.fen, self.variant, &self.lines, self.ended);
        let palette = &self.palette;
        let preview =
            window.use_keyed_state("engine-line-preview", cx, |_, _| LinePreview::default());
        let previewed = match (&preview.read(cx).shown, ended) {
            (Some((line, moves)), None)
                if lines
                    .get(*line)
                    .is_some_and(|shown| shown.pv.starts_with(moves)) =>
            {
                Some((*line, moves.len() - 1))
            }
            _ => None,
        };
        let board = previewed.and(preview.read(cx).board.clone());
        let previewed_move = previewed.and_then(|(line, at)| {
            pv_san(fen, &lines[line].pv, 12, variant)
                .into_iter()
                .nth(at)
                .map(|played| played.label)
        });
        let rows = self.rows(previewed, &preview);
        let hide = preview.clone();
        v_flex()
            .flex_none()
            .child(
                v_flex()
                    .id(if self.beside {
                        "second-engine-lines"
                    } else {
                        "engine-lines"
                    })
                    .test_support()
                    .text_size(font::BODY)
                    .border_1()
                    .border_color(palette.border)
                    .rounded(radii::BOX)
                    .bg(palette.bg)
                    .overflow_hidden()
                    .on_hover(move |&hovered, _, cx| {
                        if !hovered {
                            hide.update(cx, |preview, cx| preview.hide(cx));
                        }
                    })
                    .children(rows),
            )
            .children(board.zip(previewed_move).map(|(board, played)| {
                div().h_0().child(
                    deferred(
                        anchored()
                            .offset(point(MOVES_X, px(4.)))
                            .snap_to_window_with_margin(px(8.))
                            .child(
                                div()
                                    .id("pv-preview")
                                    .test_support()
                                    .aria_label(text::board::position_after(&played))
                                    .w(crate::board::PREVIEW_TIP + px(14.))
                                    .p(space::S_NUDGE)
                                    .bg(palette.elevated)
                                    .border_1()
                                    .border_color(palette.border)
                                    .rounded(radii::BOX)
                                    .elevate(Elevation::Raised, palette)
                                    .child(board),
                            ),
                    )
                    .with_priority(1),
                )
            }))
    }
}

pub struct EngineHead {
    pub switch: AnyElement,
    pub score: SharedString,
    pub live: bool,
    pub busy: bool,
    pub status: SharedString,
    pub failed: bool,
    pub after_status: Option<AnyElement>,
    pub actions: Option<AnyElement>,
}

const SPINNER_SLOT: Pixels = crate::widgets::SpinnerSize::BesideCaption.pixels();
const SPINNER_GAP: Pixels = px(4.);

pub fn engine_head(head: EngineHead, palette: &Palette) -> Div {
    h_flex()
        .gap(space::M)
        .child(head.switch)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .line_height(relative(1.25))
                .child(
                    div()
                        .text_size(font::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .pad_start(SPINNER_SLOT + SPINNER_GAP)
                        .truncate()
                        .child(text::board::STOCKFISH),
                )
                .child(
                    h_flex()
                        .gap(SPINNER_GAP)
                        .min_w_0()
                        .text_size(font::CAPTION)
                        .text_color(if head.failed {
                            palette.error
                        } else {
                            palette.text_muted
                        })
                        .child(
                            div()
                                .flex_none()
                                .size(SPINNER_SLOT)
                                .when(head.busy, |slot| {
                                    slot.child(crate::widgets::spinner(
                                        crate::widgets::SpinnerSize::BesideCaption,
                                    ))
                                }),
                        )
                        .child(
                            div()
                                .id("engine-status")
                                .test_support()
                                .truncate()
                                .font_features(crate::widgets::tabular())
                                .child(head.status),
                        )
                        .children(head.after_status),
                ),
        )
        .child(
            div()
                .id("engine-score")
                .test_support()
                .flex_none()
                .min_w(px(72.))
                .text_align_end()
                .text_heading()
                .font_features(crate::widgets::tabular())
                .text_color(if head.live {
                    palette.text
                } else {
                    palette.dimmed
                })
                .child(head.score),
        )
        .children(head.actions)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_bar_says_its_score_and_whom_it_favours() {
        use kchess_contracts::types::{EngineLine, GameResult};
        let line = |cp: Option<f64>, mate: Option<f64>| EngineLine {
            rank: 1,
            depth: 20.,
            cp,
            mate,
            pv: Vec::new(),
        };
        let said = |line: &EngineLine| super::eval_said(Some(line), None);
        assert_eq!(said(&line(Some(40.), None)), "+0.4, White is better");
        assert_eq!(said(&line(Some(-150.), None)), "−1.5, Black is better");
        assert_eq!(said(&line(Some(0.), None)), "0.0, equal");
        assert_eq!(said(&line(None, Some(3.))), "White mates in 3");
        assert_eq!(said(&line(None, Some(-2.))), "Black mates in 2");
        assert_eq!(super::eval_said(None, None), "Waiting for the engine");
        assert_eq!(
            super::eval_said(None, Some(GameResult::Draw)),
            "Game over, ½-½"
        );
    }

    #[test]
    fn a_level_position_is_said_in_the_chosen_language() {
        use kchess_ui::text::{Language, use_language_on_this_thread};
        let level = kchess_contracts::types::EngineLine {
            rank: 1,
            depth: 20.,
            cp: Some(0.),
            mate: None,
            pv: Vec::new(),
        };
        use_language_on_this_thread(Some(Language::German));
        let said = super::eval_said(Some(&level), None);
        use_language_on_this_thread(None);
        assert!(said.ends_with(", ausgeglichen"), "{said}");
    }
}
