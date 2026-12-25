use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Redo, Undo};
use gpui_kit::component::select::Select;
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::chess;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;
use kchess_ui::theme::{Palette, Tint, radii, tint};
use kchess_ui::widgets::{self, KeyboardFocus as _, Pill, Pressable as _, Tone};
use kchess_ui_audio::voice::control::BarSpec;
use kchess_ui_board::board::{self, EditTool, PieceGhost, SparePiece, looks};
use kchess_ui_board::game::surface::TakesKeys as _;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN};
use shakmaty::{Color, Piece};

use crate::{Action, CASTLING, EditorPage, ROLES, SPARE_ROWS, VOICE_BAR};

impl EditorPage {
    fn render_spare_piece(
        &self,
        piece: Piece,
        set: &str,
        (across, cell): (Pixels, Pixels),
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (color, role) = (piece.color, piece.role);
        let selected = self.tool == EditTool::Place(piece);
        let image = SharedString::from(looks::piece_path(set, piece));
        let ghost = image.clone();
        let label = format!(
            "{} {}",
            if color == Color::White {
                text::SIDE_WHITE
            } else {
                text::SIDE_BLACK
            },
            text::piece_named(kchess_domain::material::name(role)).as_str()
        );
        div()
            .id(SharedString::from(format!("spare-{color:?}-{role:?}")))
            .test_support()
            .role(gpui_kit::Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(label.clone())
            .aria_selected(selected)
            .flex_1()
            .h(cell)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radii::BOX)
            .cursor_pointer()
            .map(|spare| chosen(spare, selected, palette))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| this.choose_tool(EditTool::Place(piece), cx)),
            )
            .on_click(
                cx.listener(move |this, _, _, cx| this.choose_tool(EditTool::Place(piece), cx)),
            )
            .on_drag(SparePiece(piece), move |_, _, _, cx| {
                cx.new(|_| PieceGhost {
                    image: ghost.clone(),
                })
            })
            .child(
                h_flex()
                    .w(across * 0.86)
                    .h(cell * 0.86)
                    .justify_center()
                    .rounded(radii::BOX)
                    .bg(chess::light_square())
                    .child(img(image).size(cell * 0.86)),
            )
            .into_any_element()
    }

    fn render_spares(
        &self,
        color: Color,
        set: &str,
        width: Pixels,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> impl IntoElement {
        let across = (width - px(10.) - px(4.) * 7.) / 8.;
        let cell = across.min(SPARE_ROWS);
        let tool_button = |id: &'static str,
                           tool: EditTool,
                           glyph: gpui_kit::component::Icon,
                           label: &'static str,
                           cx: &mut Context<Self>| {
            let selected = self.tool == tool;
            div()
                .id(SharedString::from(format!("{id}-{color:?}")))
                .test_support()
                .role(gpui_kit::Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(label)
                .aria_selected(selected)
                .flex_1()
                .h(cell)
                .flex()
                .items_center()
                .justify_center()
                .rounded(radii::BOX)
                .text_color(if selected {
                    palette.text
                } else {
                    palette.text_muted
                })
                .cursor_pointer()
                .map(|spare| chosen(spare, selected, palette))
                .tooltip(move |window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(label).build(window, cx)
                })
                .on_click(cx.listener(move |this, _, _, cx| this.choose_tool(tool, cx)))
                .child(glyph.size(icon_size::LARGE))
        };
        let pieces = ROLES.map(|role| {
            self.render_spare_piece(Piece { color, role }, set, (across, cell), palette, cx)
        });
        h_flex()
            .gap(space::XS)
            .p(space::XS)
            .rounded(radii::BOX)
            .border_1()
            .border_color(palette.border)
            .bg(palette.elevated)
            .child(tool_button(
                "move-pieces",
                EditTool::Pointer,
                icon("mouse-pointer-2"),
                text::editor::MOVE_PIECES.as_str(),
                cx,
            ))
            .children(pieces)
            .child(tool_button(
                "remove-pieces",
                EditTool::Trash,
                icon("trash-2"),
                text::editor::REMOVE_PIECES.as_str(),
                cx,
            ))
    }

    fn render_board_column(
        &self,
        board_size: Pixels,
        set: &str,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let (top, bottom) = if self.orientation == Color::White {
            (Color::Black, Color::White)
        } else {
            (Color::White, Color::Black)
        };
        v_flex()
            .w(board_size)
            .flex_none()
            .gap(space::S)
            .child(self.render_spares(top, set, board_size, cx, palette))
            .child(board::resizable(&self.board))
            .child(self.render_spares(bottom, set, board_size, cx, palette))
            .child(
                h_flex().child(
                    self.voice.bar(
                        cx.entity().downgrade(),
                        |this: &mut Self| &mut this.voice,
                        BarSpec {
                            id: "editor-voice",
                            hint: text::editor::SAY_WHITE_KNIGHT_F_THREE_REMOVE.as_str(),
                            active: true,
                            grammar: kchess_domain::voice::grammar(
                                kchess_domain::voice::Grammar::Editor,
                            )
                            .to_vec(),
                        },
                        cx,
                    ),
                ),
            )
    }

    fn render_turn(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        let turn = self.setup.turn;
        v_flex()
            .gap(space::S)
            .child(field_label(text::editor::SIDE_TO_MOVE.as_str(), palette))
            .child(widgets::pills(
                "editor-turn",
                [text::SIDE_WHITE, text::SIDE_BLACK]
                    .into_iter()
                    .map(|text| Pill {
                        icon: None,
                        label: text.into(),
                        badge: None,
                        disabled: false,
                    })
                    .collect(),
                usize::from(turn == Color::Black),
                {
                    let page = cx.entity().downgrade();
                    move |index, _, cx| {
                        let turn = if index == 1 {
                            Color::Black
                        } else {
                            Color::White
                        };
                        page.update(cx, |page, cx| page.set_turn(turn, cx)).ok();
                    }
                },
                false,
                palette,
            ))
    }

    fn render_castling(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        let available = kchess_domain::editor::castling_available(&self.setup.board);
        let castling = CASTLING.map(|(key, text)| {
            let allowed = available.has(key);
            Checkbox::new(SharedString::from(format!("castling-{key}")))
                .label(text.text())
                .min_h(px(24.))
                .items_center()
                .checked(self.setup.castling.has(key) && allowed)
                .disabled(!allowed)
                .when(!allowed, |checkbox| {
                    checkbox.tooltip(text::editor::NEEDS_THE_KING_ON_ITS_BACK)
                })
                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                    this.setup.castling.set(key, *checked);
                    this.changed(cx);
                }))
                .into_any_element()
        });
        let [k, q, bk, bq] = castling;
        v_flex()
            .gap(space::S)
            .child(field_label(text::editor::CASTLING.as_str(), palette))
            .child(
                v_flex()
                    .gap(space::S)
                    .text_size(font::BODY)
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_x(space::M)
                            .gap_y(space::S)
                            .child(div().flex_grow(1.).child(k))
                            .child(div().flex_grow(1.).child(q)),
                    )
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_x(space::M)
                            .gap_y(space::S)
                            .child(div().flex_grow(1.).child(bk))
                            .child(div().flex_grow(1.).child(bq)),
                    ),
            )
    }

    fn render_fen_box(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        v_flex()
            .gap(space::S)
            .child(field_label("FEN", palette))
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.fen_input)
                                .small()
                                .text_size(font::SMALL)
                                .font_family("Menlo")
                                .aria_label("FEN"),
                        ),
                    )
                    .child(
                        Button::new("copy-fen")
                            .outline()
                            .small()
                            .size(kchess_ui::widgets::ICON_TARGET)
                            .icon(icon("copy"))
                            .tooltip_with_action(
                                text::editor::COPY_FEN,
                                &gpui_kit::component::input::Copy,
                                None,
                            )
                            .accessibility_label(text::editor::COPY_FEN)
                            .on_click(cx.listener(|this, _, window, cx| this.copy_fen(window, cx))),
                    ),
            )
            .children(self.fen_error.as_ref().map(|error| {
                div()
                    .text_size(font::SMALL)
                    .text_color(palette.error)
                    .child(text::said(error))
            }))
    }

    fn render_panel_actions(&self, blocked: bool, palette: &Palette, cx: &Context<Self>) -> Div {
        v_flex()
            .flex_none()
            .pt(space::M)
            .border_t_1()
            .border_color(palette.border)
            .gap(space::S)
            .child(
                Button::new("analyse-position")
                    .primary()
                    .w_full()
                    .icon(icon("microscope"))
                    .label(text::editor::ANALYSE_THIS_POSITION)
                    .disabled(blocked)
                    .on_click(cx.listener(|this, _, window, cx| this.analyse(window, cx))),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .child(
                        Button::new("play-stockfish")
                            .outline()
                            .flex_1()
                            .icon(icon("cpu"))
                            .label(text::editor::PLAY_STOCKFISH)
                            .disabled(blocked)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.act(Action::PlayStockfish, window, cx)
                            })),
                    )
                    .child(
                        Button::new("play-friend")
                            .outline()
                            .flex_1()
                            .icon(icon("users"))
                            .label(text::editor::PLAY_A_FRIEND_HERE)
                            .disabled(blocked)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.act(Action::PlayFriend, window, cx)
                            })),
                    ),
            )
    }

    fn render_board_tools(&self, cx: &Context<Self>) -> Div {
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .child(
                div().flex_1().min_w(px(160.)).child(
                    Select::new(&self.preset_select)
                        .placeholder(text::editor::SET_THE_BOARD)
                        .search_placeholder(text::editor::SEARCH_POSITIONS)
                        .menu_max_h(px(360.))
                        .accessibility_label(text::editor::SET_THE_BOARD),
                ),
            )
            .child(
                Button::new("flip-board")
                    .outline()
                    .icon(icon("arrow-up-down"))
                    .label(text::FLIP_BOARD)
                    .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
            )
    }
}

fn chosen<E: StatefulInteractiveElement + Styled>(cell: E, selected: bool, palette: &Palette) -> E {
    let cell = cell.border_2().border_color(transparent_black());
    if selected {
        cell.bg(tint(palette.primary, Tint::Medium))
            .border_color(palette.primary)
    } else {
        cell.pressable(palette)
    }
}

fn field_label(text: &'static str, palette: &Palette) -> Div {
    div()
        .text_size(font::SMALL)
        .font_weight(FontWeight::MEDIUM)
        .text_color(palette.text_muted)
        .child(text)
}

impl Render for EditorPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let set = looks::piece_set(&kchess_ui_app::settings::frontend(cx).piece_set).to_string();
        let problem = self.problem();
        let board_size = self
            .layout
            .board_size_in(px(0.), SPARE_ROWS + VOICE_BAR, window, cx);
        let board_column = self.render_board_column(board_size, &set, &palette, cx);
        let settings = v_flex()
            .id("editor-settings")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(space::L)
            .children(problem.clone().map(|problem| {
                widgets::StatusBanner::new(
                    Tone::Alert,
                    icon("triangle-alert"),
                    text::editor::NOT_A_LEGAL_POSITION_YET.into(),
                )
                .detail(problem.into())
            }))
            .when(!self.marked.is_empty(), |panel| {
                panel.child(
                    div()
                        .id("editor-marked")
                        .test_support()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child(text::editor::CHECK_THE_MARKED_SQUARES),
                )
            })
            .when_some(self.from_picture, |panel, side| {
                panel.child(
                    widgets::text_button("editor-turn-around")
                        .label(if side == Color::White {
                            text::editor::PICTURE_WAS_FROM_BLACKS_SIDE
                        } else {
                            text::editor::PICTURE_WAS_FROM_WHITES_SIDE
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.turn_around(cx))),
                )
            })
            .child(
                v_flex()
                    .gap(space::S)
                    .child(field_label(text::editor::VARIANT.as_str(), &palette))
                    .child(
                        Select::new(&self.variant_select)
                            .small()
                            .accessibility_label(text::editor::CHOOSE_A_VARIANT),
                    ),
            )
            .child(self.render_turn(&palette, cx))
            .child(self.render_castling(&palette, cx))
            .when(!self.ep_squares.is_empty(), |panel| {
                panel.child(
                    v_flex()
                        .gap(space::S)
                        .child(field_label(text::editor::EN_PASSANT.as_str(), &palette))
                        .child(
                            div().w(px(128.)).child(
                                Select::new(&self.ep_select)
                                    .small()
                                    .accessibility_label(text::editor::EN_PASSANT),
                            ),
                        ),
                )
            })
            .child(self.render_fen_box(&palette, cx))
            .child(self.render_board_tools(cx));
        let panel = widgets::side_panel(&palette)
            .id("editor-panel")
            .test_support()
            .h(self
                .layout
                .fixed(self.layout.panel_height_px(board_size) + SPARE_ROWS))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(settings)
            .child(self.render_panel_actions(problem.is_some(), &palette, cx));
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::tool_key))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            .takes_keys(&self.focus)
            .child(
                self.layout
                    .render("editor", board_column, panel, window, cx),
            )
    }
}
