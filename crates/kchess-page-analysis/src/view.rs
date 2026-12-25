use super::position::{game_over, result_of};
use super::*;
use crate::prefs::ViewPreference;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_nav::link::{Link, follow};

impl AnalysisPage {
    fn render_tabs(&self, tool: Tool, palette: &Palette) -> impl IntoElement {
        widgets::pill_tabs(
            "analysis-tools",
            vec![
                (
                    Tool::Moves,
                    Some(icon("list-tree")),
                    text::analysis::MOVES.into(),
                ),
                (
                    Tool::Review,
                    Some(icon("chart-line")),
                    text::NAV_REVIEW.into(),
                ),
                (
                    Tool::Explorer,
                    Some(icon("book-database")),
                    text::analysis::EXPLORER.into(),
                ),
            ],
            tool,
            |choice, _, cx| crate::prefs::set(cx, ViewPreference::AnalysisTool(Some(choice))),
            palette,
        )
    }

    fn render_moves(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        if self.root.children.is_empty() {
            return div()
                .px(space::L)
                .py(space::XXXL)
                .child(widgets::empty_state(
                    icon("list-tree"),
                    text::analysis::NO_MOVES_YET,
                    text::analysis::MAKE_A_MOVE_ON_THE_BOARD,
                    palette,
                ))
                .into_any_element();
        }
        let view = TreeView {
            current: &self.path,
            page: cx.entity().downgrade(),
            palette: *palette,
            marks: self.review_marks(cx),
            novelty: self.novelty_mark(),
            mainline: self.mainline_paths(),
            reveal: self.reveal_move.clone(),
            focused: self.moves_in_view.focused(window),
            in_view: self.moves_in_view.clone(),
            figurine: crate::notation::figurine(cx),
        };
        v_flex()
            .when(self.names_openings(cx), |list| {
                let opening = self.opening(cx);
                list.child(
                    div()
                        .id("analysis-opening")
                        .test_support()
                        .px(space::S)
                        .py(space::XS)
                        .border_b_1()
                        .border_color(palette.border)
                        .text_size(font::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .truncate()
                        .map(|line| match opening {
                            Some(opening) => line.aria_label(opening.clone()).child(opening),
                            None => line.child("\u{a0}"),
                        }),
                )
            })
            .child(view.sheet(&self.root, window, cx))
            .into_any_element()
    }

    fn names_openings(&self, cx: &App) -> bool {
        crate::settings::frontend(cx).show_opening_name && self.root.variant() == Variant::Standard
    }

    fn opening(&self, cx: &App) -> Option<String> {
        if !self.names_openings(cx) {
            return None;
        }
        let moves = moves_of(&self.path);
        let opening = kchess_domain::training::openings::opening_at(
            "standard",
            &self.root.fen,
            &moves,
            moves.len() as f64,
        )?;
        Some(format!("{} {}", opening.eco, opening.name))
    }

    fn menu_state(&self, cx: &Context<Self>) -> MenuState {
        let at_start = self.path.is_empty();
        let (can_undo, can_redo) = (self.can_undo(), self.can_redo());
        let on_variation = !self.path.is_empty() && !self.root.on_mainline(&self.path);
        let over = game_over(self.position().as_ref()).is_some();
        let searchable = self.standard_rules()
            && !cx
                .global::<crate::game_db::GameDbHandle>()
                .0
                .read(cx)
                .databases(cx)
                .is_empty();
        let assisted = Self::assistance_allowed(cx);
        let standard = self.standard_rules();
        let practisable = self.can_practise_computer(cx);
        MenuState {
            deep: !over && self.can_analyse_deeply(cx),
            questions: self.has_questions(),
            at_start,
            can_undo,
            can_redo,
            on_variation,
            over,
            searchable,
            assisted,
            standard,
            practisable,
            panel_out: self.panel_place.is_out(),
        }
    }

    fn exported(&self, cx: &Context<Self>) -> crate::export::Exported {
        let page = cx.entity().downgrade();
        crate::export::Exported::written_when_asked(self.game_export(), move |cx| {
            Some(page.upgrade()?.read(cx).root.pgn_text())
        })
    }

    fn render_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let at_start = self.path.is_empty();
        let at_end = self.node().children.is_empty();
        let state = self.menu_state(cx);
        let page = cx.entity().downgrade();
        let step = |id: &'static str, glyph: &'static str, label: &'static str, disabled: bool| {
            Button::new(id)
                .ghost()
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(match glyph {
                    "skip-back" => icon("skip-back"),
                    "chevron-left" => icon("chevron-left"),
                    "chevron-right" => icon("chevron-right"),
                    _ => icon("skip-forward"),
                })
                .tooltip(label)
                .accessibility_label(label)
                .disabled(disabled)
        };
        h_flex()
            .flex_none()
            .justify_center()
            .gap(space::XS)
            .child(
                step(
                    "analysis-start",
                    "skip-back",
                    text::analysis::GO_TO_START.as_str(),
                    at_start,
                )
                .on_click(cx.listener(|this, _, _, cx| this.go_to_start(cx))),
            )
            .child(
                step(
                    "analysis-back",
                    "chevron-left",
                    text::analysis::PREVIOUS_MOVE.as_str(),
                    at_start,
                )
                .on_click(cx.listener(|this, _, _, cx| this.back(cx))),
            )
            .child(
                step(
                    "analysis-forward",
                    "chevron-right",
                    text::analysis::NEXT_MOVE.as_str(),
                    at_end,
                )
                .on_click(cx.listener(|this, _, _, cx| this.forward(cx))),
            )
            .child(
                step(
                    "analysis-end",
                    "skip-forward",
                    text::analysis::GO_TO_END_OF_LINE.as_str(),
                    at_end,
                )
                .on_click(cx.listener(|this, _, _, cx| this.go_to_end(cx))),
            )
            .child(
                Button::new("analysis-flip")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("arrow-up-down"))
                    .tooltip_with_action(text::FLIP_BOARD, &kchess_ui_board::FlipBoard, None)
                    .accessibility_label(text::FLIP_BOARD)
                    .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
            )
            .child(crate::export::export_menu(
                "analysis-export",
                &self.exporter,
                self.exported(cx),
                Anchor::BottomRight,
                false,
                cx,
            ))
            .child(
                Button::new("analysis-import")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("import"))
                    .tooltip(text::analysis::IMPORT_A_PGN_OR_FEN)
                    .accessibility_label(text::analysis::IMPORT)
                    .on_click(cx.listener(|this, _, window, cx| this.open_import(window, cx))),
            )
            .child(
                Button::new("analysis-more")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("ellipsis"))
                    .accessibility_label(text::analysis::MORE_ANALYSIS_ACTIONS)
                    .dropdown_menu_with_anchor(Anchor::BottomRight, move |menu, _, _| {
                        let menu = edit_items(menu, &page, state);
                        leave_items(menu, &page, state)
                    }),
            )
    }
}

fn put_back_button(cx: &Context<AnalysisPage>) -> impl IntoElement + use<> {
    Button::new("analysis-panel-back")
        .ghost()
        .small()
        .size(kchess_ui::widgets::ICON_TARGET)
        .icon(icon(panel_window::glyph(true)))
        .tooltip(panel_window::label(true))
        .accessibility_label(panel_window::label(true))
        .on_click(cx.listener(|this, _, _, cx| this.move_panel(cx)))
}

fn hidden_note(note: &'static str, palette: &Palette) -> AnyElement {
    div()
        .flex_1()
        .px(space::S)
        .py(space::XXL)
        .text_size(font::BODY)
        .text_center()
        .text_color(palette.text_muted)
        .child(note)
        .into_any_element()
}

#[derive(Clone, Copy)]
struct MenuState {
    deep: bool,
    questions: bool,
    at_start: bool,
    can_undo: bool,
    can_redo: bool,
    on_variation: bool,
    over: bool,
    searchable: bool,
    assisted: bool,
    standard: bool,
    practisable: bool,
    panel_out: bool,
}

fn edit_items(menu: PopupMenu, page: &WeakEntity<AnalysisPage>, state: MenuState) -> PopupMenu {
    menu.item(
        PopupMenuItem::new(text::analysis::UNDO)
            .icon(icon("undo-2"))
            .action(Box::new(gpui_kit::component::input::Undo))
            .disabled(!state.can_undo)
            .on_click(page_action(page, |page, window, cx| page.undo(window, cx))),
    )
    .item(
        PopupMenuItem::new(text::analysis::REDO)
            .icon(icon("redo-2"))
            .action(Box::new(gpui_kit::component::input::Redo))
            .disabled(!state.can_redo)
            .on_click(page_action(page, |page, window, cx| page.redo(window, cx))),
    )
    .separator()
    .item(
        PopupMenuItem::new(text::analysis::COPY_FEN)
            .icon(icon("copy"))
            .on_click(page_action(page, |page, window, cx| {
                page.copy_fen(window, cx)
            })),
    )
    .item(
        PopupMenuItem::new(text::analysis::COPY_PGN)
            .icon(icon("file-text"))
            .action(Box::new(gpui_kit::component::input::Copy))
            .on_click(page_action(page, |page, window, cx| {
                page.copy_pgn(window, cx)
            })),
    )
    .item(
        PopupMenuItem::new(text::analysis::COPY_LINE)
            .icon(icon("list-tree"))
            .disabled(state.at_start)
            .on_click(page_action(page, |page, window, cx| {
                let path = page.path.clone();
                page.copy_line(&path, window, cx)
            })),
    )
    .item(
        PopupMenuItem::new(text::analysis::IMPORT_A_POSITION_OR_GAME_2)
            .icon(icon("import"))
            .on_click(page_action(page, |page, window, cx| {
                page.open_import(window, cx)
            })),
    )
    .separator()
    .item(
        PopupMenuItem::new(text::analysis::MAKE_MAIN_LINE)
            .icon(icon("upload"))
            .disabled(!state.on_variation)
            .on_click(page_action(page, |page, _, cx| page.promote(cx))),
    )
    .item(
        PopupMenuItem::new(text::analysis::PROMOTE_VARIATION)
            .icon(icon("chevron-up"))
            .disabled(!state.on_variation)
            .on_click(page_action(page, |page, _, cx| page.promote_one_level(cx))),
    )
    .item(
        PopupMenuItem::new(text::analysis::DELETE_FROM_HERE)
            .icon(icon("scissors"))
            .disabled(state.at_start)
            .on_click(page_action(page, |page, window, cx| {
                page.delete_from_here(window, cx)
            })),
    )
}

fn leave_items(menu: PopupMenu, page: &WeakEntity<AnalysisPage>, state: MenuState) -> PopupMenu {
    menu.separator()
        .item(
            PopupMenuItem::new(text::analysis::EDIT_THIS_POSITION)
                .icon(icon("pencil-ruler"))
                .on_click(leave_page(page, |setup, orientation, window, cx| {
                    follow(Link::EditPosition { setup, orientation }, window, cx)
                })),
        )
        .when(state.searchable, |menu| {
            menu.item(
                PopupMenuItem::new(text::analysis::GAMES_WITH_THIS_POSITION)
                    .icon(icon("database"))
                    .on_click(play_from(page, |setup, window, cx| {
                        follow(Link::GamesAt(setup.fen), window, cx)
                    })),
            )
        })
        .when(state.searchable && state.assisted, |menu| {
            menu.item(
                PopupMenuItem::new(text::analysis::OPENING_REPORT)
                    .icon(icon("book-marked"))
                    .on_click(page_action(page, |page, window, cx| {
                        page.open_opening_report(window, cx)
                    })),
            )
            .item(
                PopupMenuItem::new(text::analysis::SIMILAR_GAMES)
                    .icon(icon("search"))
                    .on_click(page_action(page, |page, window, cx| {
                        page.open_similar_games(window, cx)
                    })),
            )
        })
        .item(
            PopupMenuItem::new(text::analysis::DEEP_ANALYSIS_2)
                .icon(icon("list-tree"))
                .disabled(!state.deep)
                .on_click(page_action(page, |page, window, cx| {
                    page.open_deep_analysis(window, cx)
                })),
        )
        .when(state.questions, |menu| {
            menu.item(
                PopupMenuItem::new(text::analysis::ANSWER_THE_QUESTIONS)
                    .icon(icon("circle-help"))
                    .on_click(page_action(page, |page, _, cx| page.start_quiz(cx))),
            )
        })
        .when(state.standard, |menu| {
            menu.item(
                PopupMenuItem::new(text::analysis::PRACTICE_WITH_THE_COMPUTER)
                    .icon(icon("bot"))
                    .disabled(!state.practisable)
                    .on_click(page_action(page, |page, _, cx| {
                        page.start_computer_practice(cx)
                    })),
            )
        })
        .item(
            PopupMenuItem::new(text::analysis::PLAY_STOCKFISH_FROM_HERE)
                .icon(icon("cpu"))
                .disabled(state.over)
                .on_click(play_from(page, |setup, window, cx| {
                    follow(Link::PlayComputerFrom(setup), window, cx)
                })),
        )
        .item(
            PopupMenuItem::new(text::analysis::PLAY_A_FRIEND_FROM_HERE)
                .icon(icon("users"))
                .disabled(state.over)
                .on_click(play_from(page, |setup, window, cx| {
                    follow(Link::PlayFriendFrom(setup), window, cx)
                })),
        )
        .separator()
        .item(
            PopupMenuItem::new(panel_window::label(state.panel_out))
                .icon(icon(panel_window::glyph(state.panel_out)))
                .on_click(page_action(page, |page, _, cx| page.move_panel(cx))),
        )
        .item(
            PopupMenuItem::new(text::analysis::NEW_ANALYSIS)
                .icon(icon("rotate-ccw"))
                .on_click(page_action(page, |page, _, cx| page.load(None, cx))),
        )
}

fn page_action(
    page: &WeakEntity<AnalysisPage>,
    run: fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let page = page.clone();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        page.update(cx, |page, cx| run(page, window, cx)).ok();
    }
}

fn leave_page(
    page: &WeakEntity<AnalysisPage>,
    run: fn(Setup, Color, &mut Window, &mut App),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let page = page.clone();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        let Some(page) = page.upgrade() else { return };
        let (setup, orientation) = {
            let page = page.read(cx);
            (page.play_setup(), page.orientation)
        };
        run(setup, orientation, window, cx);
    }
}

fn play_from(
    page: &WeakEntity<AnalysisPage>,
    run: fn(Setup, &mut Window, &mut App),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let page = page.clone();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        let Some(page) = page.upgrade() else { return };
        let setup = page.read(cx).play_setup();
        run(setup, window, cx);
    }
}

impl AnalysisPage {
    fn render_moves_tool(
        &self,
        palette: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let grows = self.layout.is_stacked() && !self.panel_place.is_out();
        let moves = div()
            .id("analysis-moves")
            .overflow_y_scroll()
            .track_scroll(&self.moves_in_view.scroll)
            .border_1()
            .border_color(palette.border)
            .rounded(radii::BOX)
            .bg(palette.bg)
            .context_menu({
                let page = cx.entity().downgrade();
                move |menu, _, _| {
                    let page = page.clone();
                    menu.item(
                        PopupMenuItem::new(text::analysis::COPY_PGN)
                            .icon(icon("file-text"))
                            .on_click(move |_, window, cx| {
                                page.update(cx, |page, cx| {
                                    let pgn = page.root.pgn_text();
                                    page.copy(pgn, "PGN", window, cx)
                                })
                                .ok();
                            }),
                    )
                }
            })
            .child(self.render_moves(window, cx, palette));
        let moves = if grows {
            moves.flex_1().min_h(px(240.)).into_any_element()
        } else {
            div()
                .relative()
                .flex_1()
                .min_h(px(96.))
                .child(moves.absolute().size_full())
                .into_any_element()
        };
        v_flex()
            .flex_1()
            .gap(space::S)
            .child(moves)
            .child(self.render_notes(cx, palette))
            .into_any_element()
    }

    fn render_review_tool(
        &self,
        pause: Option<Pause>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = if let Some(pause) = pause {
            paused_note(pause, palette)
        } else if self.root.children.is_empty() {
            div()
                .px(space::L)
                .py(space::XXXL)
                .child(widgets::empty_state(
                    icon("chart-line"),
                    text::analysis::NOTHING_TO_REVIEW_YET,
                    text::analysis::MAKE_SOME_MOVES_OR_IMPORT_A,
                    palette,
                ))
                .into_any_element()
        } else {
            self.render_review(cx, palette)
        };
        div()
            .id("analysis-review")
            .flex_1()
            .min_h(px(96.))
            .overflow_y_scroll()
            .child(body)
            .into_any_element()
    }

    fn render_explorer_tool(
        &mut self,
        pause: Option<Pause>,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let note = if self.hides_engine() {
            Some(hidden_note(
                if self.computer.is_some() {
                    text::analysis::HIDDEN_WHILE_YOU_PRACTISE.as_str()
                } else {
                    text::analysis::SHOWN_ONCE_YOU_FIND_THE_MOVE.as_str()
                },
                palette,
            ))
        } else {
            pause.map(|pause| paused_note(pause, palette))
        };
        match note {
            Some(note) => note,
            None => {
                let (fen, opened) = (self.node().fen.clone(), !self.explorer_open);
                let variant = self.root.variant();
                // gpui-lints: allow(update_in_render) shown only while the tool, a live game's pause and practice allow, which other views change; `show` returns at once on the position it has
                self.explorer.update(cx, |explorer, cx| {
                    explorer.show(variant, &fen, None, opened, cx)
                });
                div()
                    .id("analysis-explorer")
                    .flex_1()
                    .min_h(px(96.))
                    .overflow_y_scroll()
                    .child(self.explorer.clone())
                    .into_any_element()
            }
        }
    }

    pub(super) fn render_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let tool = crate::shown_tool(cx);
        let pause = Self::pause(cx);
        let height = (!self.panel_place.is_out()).then(|| {
            self.layout
                .fixed(self.panel_height(self.board_size(window, cx)))
        });
        let hidden = self
            .quiz
            .as_ref()
            .is_some_and(questions::Quiz::hides_answer);
        let tool_body: AnyElement = match tool {
            Tool::Moves if hidden => hidden_note(
                text::analysis::SHOWN_ONCE_YOU_FIND_THE_MOVE.as_str(),
                &palette,
            ),
            Tool::Moves => self.render_moves_tool(&palette, window, cx),
            Tool::Review => self.render_review_tool(pause, &palette, cx),
            Tool::Explorer => self.render_explorer_tool(pause, &palette, cx),
        };
        // gpui-lints: allow(assign_in_render) whether the explorer was drawn last frame: `show` above looks it up afresh once opened
        self.explorer_open = tool == Tool::Explorer;
        widgets::side_panel(&palette)
            .id("analysis-panel")
            .overflow_y_scroll()
            .takes_keys(&self.focus)
            .flex_1()
            .map(|panel| match height {
                Some(height) => panel.h(height).min_w(PANEL_MIN).max_w(PANEL_MAX),
                None => panel.size_full().min_h_0().border_0().rounded_none(),
            })
            .gap(space::M)
            .when(self.computer.is_some(), |panel| {
                panel.child(self.render_computer_practice(cx, &palette))
            })
            .when(self.practice.is_some() && self.assisted, |panel| {
                panel.child(self.render_practice(cx, &palette))
            })
            .children(
                self.quiz
                    .as_ref()
                    .map(|quiz| self.render_quiz(quiz, cx, &palette)),
            )
            .children(
                self.deep
                    .as_ref()
                    .map(|deep| self.render_deep_analysis(deep, cx, &palette)),
            )
            .when(
                (self.practice.is_none() || !self.assisted)
                    && self.computer.is_none()
                    && self.deep.is_none()
                    && !hidden,
                |panel| panel.child(self.render_engine(cx, &palette)),
            )
            .child(self.render_tabs(tool, &palette))
            .child(tool_body)
            .child(self.render_controls(cx))
            .into_any_element()
    }

    fn panel_height(&self, board_size: Pixels) -> Pixels {
        board_size + px(36.) + widgets::STACK_GAP
    }

    fn board_size(&self, window: &Window, cx: &App) -> Pixels {
        let (beside, above) = (EVAL_BAR + EVAL_GAP, STUDY_BAR);
        let around = MATERIAL_ROW + widgets::STACK_GAP * 2. + px(36.);
        if self.panel_place.is_out() {
            self.layout
                .board_size_alone(beside, above, around, window, cx)
        } else {
            self.layout
                .board_size_around(beside, above, around, window, cx)
        }
    }
}

impl AnalysisPage {
    fn voice_bar(&self, cx: &Context<Self>) -> (AnyElement, Option<AnyElement>) {
        board_bar(
            &self.voice,
            cx.entity().downgrade(),
            Access {
                write: |this: &mut Self| &mut this.voice,
                play: |this: &mut Self, uci, _, cx| {
                    this.play(uci, cx);
                },
            },
            BoardBar {
                id: "analysis-voice",
                hint: text::analysis::SAY_A_MOVE_LIKE_KNIGHT_F.as_str(),
                active: true,
                listening: true,
                grammar: kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Analysis)
                    .to_vec(),
            },
            cx,
        )
    }

    fn render_move_box(
        &self,
        entry: Div,
        (voice, voice_line): (AnyElement, Option<AnyElement>),
        material: Option<AnyElement>,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        v_flex()
            .pad_start(EVAL_BAR + EVAL_GAP)
            .gap(space::XS)
            .child(
                h_flex()
                    .h(px(36.))
                    .gap(space::M)
                    .children(material)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(widgets::move_row(entry, voice)),
                    )
                    .children(self.panel_place.is_out().then(|| put_back_button(cx))),
            )
            .children(voice_line)
            .children(self.move_box.message(palette))
            .children(
                self.saver
                    .problems(cx)
                    .into_iter()
                    .enumerate()
                    .map(|(ix, error)| {
                        div()
                            .id(("analysis-problem", ix))
                            .test_support()
                            .aria_label(error.clone())
                            .text_size(font::SMALL)
                            .text_color(palette.error)
                            .child(error)
                    }),
            )
    }
}

impl Render for AnalysisPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let allowed = Self::assistance_allowed(cx);
        let using_cloud = self.using_cloud(cx);
        let show_bar = allowed && (Self::engine_on(cx) || using_cloud) && !self.hides_engine();
        let bar_line = self.bar_line(cx);
        let position = self.position();
        let result = position
            .as_ref()
            .filter(|position| game_over(Some(position)).is_some())
            .map(result_of);
        let board_size = self.board_size(window, cx);
        let entry = widgets::move_entry(&self.move_box.input, true, &palette);
        let (voice, voice_line) = self.voice_bar(cx);
        let pocket = |color: Color| {
            crate::board::pocket(&self.board, color, cx)
                .map(|pocket| div().pad_start(EVAL_BAR + EVAL_GAP).child(pocket))
        };
        let (top_pocket, bottom_pocket) = (pocket(!self.orientation), pocket(self.orientation));
        let fen = self.node().fen.clone();
        let piece_set = crate::settings::frontend(cx).piece_set.clone();
        let material = |color: Color, id: &'static str| {
            widgets::material(&fen, color == Color::White, &piece_set, &palette)
                .map(|won| div().id(id).test_support().child(won))
        };
        let board_column = v_flex()
            .w(board_size + EVAL_BAR + EVAL_GAP)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(
                h_flex()
                    .h(MATERIAL_ROW)
                    .pad_start(EVAL_BAR + EVAL_GAP)
                    .children(material(!self.orientation, "analysis-material-far")),
            )
            .children(top_pocket)
            .child(
                h_flex()
                    .items_stretch()
                    .gap(EVAL_GAP)
                    .when(show_bar, |row| {
                        row.child(div().pb(crate::board::outside_gutter(cx)).child(
                            crate::engine_view::eval_bar(
                                bar_line.as_ref(),
                                self.orientation,
                                result,
                            ),
                        ))
                    })
                    .when(!show_bar, |row| row.pad_start(EVAL_BAR + EVAL_GAP))
                    .child(
                        crate::game::surface::wheel(div().id("analysis-board").test_support(), cx)
                            .w(board_size)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)),
                            )
                            .child(crate::board::resizable(&self.board)),
                    ),
            )
            .children(bottom_pocket)
            .child(
                self.render_move_box(
                    entry,
                    (voice, voice_line),
                    material(self.orientation, "analysis-material-near")
                        .map(IntoElement::into_any_element),
                    &palette,
                    cx,
                ),
            );
        let panel = if self.panel_place.is_out() {
            None
        } else if self.layout.is_stacked() {
            Some(self.render_panel(window, cx))
        } else {
            let mut style = panel_style(self.panel_height(board_size), PANEL_MAX);
            style.margin.top = Some((MATERIAL_ROW + widgets::STACK_GAP).into());
            Some(self.panel.clone().cached(style).into_any_element())
        };
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &Undo, window, cx| this.undo(window, cx)))
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.redo(window, cx)))
            .child(self.layout.render_under(
                "analysis",
                self.study_bar.clone(),
                board_column,
                panel,
                window,
                cx,
            ))
    }
}
