use super::move_rows::{Block, Blocks, Of, Piece, Row, Rows, Step, is_small};
use super::moves_in_view::MovesInView;
use super::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

#[derive(Clone)]
pub(super) struct MoveMenu {
    commented: bool,
    nags: Vec<u32>,
    white_moved: bool,
    mainline: bool,
    fen: String,
}

pub(super) type PageAction =
    Box<dyn Fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>)>;

pub(super) fn move_menu(
    page: &WeakEntity<AnalysisPage>,
    path: &str,
    state: &MoveMenu,
    menu: PopupMenu,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let act = |run: PageAction| {
        let page = page.clone();
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| run(page, window, cx)).ok();
        }
    };
    let at = path.to_string();
    let nags = state.nags.clone();
    let white_moved = state.white_moved;
    let annotate = {
        let (page, at) = (page.clone(), at.clone());
        move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
            let judged = notes::move_glyphs().fold(menu, |menu, (nag, glyph, label)| {
                let (page, at) = (page.clone(), at.clone());
                let on = nags.iter().any(|known| i64::from(*known) == nag);
                menu.item(
                    PopupMenuItem::new(format!("{glyph}  {label}"))
                        .checked(on)
                        .on_click(move |_, _, cx| {
                            page.update(cx, |page, cx| page.toggle_glyph(&at, nag, cx))
                                .ok();
                        }),
                )
            });
            notes::symbol_items(judged, &page, &at, &nags, white_moved)
        }
    };
    let (promote_at, delete_at, line_at, fen) =
        (at.clone(), at.clone(), at.clone(), state.fen.clone());
    let (up_at, ask_at) = (at.clone(), at.clone());
    menu.item(
        PopupMenuItem::new(if state.commented {
            text::analysis::EDIT_COMMENT
        } else {
            text::analysis::ADD_COMMENT
        })
        .icon(icon("message-square-text"))
        .on_click(act(Box::new(|page, window, cx| {
            page.focus_notes(window, cx)
        }))),
    )
    .submenu_with_icon(
        Some(icon("highlighter")),
        text::analysis::ANNOTATE,
        window,
        cx,
        annotate,
    )
    .item(
        PopupMenuItem::new(text::analysis::ASK_ABOUT_THIS_MOVE)
            .icon(icon("circle-help"))
            .on_click(act(Box::new(move |page, window, cx| {
                page.open_question(&ask_at, window, cx)
            }))),
    )
    .separator()
    .item(
        PopupMenuItem::new(text::analysis::MAKE_MAIN_LINE)
            .icon(icon("upload"))
            .disabled(state.mainline)
            .on_click(act(Box::new(move |page, _, cx| {
                page.path = promote_at.clone();
                page.promote(cx)
            }))),
    )
    .item(
        PopupMenuItem::new(text::analysis::PROMOTE_VARIATION)
            .icon(icon("chevron-up"))
            .disabled(state.mainline)
            .on_click(act(Box::new(move |page, _, cx| {
                page.path = up_at.clone();
                page.promote_one_level(cx)
            }))),
    )
    .item(
        PopupMenuItem::new(text::analysis::DELETE_FROM_HERE)
            .icon(icon("scissors"))
            .on_click(act(Box::new(move |page, window, cx| {
                page.path = delete_at.clone();
                page.delete_from_here(window, cx)
            }))),
    )
    .separator()
    .item(
        PopupMenuItem::new(text::analysis::COPY_FEN)
            .icon(icon("copy"))
            .on_click(act(Box::new(move |page, window, cx| {
                page.copy(fen.clone(), "FEN", window, cx)
            }))),
    )
    .item(
        PopupMenuItem::new(text::analysis::COPY_LINE)
            .icon(icon("list-tree"))
            .on_click(act(Box::new(move |page, window, cx| {
                page.copy_line(&line_at, window, cx)
            }))),
    )
}

pub(super) struct TreeView<'a> {
    pub(super) current: &'a str,
    pub(super) page: WeakEntity<AnalysisPage>,
    pub(super) palette: Palette,
    pub(super) marks: review::Marks,
    pub(super) novelty: Option<(String, SharedString)>,
    pub(super) mainline: std::rc::Rc<std::collections::HashSet<String>>,
    pub(super) reveal: std::rc::Rc<std::cell::Cell<bool>>,
    pub(super) focused: Option<SharedString>,
    pub(super) in_view: std::rc::Rc<MovesInView>,
    pub(super) figurine: crate::notation::Figurine,
}

fn written_symbol(path: &str, symbol: kchess_domain::trainer::symbols::Symbol) -> impl IntoElement {
    let label = SharedString::from(text::said(&symbol.label));
    div()
        .id(SharedString::from(format!("symbol-{}-{path}", symbol.nag)))
        .test_support()
        .aria_label(label.clone())
        .margin_start(space::XXS)
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(label.clone()).build(window, cx)
        })
        .child(symbol.sign)
}

fn question_mark(path: &str, palette: &Palette) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("question-{path}")))
        .test_support()
        .aria_label(text::analysis::A_QUESTION_IS_ASKED_HERE)
        .margin_start(space::XXS)
        .text_color(palette.info)
        .tooltip(|window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(
                text::analysis::A_QUESTION_IS_ASKED_HERE.as_str(),
            )
            .build(window, cx)
        })
        .child(icon("circle-help").size(kchess_ui::theme::icon_size::TINY))
}

impl TreeView<'_> {
    fn dress(
        &self,
        shell: gpui_kit::base::ObservedElement<Stateful<Div>>,
        node: &TreeNode,
        path: &str,
        active: bool,
    ) -> AnyElement {
        let palette = &self.palette;
        let (page, target) = (self.page.clone(), path.to_string());
        let glyph = move_glyph(node);
        let annotated = glyph.is_some();
        let symbols =
            kchess_domain::trainer::symbols::symbols_in(node.nags.as_deref().unwrap_or_default());
        let asks = kchess_domain::trainer::questions::question_in(
            node.comments.as_deref().unwrap_or_default(),
        )
        .is_some();
        let menu_state = MoveMenu {
            commented: node
                .comments
                .iter()
                .flatten()
                .any(|comment| !comment_text(comment).is_empty()),
            nags: node.nags.clone().unwrap_or_default(),
            white_moved: node.ply % 2 == 1,
            mainline: self.mainline.contains(path),
            fen: node.fen.clone(),
        };
        let (menu_page, menu_path) = (page.clone(), path.to_string());
        let novelty = self.novelty_at(path);
        shell
            .on_click({
                let (page, target) = (page.clone(), target.clone());
                move |_, _, cx| {
                    page.update(cx, |page, cx| page.go_to(&target, cx)).ok();
                }
            })
            .on_mouse_down(MouseButton::Right, {
                let (page, target) = (page.clone(), target.clone());
                move |_, _, cx| {
                    page.update(cx, |page, cx| page.go_to(&target, cx)).ok();
                }
            })
            .when(active, |chip| {
                let reveal = self.reveal.clone();
                chip.relative()
                    .child(widgets::reveal(self.in_view.scroll.clone(), move || {
                        reveal.replace(false)
                    }))
            })
            .child(crate::notation::shown(&node.san, &self.figurine))
            .children(glyph.map(|(glyph, _)| {
                div()
                    .margin_start(space::HAIRLINE)
                    .font_weight(FontWeight::MEDIUM)
                    .child(glyph)
            }))
            .when(!annotated, |chip| {
                chip.children(
                    self.marks
                        .get(path)
                        .and_then(|mark| Some((mark.classification?, mark.tablebase.clone())))
                        .map(|(classification, tablebase)| {
                            let (label, glyph, color) =
                                review::classification_look(classification.as_str(), palette.dark);
                            let label = SharedString::from(match tablebase {
                                Some(said) => format!("{label}: {said}"),
                                None => label.to_string(),
                            });
                            div()
                                .id(SharedString::from(format!("label-{path}")))
                                .test_support()
                                .aria_label(label.clone())
                                .margin_start(space::HAIRLINE)
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(color)
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(label.clone())
                                        .build(window, cx)
                                })
                                .child(glyph)
                        }),
                )
            })
            .children(
                symbols
                    .into_iter()
                    .map(|symbol| written_symbol(path, symbol)),
            )
            .children(asks.then(|| question_mark(path, palette)))
            .children(novelty.map(|said| {
                div()
                    .id(SharedString::from(format!("novelty-{path}")))
                    .test_support()
                    .aria_label(said.clone())
                    .margin_start(space::XXS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.info)
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(said.clone()).build(window, cx)
                    })
                    .child("N")
            }))
            .context_menu(move |menu, window, cx| {
                move_menu(&menu_page, &menu_path, &menu_state, menu, window, cx)
            })
            .into_any_element()
    }

    fn novelty_at(&self, path: &str) -> Option<SharedString> {
        self.novelty
            .as_ref()
            .filter(|(at, _)| at == path)
            .map(|(_, said)| said.clone())
    }

    fn label(&self, node: &TreeNode, path: &str) -> SharedString {
        match self.novelty_at(path) {
            Some(_) => text::analysis::novelty(&node.san).into(),
            None => node.san.clone().into(),
        }
    }

    fn id(path: &str) -> SharedString {
        format!("tree-{path}").into()
    }

    fn comment_id(path: &str) -> SharedString {
        format!("comment-{path}").into()
    }

    fn focused_row(&self, rows: &Rows<'_>) -> Option<usize> {
        let id = self.focused.as_ref()?;
        match id.strip_prefix("comment-") {
            Some(path) => rows.row_of(path, Of::Comment),
            None => rows.row_of(id.strip_prefix("tree-")?, Of::Move),
        }
    }

    fn sheet_move(&self, node: &TreeNode, path: &str, cx: &App) -> AnyElement {
        let active = path == self.current;
        let shell = widgets::sheet_move(
            Self::id(path),
            self.label(node, path),
            active,
            &self.palette,
        );
        let focus = self.in_view.focus_of(&Self::id(path), cx);
        self.dress(shell.track_focus(&focus), node, path, active)
    }

    fn variation_move(&self, node: &TreeNode, path: &str, number: String, cx: &App) -> AnyElement {
        let palette = &self.palette;
        let active = path == self.current;
        let shell = widgets::move_button(Self::id(path), self.label(node, path), active, palette)
            .px(space::XS)
            .py(space::XXS)
            .mx(space::HAIRLINE)
            .when(!active, |chip| chip.text_color(palette.toned))
            .when(!number.is_empty(), |chip| {
                chip.child(
                    div()
                        .margin_end(space::XXS)
                        .font_weight(FontWeight::NORMAL)
                        .text_color(palette.dimmed)
                        .child(number),
                )
            });
        let focus = self.in_view.focus_of(&Self::id(path), cx);
        self.dress(shell.track_focus(&focus), node, path, active)
    }

    fn comment(&self, text: String, path: &str, block: bool, cx: &App) -> AnyElement {
        let (page, target) = (self.page.clone(), path.to_string());
        let palette = &self.palette;
        let id = Self::comment_id(path);
        div()
            .id(id.clone())
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .track_focus(&self.in_view.focus_of(&id, cx))
            .aria_label(text.clone())
            .text_size(font::BODY)
            .line_height(relative(1.5))
            .text_color(palette.text_muted)
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                page.update(cx, |page, cx| page.go_to(&target, cx)).ok();
            })
            .when(block, |comment| {
                comment
                    .w_full()
                    .px(space::S)
                    .py(space::XS)
                    .border_start(px(2.))
                    .border_color(tint(palette.primary, kchess_ui::theme::Tint::Heavy))
                    .rounded_end(radii::BOX)
                    .bg(palette.elevated)
            })
            .when(!block, |comment| comment.mx(space::XS))
            .child(text)
            .into_any_element()
    }

    fn paren(&self, text: &'static str) -> AnyElement {
        div()
            .text_color(self.palette.dimmed)
            .child(text)
            .into_any_element()
    }

    pub(super) fn comment_of(node: &TreeNode) -> String {
        node.comments
            .iter()
            .flatten()
            .map(|text| comment_text(text))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub(super) fn sheet(
        &self,
        root: &TreeNode,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let sheet = widgets::sheet_text(div().id("analysis-sheet").test_support().w_full());
        if is_small(root, self.in_view.drawn_whole_up_to.get()) {
            let rows = Rows::of(root, Blocks::Whole);
            return sheet.children((0..rows.len()).map(|row| self.row(&rows, row, cx)));
        }
        let rows = Rows::of(root, Blocks::InPieces);
        let shown = rows.row_of(self.current, Of::Move);
        let current = shown.map(|row| (row, self.current));
        let heights = self.in_view.heights(
            &rows,
            current,
            self.figurine.is_some(),
            window,
            |row, width, window| {
                let row = self.row(&rows, row, cx);
                let room = size(AvailableSpace::Definite(width), AvailableSpace::MinContent);
                widgets::sheet_text(div())
                    .w(width)
                    .child(row)
                    .into_any_element()
                    .layout_as_root(room, window, cx)
                    .height
            },
        );
        let sheet = sheet.relative();
        let Some(heights) = heights else {
            return sheet
                .child(self.in_view.sheet_probe(self.page.clone(), Vec::new()))
                .children((0..rows.len()).map(|row| self.row(&rows, row, cx)));
        };
        let focused = self
            .focused_row(&rows)
            .into_iter()
            .flat_map(|row| row.saturating_sub(1)..rows.len().min(row + 2));
        let beside = focused.chain(shown.filter(|_| self.reveal.get()));
        let mut drawn: Vec<AnyElement> = Vec::new();
        let mut left_out = Vec::new();
        let (mut next, mut y) = (0, Pixels::ZERO);
        for row in self
            .in_view
            .drawn(&heights, beside, window)
            .into_iter()
            .chain([rows.len()])
        {
            let gap = heights[next..row].iter().copied().sum::<Pixels>();
            if gap > Pixels::ZERO {
                left_out.push((y, y + gap));
                drawn.push(div().h(gap).into_any_element());
            }
            if let Some(height) = heights.get(row) {
                let block = rows.block(row, current);
                drawn.push(self.probed_row(&rows, row, block, cx));
                y += gap + *height;
            }
            next = row + 1;
        }
        sheet
            .child(self.in_view.sheet_probe(self.page.clone(), left_out))
            .children(drawn)
    }

    fn probed_row(
        &self,
        rows: &Rows<'_>,
        row: usize,
        block: Option<Block>,
        cx: &App,
    ) -> AnyElement {
        let drawn = self.row(rows, row, cx);
        match block {
            Some(block) => div()
                .relative()
                .w_full()
                .child(self.in_view.block_probe(self.page.clone(), block))
                .child(drawn)
                .into_any_element(),
            None => drawn,
        }
    }

    fn row(&self, rows: &Rows<'_>, row: usize, cx: &App) -> AnyElement {
        match rows.row(row) {
            Some(Row::Moves {
                moves,
                gap_after,
                stripe,
            }) => self.moves_row(rows, moves.clone(), *gap_after, *stripe, cx),
            Some(Row::Interruption { at, piece, .. }) => self.interruption(rows, *at, piece, cx),
            None => Empty.into_any_element(),
        }
    }

    fn moves_row(
        &self,
        rows: &Rows<'_>,
        moves: std::ops::Range<usize>,
        gap_after: bool,
        stripe: usize,
        cx: &App,
    ) -> AnyElement {
        let palette = &self.palette;
        let ply = rows.parent(moves.start).map_or(0, |parent| parent.ply);
        let mut cells = vec![
            widgets::sheet_number(
                SharedString::from(format!("tree-number-{}", rows.path(moves.start))),
                ply as usize / 2 + 1,
                palette,
            )
            .into_any_element(),
        ];
        let gap = || widgets::sheet_gap(palette).into_any_element();
        cells.extend((ply % 2 == 1).then(gap));
        cells.extend(
            moves.filter_map(|at| Some(self.sheet_move(rows.node(at)?, rows.path(at), cx))),
        );
        cells.extend(gap_after.then(gap));
        widgets::sheet_row(cells, stripe, palette).into_any_element()
    }

    fn interruption(&self, rows: &Rows<'_>, at: usize, piece: &Piece, cx: &App) -> AnyElement {
        let palette = &self.palette;
        let comment = rows
            .node(at)
            .filter(|_| piece.comment)
            .map(|node| self.comment(Self::comment_of(node), rows.path(at), true, cx));
        let lines: Vec<AnyElement> = piece
            .cuts
            .iter()
            .map(|cut| {
                let mut inline = Vec::new();
                rows.steps_in(at, cut, |step, path| {
                    inline.extend(self.step(step, path, cx));
                });
                h_flex().flex_wrap().children(inline).into_any_element()
            })
            .collect();
        v_flex()
            .w_full()
            .gap(space::XS)
            .px(space::S)
            .bg(palette.elevated)
            .when(piece.first, |block| block.pt(space::XS))
            .when(piece.last, |block| {
                block
                    .pb(space::XS)
                    .border_b_1()
                    .border_color(palette.border)
            })
            .children(comment)
            .when(!lines.is_empty(), |block| {
                block.child(
                    v_flex()
                        .margin_start(space::S)
                        .pad_start(space::S)
                        .border_start(px(2.))
                        .border_color(palette.border)
                        .children(lines),
                )
            })
            .into_any_element()
    }

    fn step(&self, step: Step<'_>, path: &str, cx: &App) -> Option<AnyElement> {
        Some(match step {
            Step::Open => self.paren("("),
            Step::Close => self.paren(")"),
            Step::Move {
                node,
                ply,
                numbered,
                ..
            } => self.variation_move(node, path, move_number(ply, numbered), cx),
            Step::Comment(node) => {
                let text = Some(Self::comment_of(node)).filter(|text| !text.is_empty())?;
                self.comment(text, path, false, cx)
            }
        })
    }
}
