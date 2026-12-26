use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_nav::link::Link;
use shakmaty::variant::VariantPosition;
use shakmaty::{Color, Position as _};

use crate::engine::LINES;
use crate::theme::Palette;
use crate::{BooksPage, widgets};

fn first_move(start: &VariantPosition) -> widgets::FirstMove {
    widgets::FirstMove {
        number: usize::try_from(start.fullmoves().get()).unwrap_or(1),
        black: start.turn() == Color::Black,
    }
}

impl BooksPage {
    fn render_position_row(
        &self,
        has_position: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let side_to_move = self
            .study
            .as_ref()
            .map(|study| {
                study
                    .moves
                    .last()
                    .map_or(study.start.turn(), |(_, _, position)| position.turn())
            })
            .unwrap_or(Color::White);
        let at_diagram = self
            .study
            .as_ref()
            .is_some_and(|study| study.moves.is_empty());
        let page = cx.entity().downgrade();
        let leave = |take: fn(&Self) -> Option<(Setup, Color)>,
                     run: fn((Setup, Color), &mut Window, &mut App)| {
            let page = page.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let taken = page.upgrade().and_then(|page| take(page.read(cx)));
                if let Some(taken) = taken {
                    run(taken, window, cx);
                }
            }
        };
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .child(
                Button::new("books-side")
                    .small()
                    .outline()
                    .icon(icon("arrow-left-right"))
                    .label(if side_to_move == Color::White {
                        text::books::WHITE_TO_MOVE
                    } else {
                        text::books::BLACK_TO_MOVE
                    })
                    .tooltip(text::books::SWITCH_THE_SIDE_TO_MOVE)
                    .disabled(!at_diagram)
                    .on_click(cx.listener(|this, _, _, cx| this.switch_side(cx))),
            )
            .child(
                Button::new("books-flip")
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .ghost()
                    .icon(icon("arrow-up-down"))
                    .accessibility_label(text::FLIP_BOARD)
                    .disabled(!has_position)
                    .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
            )
            .child(
                Button::new("books-edit")
                    .small()
                    .ghost()
                    .icon(icon("pencil-ruler"))
                    .label(text::books::EDIT_POSITION)
                    .disabled(!has_position && self.unreadable_fen.is_none())
                    .on_click(leave(Self::to_edit, |(setup, orientation), window, cx| {
                        kchess_ui_nav::link::follow(
                            Link::EditPosition { setup, orientation },
                            window,
                            cx,
                        )
                    })),
            )
            .child(
                Button::new("books-analyse")
                    .small()
                    .ghost()
                    .icon(icon("microscope"))
                    .label(text::books::ANALYSE)
                    .disabled(!has_position)
                    .on_click(leave(
                        Self::to_analyse,
                        |(setup, orientation), window, cx| {
                            kchess_ui_board::analysis::open(
                                kchess_ui_board::analysis::Open::Setup { setup, orientation },
                                window,
                                cx,
                            )
                        },
                    )),
            )
    }

    fn render_move_actions(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .gap(space::S)
            .child(
                Button::new("books-take-back")
                    .small()
                    .outline()
                    .icon(icon("undo-2"))
                    .label(text::books::TAKE_BACK)
                    .on_click(cx.listener(|this, _, _, cx| this.take_back(cx))),
            )
            .child(
                Button::new("books-restart")
                    .small()
                    .ghost()
                    .icon(icon("rotate-ccw"))
                    .label(text::books::BACK_TO_THE_DIAGRAM)
                    .on_click(cx.listener(|this, _, _, cx| this.restart(cx))),
            )
    }

    pub(crate) fn render_panel(
        &self,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.engine_active(cx);
        let ended = self.ended();
        let head = self.render_engine_head(active, ended, palette, cx);
        let page = cx.entity().downgrade();
        let lines = self.study.as_ref().filter(|_| active).map(|study| {
            crate::engine_view::engine_lines(
                crate::engine_view::EngineLines {
                    beside: false,
                    fen: kchess_domain::rules::make_fen(study.position()),
                    variant: Variant::Standard,
                    orientation: study.orientation,
                    lines: self.engine.lines().to_vec(),
                    wanted: LINES as usize,
                    searching: self.engine.searching(),
                    ended: ended
                        .map(|_| text::books::NOTHING_TO_ANALYSE)
                        .map(kchess_ui::text::Message::as_str),
                },
                std::rc::Rc::new(move |pv: &[String], at, _: &mut Window, cx: &mut App| {
                    let moves = pv[..(at + 1).min(pv.len())].to_vec();
                    page.update(cx, |page, cx| page.play(&moves, cx)).ok();
                }),
                palette,
                crate::notation::figurine(cx),
            )
        });
        let has_position = self.study.is_some();
        let moves = self
            .study
            .as_ref()
            .filter(|study| !study.moves.is_empty())
            .map(|study| {
                let sans: Vec<String> = study.moves.iter().map(|(_, san, _)| san.clone()).collect();
                let page = cx.entity().downgrade();
                widgets::moves_list(
                    "books-moves",
                    widgets::MoveSheet {
                        sans: &sans,
                        shown: sans.len(),
                        first: first_move(&study.start),
                    },
                    SharedString::new_static(""),
                    move |ply, _, cx| {
                        page.update(cx, |page, cx| page.back_to(ply, cx)).ok();
                    },
                    crate::notation::figurine(cx),
                    palette,
                )
            });
        let position_row = self.render_position_row(has_position, cx);
        let doubtful = self
            .study
            .as_ref()
            .filter(|study| study.moves.is_empty() && !study.doubtful.is_empty())
            .is_some();
        v_flex()
            .id("books-panel")
            .size_full()
            .min_w_0()
            .p(space::L)
            .gap(space::M)
            .overflow_y_scroll()
            .child(position_row)
            .child(head)
            .children(lines)
            .when(doubtful, |panel| {
                panel.child(widgets::hint(
                    text::books::CHECK_THE_RINGED_SQUARES,
                    palette,
                ))
            })
            .when_some(moves, |panel, moves| {
                panel.child(
                    v_flex()
                        .gap(space::S)
                        .child(div().w_full().child(moves))
                        .child(self.render_move_actions(cx)),
                )
            })
            .when_some(self.problem.clone(), |panel, problem| {
                panel.child(
                    div()
                        .id("books-problem")
                        .test_support()
                        .text_size(font::BODY)
                        .text_color(palette.error)
                        .child(problem),
                )
            })
            .when(!has_position && self.book.is_some(), |panel| {
                panel.child(widgets::hint(
                    text::books::CLICK_A_DIAGRAM_TO_SET_IT,
                    palette,
                ))
            })
    }
}
