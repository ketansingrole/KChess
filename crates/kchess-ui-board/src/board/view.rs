use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::chess;
use kchess_ui::theme::font;

impl ChessBoard {
    fn render_squares(&self, focused: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let targets = self.targets();
        let cursor = self.cursor();
        let interactive = self.interactive();
        let entity = cx.entity().downgrade();
        (0..8u32)
            .map(|row| {
                let cells = (0..8u32).map(|column| {
                    let (file, rank) = match self.state.orientation {
                        Color::White => (column, 7 - row),
                        Color::Black => (7 - column, row),
                    };
                    let square = Square::from_coords(File::new(file), Rank::new(rank));
                    let name = keyboard::square_name(
                        square,
                        self.pieces.piece_at(square),
                        self.state.blindfold,
                        targets.contains(&square),
                    );
                    let at_cursor = square == cursor;
                    div()
                        .id(("square", usize::from(square)))
                        .test_support()
                        .role(gpui_kit::Role::GridCell)
                        .aria_label(name)
                        .aria_column_index(column as usize)
                        .aria_selected(self.selected == Some(square))
                        .when(at_cursor, |cell| cell.aria_active_descendant())
                        .when(interactive, |cell| {
                            let entity = entity.clone();
                            cell.on_a11y_action(
                                gpui_kit::AccessibleAction::Click,
                                move |_, _, cx| {
                                    entity
                                        .update(cx, |this, cx| {
                                            this.cursor = Some(square);
                                            this.activate(square, cx);
                                        })
                                        .ok();
                                },
                            )
                        })
                        .absolute()
                        .top_0()
                        .left(relative(column as f32 / 8.))
                        .w(relative(0.125))
                        .h_full()
                        .when(focused && at_cursor, |cell| {
                            let [outer, inner] = chess::cursor();
                            cell.border(px(2.)).border_color(outer).child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .border(px(2.))
                                    .border_color(inner),
                            )
                        })
                        .into_any_element()
                });
                div()
                    .id(("rank", row as usize))
                    .role(gpui_kit::Role::Row)
                    .aria_row_index(row as usize)
                    .absolute()
                    .left_0()
                    .top(relative(row as f32 / 8.))
                    .w_full()
                    .h(relative(0.125))
                    .children(cells)
                    .into_any_element()
            })
            .collect()
    }

    fn render_square_names(&self, look: &looks::BoardLook) -> Vec<AnyElement> {
        Square::ALL
            .into_iter()
            .map(|square| {
                let (column, row) = self.cell(square);
                div()
                    .absolute()
                    .left(relative(column as f32 / 8.))
                    .top(relative(row as f32 / 8.))
                    .size(relative(0.125))
                    .flex()
                    .justify_end()
                    .pt(relative(0.06 / 8.))
                    .pr(relative(0.04 / 8.))
                    .text_size(font::CAPTION)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if square.is_light() {
                        crate::theme::hex(&look.coord_black)
                    } else {
                        crate::theme::hex(&look.coord_white)
                    })
                    .opacity(chess::fade::COORDINATE)
                    .child(square.to_string())
                    .into_any_element()
            })
            .collect()
    }

    fn coordinate_size(&self) -> Pixels {
        px((f32::from(self.square_size()) * 8. * 0.0192).clamp(8., 12.))
    }

    fn render_coordinates(
        &self,
        mode: CoordinateMode,
        look: &looks::BoardLook,
        cx: &App,
    ) -> Vec<AnyElement> {
        if matches!(mode, CoordinateMode::None | CoordinateMode::Squares) {
            return Vec::new();
        }
        let inside = mode == CoordinateMode::Inside;
        let muted = cx.theme().muted_foreground;
        let color = |square: Square| {
            if !inside {
                muted
            } else if square.is_light() {
                crate::theme::hex(&look.coord_black)
            } else {
                crate::theme::hex(&look.coord_white)
            }
        };
        let (edge_file, edge_rank) = match self.state.orientation {
            Color::White => (File::H, Rank::First),
            Color::Black => (File::A, Rank::Eighth),
        };
        let size = self.coordinate_size();
        let mut labels = Vec::new();
        for rank in Rank::ALL {
            let square = Square::from_coords(edge_file, rank);
            let (_, row) = self.cell(square);
            labels.push(
                div()
                    .absolute()
                    .top(relative(row as f32 / 8.))
                    .when(inside, |label| {
                        label.right_0().w(size * 0.8).mt(space::HAIRLINE)
                    })
                    .when(!inside, |label| {
                        label
                            .right(-OUTSIDE_GUTTER)
                            .w(OUTSIDE_GUTTER)
                            .h(relative(0.125))
                            .flex()
                            .items_center()
                            .justify_center()
                    })
                    .text_size(size)
                    .font_weight(FontWeight::BOLD)
                    .text_color(color(square))
                    .child(rank.char().to_string())
                    .into_any_element(),
            );
        }
        for file in File::ALL {
            let square = Square::from_coords(file, edge_rank);
            let (column, _) = self.cell(square);
            labels.push(
                div()
                    .absolute()
                    .left(relative(column as f32 / 8.))
                    .when(inside, |label| {
                        label
                            .bottom_0()
                            .h(size * 1.4)
                            .flex()
                            .items_center()
                            .pl(space::XS)
                    })
                    .when(!inside, |label| {
                        label
                            .bottom(-OUTSIDE_GUTTER)
                            .h(OUTSIDE_GUTTER)
                            .w(relative(0.125))
                            .flex()
                            .items_center()
                            .justify_center()
                    })
                    .text_size(size)
                    .font_weight(FontWeight::BOLD)
                    .text_color(color(square))
                    .child(file.char().to_string())
                    .into_any_element(),
            );
        }
        labels
    }

    fn render_promotion(
        &self,
        set: &str,
        focused: bool,
        ring: Hsla,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (_, to) = self.promotion?;
        let color = if to.rank() == Rank::Eighth {
            Color::White
        } else {
            Color::Black
        };
        let (column, _) = self.cell(to);
        let from_top = color == self.state.orientation;
        let side = self.square_size();
        let unit = side / 64.;
        let pointed = chess::promotion_disc(unit, true);
        let marked = self.promotion_choice % self.promotions().len();
        let dim = kchess_ui::theme::tint(cx.theme().background, kchess_ui::theme::Tint::Heavy);
        Some(
            div()
                .id("promotion")
                .absolute()
                .inset_0()
                .map(|overlay| rounded(overlay, &self.state.corners))
                .bg(dim)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.cancel_promotion(cx)
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.cancel_promotion(cx)
                    }),
                )
                .child(
                    div()
                        .id("promotion-choices")
                        .test_support()
                        .role(gpui_kit::Role::Dialog)
                        .aria_label(text::board::CHOOSE_PROMOTION_PIECE)
                        .absolute()
                        .inset_0()
                        .children(self.promotions().iter().copied().enumerate().map(
                            |(index, (role, label))| {
                                let row = if from_top { index } else { 7 - index };
                                let lit = focused && index == marked;
                                let group = SharedString::new_static(PROMOTION_GROUPS[index]);
                                div()
                                    .id(label.text())
                                    .test_support()
                                    .group(group.clone())
                                    .role(gpui_kit::Role::Button)
                                    .aria_label(label)
                                    .aria_selected(index == marked)
                                    .when(index == marked, |choice| choice.aria_active_descendant())
                                    .absolute()
                                    .left(relative(column as f32 / 8.))
                                    .top(relative(row as f32 / 8.))
                                    .size(relative(0.125))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .bg(chess::promotion_choice())
                                    .when(!lit, |choice| {
                                        choice
                                            .rounded_full()
                                            .shadow(chess::promotion_disc(unit, false))
                                    })
                                    .when(lit, |choice| {
                                        choice.shadow(pointed.clone()).border_2().border_color(ring)
                                    })
                                    .hover({
                                        let pointed = pointed.clone();
                                        move |style| style.rounded_none().shadow(pointed)
                                    })
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .tooltip(move |window, cx| {
                                        Tooltip::new(label.text()).build(window, cx)
                                    })
                                    .on_click(
                                        cx.listener(move |this, _, _, cx| this.promote(role, cx)),
                                    )
                                    .child(
                                        img(SharedString::from(looks::piece_path(
                                            set,
                                            Piece { color, role },
                                        )))
                                        .size(relative(if lit { 1. } else { 0.8 }))
                                        .group_hover(group, |style| style.size_full()),
                                    )
                            },
                        )),
                )
                .into_any_element(),
        )
    }
}

fn spoken_summary(state: &BoardState) -> String {
    let to_move = if kchess_domain::rules::fen_turn(&state.fen).is_black() {
        text::board::BLACK_TO_MOVE
    } else {
        text::board::WHITE_TO_MOVE
    };
    let mut parts = Vec::new();
    if let Some((from, to)) = state.last_move {
        let piece = (!state.blindfold)
            .then(|| board_of(&state.fen).piece_at(to))
            .flatten()
            .map(|piece| {
                format!(
                    "{} ",
                    text::piece_named(kchess_domain::material::name(piece.role)).as_str()
                )
            })
            .unwrap_or_default();
        let check = match (state.check, &state.badge) {
            (Some(king), Some(badge)) if badge.square == king && badge.glyph == "#" => {
                text::board::CHECKMATE
            }
            (Some(_), _) => text::board::CHECK,
            (None, _) => kchess_ui::text::Message::verbatim(""),
        };
        parts.push(text::board::last_move(&piece, &from, &to, check));
    }
    parts.push(to_move.to_string());
    let mut told: Vec<(&str, Vec<String>)> = Vec::new();
    let shown = state
        .hint
        .map(|square| (text::board::HINT.as_str(), square.to_string()))
        .into_iter()
        .chain(state.arrows.iter().filter_map(|arrow| {
            arrow
                .spoken
                .map(|kind| (kind, format!("{}–{}", arrow.from, arrow.to)))
        }));
    for (kind, said) in shown {
        match told.iter_mut().find(|(told, _)| *told == kind) {
            Some((_, moves)) => moves.push(said),
            None => told.push((kind, vec![said])),
        }
    }
    parts.extend(
        told.into_iter()
            .map(|(kind, moves)| format!("{kind} {}", moves.join(", "))),
    );
    parts.join(" · ")
}

impl ChessBoard {
    fn shown_state(&self, highlight: bool) -> BoardState {
        let mut shown = self.state.clone();
        if !highlight {
            shown.last_move = None;
            shown.check = None;
        }
        for shape in &self.drawn {
            if shape.from == shape.to {
                shown.circles.push(Circle::brush(shape.brush, shape.from));
            } else {
                shown
                    .arrows
                    .push(Arrow::brush(shape.brush, shape.from, shape.to));
            }
        }
        if let Some(drawing) = self.drawing
            && let Some(to) = drawing.to
        {
            if drawing.from == to {
                shown.circles.push(Circle::brush(drawing.brush, to));
            } else {
                shown.arrows.push(Arrow {
                    opacity: 0.9,
                    width: 10. * 0.85,
                    ..Arrow::brush(drawing.brush, drawing.from, to)
                });
            }
        }
        shown
    }

    fn render_labels(
        &self,
        coordinate_mode: CoordinateMode,
        look: &looks::BoardLook,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut labels = if self.state.preview {
            Vec::new()
        } else {
            self.render_coordinates(coordinate_mode, look, cx)
        };
        if self.state.square_names || coordinate_mode == CoordinateMode::Squares {
            labels.extend(self.render_square_names(look));
        }
        labels
    }

    fn frame(
        &self,
        shown: BoardState,
        set: String,
        lifted: Option<Square>,
        hovered: Option<Square>,
        show_dests: bool,
    ) -> Frame {
        let planned = self.planned();
        let premove_dests = self
            .selected
            .filter(|&square| {
                self.state.movable.is_none()
                    && planned
                        .piece_at(square)
                        .is_some_and(|piece| Some(piece.color) == self.state.premove)
            })
            .map(|square| self.premove_targets(square))
            .unwrap_or_default();
        let sliding: Vec<Square> = self
            .animation
            .as_ref()
            .map(|animation| animation.moves.iter().map(|(_, _, to)| *to).collect())
            .unwrap_or_default();
        Frame {
            state: shown,
            pieces: planned,
            selected: self.selected,
            lifted,
            hovered,
            show_dests,
            set,
            queued: self.queued.clone(),
            premove_dests,
            drop_dests: self
                .selected_drop
                .and_then(|role| self.state.drops.get(&role).cloned())
                .unwrap_or_default(),
            sliding,
        }
    }

    fn render_check(&self, highlight: bool, side: Pixels) -> Option<Div> {
        self.state.check.filter(|_| highlight).map(|square| {
            let (column, row) = self.cell(square);
            div()
                .absolute()
                .left(relative(column as f32 / 8.))
                .top(relative(row as f32 / 8.))
                .size(relative(0.125))
                .overflow_hidden()
                .children(check_rings(side).into_iter().map(|(radius, color)| {
                    div()
                        .absolute()
                        .left(side / 2. - radius)
                        .top(side / 2. - radius)
                        .size(radius * 2.)
                        .rounded_full()
                        .bg(color)
                }))
        })
    }

    fn render_ghost(
        &self,
        lifted: Option<Square>,
        highlight: bool,
        set: &str,
    ) -> Option<AnyElement> {
        lifted
            .filter(|_| highlight && !self.state.blindfold)
            .and_then(|square| {
                let piece = self.pieces.piece_at(square)?;
                let (column, row) = self.cell(square);
                Some(
                    img(SharedString::from(looks::piece_path(set, piece)))
                        .id("board-ghost")
                        .absolute()
                        .left(relative(column as f32 / 8.))
                        .top(relative(row as f32 / 8.))
                        .size(relative(0.125))
                        .opacity(chess::fade::GHOST)
                        .test_support(),
                )
            })
            .map(IntoElement::into_any_element)
    }

    fn render_pre_promotion(&self, set: &str) -> Option<AnyElement> {
        self.pre_promotion
            .first()
            .copied()
            .filter(|&(from, to, _)| !self.queue_mode && self.queued.contains(&(from, to)))
            .and_then(|(from, to, role)| {
                let color = self.pieces.piece_at(from)?.color;
                let (column, row) = self.cell(to);
                Some(
                    img(SharedString::from(looks::piece_path(
                        set,
                        Piece { color, role },
                    )))
                    .absolute()
                    .left(relative(column as f32 / 8.))
                    .top(relative(row as f32 / 8.))
                    .size(relative(0.125))
                    .opacity(chess::fade::PROMOTION_PREMOVE),
                )
            })
            .map(IntoElement::into_any_element)
    }

    fn render_fading(&self, set: &str) -> Vec<AnyElement> {
        self.animation
            .as_ref()
            .filter(|_| !self.state.blindfold)
            .map(|animation| {
                animation
                    .fadings
                    .iter()
                    .map(|(piece, square)| {
                        let (column, row) = self.cell(*square);
                        img(SharedString::from(looks::piece_path(set, *piece)))
                            .absolute()
                            .left(relative(column as f32 / 8.))
                            .top(relative(row as f32 / 8.))
                            .size(relative(0.125))
                            .opacity(chess::fade::CAPTURED)
                            .into_any_element()
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn render_sliding(
        &self,
        set: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if self.state.blindfold {
            Vec::new()
        } else {
            self.animation
                .as_ref()
                .map(|animation| {
                    let now = cx.background_executor().now();
                    if !animation.ended(now) {
                        // gpui-lints: allow(unreduced_motion) `slides_now` starts no slide with motion reduced
                        window.request_animation_frame();
                    }
                    let t = animation.progress(now);
                    animation
                        .moves
                        .iter()
                        .enumerate()
                        .map(|(index, (piece, from, to))| {
                            let (c1, r1) = self.cell(*from);
                            let (c2, r2) = self.cell(*to);
                            let column = c1 as f32 + (c2 as f32 - c1 as f32) * t;
                            let row = r1 as f32 + (r2 as f32 - r1 as f32) * t;
                            img(SharedString::from(looks::piece_path(set, *piece)))
                                .id(("board-slide", index))
                                .absolute()
                                .left(relative(column / 8.))
                                .top(relative(row / 8.))
                                .size(relative(0.125))
                                .test_support()
                                .into_any_element()
                        })
                        .collect()
                })
                .unwrap_or_default()
        }
    }

    fn pointer_style(&self) -> CursorStyle {
        match self.state.edit {
            Some(EditTool::Place(_) | EditTool::Trash) => CursorStyle::Crosshair,
            Some(EditTool::Pointer) => CursorStyle::PointingHand,
            None if self.dragging() => CursorStyle::ClosedHand,
            None if self.interactive() => CursorStyle::PointingHand,
            None => CursorStyle::Arrow,
        }
    }

    fn dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.moved)
    }

    fn render_held(&self, set: &str, origin: Point<Pixels>, side: Pixels) -> Option<AnyElement> {
        self.drag
            .as_ref()
            .filter(|drag| drag.moved && !self.state.blindfold)
            .map(|drag| {
                deferred(
                    img(SharedString::from(looks::piece_path(set, drag.piece)))
                        .id("board-held")
                        .test_support()
                        .absolute()
                        .left(drag.position.x - origin.x - side / 2.)
                        .top(drag.position.y - origin.y - side / 2.)
                        .size(side)
                        .cursor(CursorStyle::ClosedHand),
                )
                .with_priority(1)
            })
            .map(IntoElement::into_any_element)
    }

    fn render_badge(&self, side: Pixels) -> Option<impl IntoElement + use<>> {
        self.state
            .badge
            .as_ref()
            .filter(|_| !self.state.preview)
            .map(|badge| {
                let (column, row) = self.cell(badge.square);
                let diameter = (side * 0.42).max(px(16.));
                let x = if column == 7 {
                    side - diameter
                } else {
                    side - diameter * 0.68
                };
                let y = if row == 0 { px(0.) } else { -diameter * 0.32 };
                div()
                    .id("board-badge")
                    .test_support()
                    .aria_label(badge.glyph)
                    .absolute()
                    .left(side * column as f32 + x)
                    .top(side * row as f32 + y)
                    .size(diameter)
                    .rounded_full()
                    .bg(badge.color)
                    .border_1()
                    .border_color(chess::badge_text(badge.color))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(diameter * 0.55)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(chess::badge_text(badge.color))
                    .child(badge.glyph)
            })
    }

    fn on_pointer<E: StatefulInteractiveElement>(board: E, cx: &mut Context<Self>) -> E {
        board
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, window, cx| {
                    window.prevent_default();
                    this.press(event, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event, _, cx| {
                    cx.stop_propagation();
                    this.right_press(event, cx)
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.drawing.is_some() {
                    this.draw_to(event.position, cx)
                }
                this.hover_at(Some(event.position), cx);
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !*hovered {
                    this.hover_at(None, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    this.finish_drawing(event.position, cx)
                }),
            )
            .on_mouse_up_out(
                MouseButton::Right,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    this.finish_drawing(event.position, cx)
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    this.ctrl |= event.modifiers.control;
                    this.release(event.position, cx)
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, event: &MouseUpEvent, _, cx| {
                    this.ctrl |= event.modifiers.control;
                    this.release(event.position, cx)
                }),
            )
            .on_drop(cx.listener(|this, spare: &SparePiece, window, cx| {
                this.drop_spare(spare.0, window.mouse_position(), cx)
            }))
            .on_drop(cx.listener(|this, held: &pocket::PocketPiece, window, cx| {
                this.drop_pocket(held.0, window.mouse_position(), cx)
            }))
    }
}

fn follow_drag(entity: &WeakEntity<ChessBoard>, window: &mut Window) {
    let moving = entity.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble {
            moving
                .update(cx, |this, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        this.pointer_moved(event.position, cx)
                    } else {
                        this.ctrl |= event.modifiers.control;
                        this.release(event.position, cx)
                    }
                })
                .ok();
        }
    });
    let releasing = entity.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
            releasing
                .update(cx, |this, cx| {
                    this.ctrl |= event.modifiers.control;
                    this.release(event.position, cx)
                })
                .ok();
        }
    });
}

impl Render for ChessBoard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = (!self.state.preview).then(|| self.focus_handle(cx));
        let focused = self.has_keys(window);
        let ring = cx.global::<crate::theme::Palette>().primary;
        let frontend = crate::settings::frontend(cx).clone();
        let look = looks::board(&frontend.board_theme);
        let set = looks::piece_set(&frontend.piece_set).to_string();
        let lifted = self
            .drag
            .as_ref()
            .filter(|drag| drag.moved)
            .map(|drag| drag.from);
        let hovered = match &self.drag {
            Some(drag) if drag.moved => self.square_at(drag.position),
            Some(_) => None,
            None => self.hover,
        };
        let highlight = frontend.highlight_moves;
        let shown = self.shown_state(highlight);
        let show_dests = frontend.show_legal_moves && !self.state.blindfold;
        let frame = self.frame(shown, set.clone(), lifted, hovered, show_dests);
        let bounds = Rc::clone(&self.bounds);
        let side = self.square_size();
        let origin = self.bounds.get().origin;
        let entity = cx.entity().downgrade();
        let dragging = self.drag.is_some();
        let check = self.render_check(highlight, side);
        let ghost = self.render_ghost(lifted, highlight, &set);
        let pre_promotion = self.render_pre_promotion(&set);
        let fading = self.render_fading(&set);
        let sliding = self.render_sliding(&set, window, cx);
        let held = self.render_held(&set, origin, side);
        let coordinate_mode = self.state.coordinates.unwrap_or(frontend.coordinates);
        let gutter = (!self.state.preview && coordinate_mode == CoordinateMode::Outside)
            .then_some(OUTSIDE_GUTTER);
        let coordinates = self.render_labels(coordinate_mode, look, cx);
        let promotion = self.render_promotion(&set, focused, ring, cx);
        let squares = if self.state.preview {
            Vec::new()
        } else {
            self.render_squares(focused, cx)
        };
        let badge = self.render_badge(side);

        let description = (!self.state.preview).then(|| spoken_summary(&self.state));
        div()
            .id("chess-board")
            .test_support()
            .when_some(focus, |board, focus| {
                board
                    .track_focus(&focus)
                    .key_context(keyboard::CONTEXT)
                    .on_key_down(cx.listener(Self::key))
            })
            .when_some(description, |board, description| {
                board
                    .role(gpui_kit::Role::Grid)
                    .aria_label(text::board::CHESS_BOARD)
                    .aria_description(description.clone())
                    .aria_row_count(8)
                    .aria_column_count(8)
                    .child(crate::widgets::live_region("board-live", description))
            })
            .w_full()
            .aspect_ratio(1.)
            .when_some(gutter, |board, gutter| board.pr(gutter).pb(gutter))
            .child(
                div()
                    .relative()
                    .size_full()
                    .child(looks::surface(&look.surface, self.state.corners))
                    .children(check)
                    .child(
                        canvas(
                            move |canvas_bounds, _, _| bounds.set(canvas_bounds),
                            move |canvas_bounds, (), window, cx| {
                                paint_frame(frame, canvas_bounds, window, cx);
                                if dragging {
                                    follow_drag(&entity, window);
                                }
                            },
                        )
                        .absolute()
                        .size_full(),
                    )
                    .children(squares)
                    .children(ghost)
                    .children(fading)
                    .children(pre_promotion)
                    .children(sliding)
                    .children(coordinates)
                    .children(badge)
                    .children(held)
                    .children(promotion),
            )
            .map(|board| Self::on_pointer(board, cx))
            .cursor(self.pointer_style())
    }
}

fn rounded<E: Styled>(element: E, corners: &Corners<Pixels>) -> E {
    element
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_br(corners.bottom_right)
        .rounded_bl(corners.bottom_left)
}

const PROMOTION_GROUPS: [&str; 5] = [
    "promotion-Queen",
    "promotion-Knight",
    "promotion-Rook",
    "promotion-Bishop",
    "promotion-King",
];
