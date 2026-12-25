use super::*;
use kchess_domain::position::LineMove;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;

impl OpeningsPage {
    pub(super) fn render_card(
        &mut self,
        item: &Entry,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let board = self.preview(&item.fen, true, cx);
        let (open, train) = (item.moves.clone(), item.clone());
        let page = cx.entity().downgrade();
        widgets::StudyCard {
            id: item.name.clone(),
            name: item.name.clone(),
            picture: Some(widgets::CardPicture::Board(board.into())),
            location: item.eco.clone(),
            description: Some(item.san.clone()),
            edited: None,
            rows: 2,
            menu: None,
            found: Vec::new(),
            action: Button::new(SharedString::from(format!("train-{}", item.name)))
                .outline()
                .small()
                .h(px(28.))
                .w_full()
                .icon(icon("graduation-cap"))
                // gpui-lints: allow(icon_per_label) trains the opening; Train on Puzzles starts puzzles
                .label(text::NAV_TRAIN)
                .accessibility_label(text::openings::train(&item.name))
                .on_click(move |_, window, cx| {
                    Self::train(
                        OpeningChoice {
                            name: train.name.clone(),
                            moves: train.moves.clone(),
                        },
                        window,
                        cx,
                    )
                })
                .into_any_element(),
            width,
            on_open: std::rc::Rc::new(move |window, cx| {
                page.update(cx, |page, cx| {
                    page.show_line(Some(open.clone()), window, cx)
                })
                .ok();
            }),
        }
        .into_any_element()
    }

    fn toggle(&mut self, name: &str, cx: &mut Context<Self>) {
        if !self.expanded.remove(name) {
            self.expanded.insert(name.to_string());
        }
        cx.notify();
    }

    pub(super) fn render_node(
        &self,
        node: &OpeningNode,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let open = self.expanded.contains(&node.name);
        let name = node.name.clone();
        let toggle = {
            let name = name.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(&name, cx))
        };
        let row = h_flex()
            .gap(space::S)
            .min_h(px(28.))
            .when(!node.children.is_empty(), |row| {
                row.child(
                    Button::new(SharedString::from(format!("toggle-{name}")))
                        .ghost()
                        .small()
                        .size(kchess_ui::widgets::ICON_TARGET)
                        .icon(if open {
                            icon("chevron-down")
                        } else {
                            icon("chevron-right")
                        })
                        .accessibility_label(if open {
                            text::openings::hide_variations(&node.name)
                        } else {
                            text::openings::show_variations(&node.name)
                        })
                        .on_click(toggle),
                )
            })
            .when(node.children.is_empty(), |row| {
                row.child(div().w(px(24.)).flex_none())
            })
            .child({
                let link = div()
                    .id(SharedString::from(format!("open-{name}")))
                    .test_support()
                    .role(Role::Link)
                    .keyboard_focus(palette.primary)
                    .aria_label(node.label.clone())
                    .min_w_0()
                    .truncate()
                    .cursor_pointer()
                    .pressable_link()
                    .child(node.label.clone());
                match &node.moves {
                    Some(moves) => {
                        let moves = moves.clone();
                        link.on_click(cx.listener(move |this, _, window, cx| {
                            this.show_line(Some(moves.clone()), window, cx)
                        }))
                    }
                    None => {
                        let name = name.clone();
                        link.on_click(cx.listener(move |this, _, _, cx| this.toggle(&name, cx)))
                    }
                }
            })
            .children(node.eco.clone().map(|eco| widgets::caption(eco, palette)));
        v_flex()
            .child(row)
            .when(open, |entry| {
                entry.child(
                    v_flex()
                        .margin_start(space::M)
                        .pad_start(space::M)
                        .border_start_1()
                        .border_color(palette.border)
                        .children(
                            node.children
                                .iter()
                                .map(|child| self.render_node(child, cx, palette))
                                .collect::<Vec<_>>(),
                        ),
                )
            })
            .into_any_element()
    }

    pub(super) fn prune_previews(&mut self, cx: &App) {
        if fold(&self.query).split_whitespace().next().is_some() {
            return;
        }
        let recent: Vec<Entry> = Self::recent(cx)
            .iter()
            .filter_map(|choice| entry(&choice.moves, Some(&choice.name)))
            .collect();
        let catalog = &self.catalog;
        self.previews.retain(|(fen, in_card)| match in_card {
            true => catalog.popular.iter().any(|item| &item.fen == fen),
            false => recent.iter().any(|item| &item.fen == fen),
        });
    }

    pub(super) fn render_browser(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let folded = fold(&self.query);
        let words: Vec<&str> = folded.split_whitespace().collect();
        let mut body =
            v_flex()
                .gap(space::XXL)
                .w_full()
                .max_w(BROWSER_MAX)
                .child(widgets::search_input(
                    &self.search,
                    text::openings::SEARCH_OPENINGS,
                ));
        if !words.is_empty() {
            return body
                .child(self.render_results(&words, palette, cx))
                .into_any_element();
        }
        let width = crate::play_layout::column_width(window, BROWSER_MAX, self.area.size().width);
        let recent: Vec<Entry> = Self::recent(cx)
            .iter()
            .filter_map(|choice| entry(&choice.moves, Some(&choice.name)))
            .collect();
        let catalog = self.catalog.clone();
        if !recent.is_empty() {
            let (count, item) = widgets::columns(width, px(220.), px(8.));
            let items = recent
                .iter()
                .map(|recent| self.recent_item(recent, item, palette, cx));
            let rows = widgets::rows(items, count, space::S);
            body = body.child(
                v_flex()
                    .child(widgets::heading(text::openings::RECENT, palette).mb(space::S))
                    .child(v_flex().gap(space::S).children(rows)),
            );
        }
        let (count, card_width) = widgets::columns(width, CARD_MIN, CARD_GAP);
        let cards = catalog
            .popular
            .iter()
            .map(|item| self.render_card(item, card_width, cx));
        let rows = widgets::rows(cards, count, CARD_GAP)
            .into_iter()
            .map(|row| row.items_stretch());
        body = body.child(
            v_flex()
                .child(widgets::heading(text::openings::POPULAR, palette).mb(space::S))
                .child(v_flex().gap(CARD_GAP).children(rows)),
        );
        body = body.child(self.render_all_openings(&catalog, palette, cx));
        body.into_any_element()
    }

    fn render_results(&self, words: &[&str], palette: &Palette, cx: &Context<Self>) -> Div {
        let catalog = self.catalog.clone();
        let matches: Vec<_> = catalog
            .named
            .iter()
            .filter(|(_, _, _, key)| words.iter().all(|word| key.contains(word)))
            .collect();
        let total = matches.len();
        let rows: Vec<AnyElement> = matches
            .into_iter()
            .take(LIMIT)
            .map(|(name, eco, moves, _)| {
                let moves = moves.clone();
                h_flex()
                    .id(SharedString::from(format!("result-{name}")))
                    .test_support()
                    .role(Role::Link)
                    .aria_label(name.clone())
                    .justify_between()
                    .gap(space::M)
                    .py(space::XS)
                    .child(
                        div()
                            .id(SharedString::from(format!("result-name-{name}")))
                            .min_w_0()
                            .cursor_pointer()
                            .pressable_link()
                            .child(widgets::highlighted(
                                name.clone(),
                                &quick_pick::found(name, words, fold_char),
                                palette,
                            )),
                    )
                    .child(widgets::caption(eco.clone(), palette))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_line(Some(moves.clone()), window, cx)
                    }))
                    .into_any_element()
            })
            .collect();
        widgets::card(palette)
            .when(total == 0, |card| {
                card.child(
                    div()
                        .text_size(font::LARGE)
                        .text_color(palette.text_muted)
                        .child(text::openings::NO_OPENINGS_FOUND),
                )
            })
            .children(rows)
            .when(total > LIMIT, |card| {
                card.child(
                    div()
                        .mt(space::S)
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child(text::openings::of_openings(LIMIT, total)),
                )
            })
    }

    fn recent_item(
        &mut self,
        recent: &Entry,
        item: Pixels,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let board = self.preview(&recent.fen, false, cx);
        let moves = recent.moves.clone();
        h_flex()
            .id(SharedString::from(format!("recent-{}", recent.name)))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .aria_label(recent.name.clone())
            .w(item)
            .gap(space::S)
            .pad_start(space::S_NUDGE)
            .pad_end(space::M)
            .py(space::S_NUDGE)
            .border_1()
            .border_color(palette.border)
            .rounded(radii::BOX)
            .bg(palette.elevated)
            .cursor_pointer()
            .pressable(palette)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.show_line(Some(moves.clone()), window, cx)
            }))
            .child(
                div()
                    .w(px(44.))
                    .flex_none()
                    .child(crate::board::cached(&board)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(recent.name.clone()),
            )
            .child(widgets::caption(recent.eco.clone(), palette))
            .into_any_element()
    }

    fn render_all_openings(
        &self,
        catalog: &Catalog,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let group = crate::prefs::get(cx)
            .openings_group
            .unwrap_or(OpeningsGroup::E4);
        let families: Vec<AnyElement> = catalog
            .tree
            .iter()
            .filter(|node| group_of(node) == group)
            .map(|node| self.render_node(node, cx, palette))
            .collect();
        v_flex()
            .child(widgets::heading(text::openings::ALL_OPENINGS, palette).mb(space::S))
            .child(
                div().mb(space::M).child(widgets::header_pills(
                    "openings-group",
                    GROUPS
                        .iter()
                        .map(|(_, label, _)| Pill {
                            icon: None,
                            label: (*label).into(),
                            badge: None,
                            disabled: false,
                        })
                        .collect(),
                    GROUPS
                        .iter()
                        .position(|(shown, _, _)| *shown == group)
                        .unwrap_or(0),
                    |index, window, cx| {
                        crate::prefs::set(cx, ViewPreference::OpeningsGroup(Some(GROUPS[index].0)));
                        window.refresh();
                    },
                    palette,
                )),
            )
            .child(widgets::card(palette).children(families))
    }

    pub(super) fn render_detail(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let line = self.line.clone().unwrap_or_default();
        let steps = line_of(&line);
        let opening = opening_at(&line);
        let title = opening.as_ref().map_or_else(
            || text::openings::STARTING_POSITION.to_string(),
            |(name, _)| name.clone(),
        );
        let board_size = self.layout.board_size(window, cx);
        let board_column = v_flex()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(crate::board::resizable(&self.board))
            .child(self.move_box.lone(true, palette));
        let moves = self.render_moves(&line, &steps, palette, cx);
        let description = self.render_description(palette, cx);
        let actions = detail_actions(&title, &line, steps.is_empty(), opening.clone());
        let panel = widgets::side_panel(palette)
            .h(board_size + px(36.) + widgets::STACK_GAP)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(detail_head(cx))
            .child(
                v_flex()
                    .child(
                        div()
                            .id("opening-title")
                            .test_support()
                            .aria_label(title.clone())
                            .text_label()
                            .text_color(palette.highlighted)
                            .child(title),
                    )
                    .children(opening.as_ref().map(|(_, eco)| {
                        div()
                            .text_size(font::LARGE)
                            .text_color(palette.text_muted)
                            .child(eco.clone())
                    })),
            )
            .when(!steps.is_empty(), |panel| panel.child(moves))
            .child(actions)
            .child(
                v_flex()
                    .id("opening-more")
                    .flex_1()
                    .min_h_0()
                    .gap(space::M)
                    .overflow_y_scroll()
                    .child(self.explorer.clone())
                    .when(self.popularity_months > 0, |more| {
                        more.child(self.render_popularity(palette))
                    })
                    .children(description.map(|description| {
                        div()
                            .pt(space::M)
                            .border_t_1()
                            .border_color(palette.border)
                            .child(description)
                    })),
            );
        self.layout
            .render("opening-detail", board_column, panel, window, cx)
            .into_any_element()
    }

    fn render_moves(
        &self,
        line: &[String],
        steps: &[LineMove],
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Div {
        let figurine = crate::notation::figurine(cx);
        h_flex()
            .flex_wrap()
            .gap_x(space::S)
            .gap_y(space::XXS)
            .text_size(font::LARGE)
            .children(steps.iter().enumerate().map(|(index, step)| {
                let upto = line[..=index].to_vec();
                let current = index + 1 == steps.len();
                h_flex()
                    .gap(space::XS)
                    .when(index % 2 == 0, |row| {
                        row.child(
                            div()
                                .text_color(palette.text_muted)
                                .child(format!("{}.", index / 2 + 1)),
                        )
                    })
                    .child(
                        div()
                            .id(("opening-move", index))
                            .test_support()
                            .role(Role::Button)
                            .keyboard_focus(palette.primary)
                            .aria_label(step.san.clone())
                            .px(space::XS)
                            .rounded(radii::SMALL)
                            .cursor_pointer()
                            .when(current, |chip| chip.font_weight(FontWeight::MEDIUM))
                            .pressable(palette)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.show_line(Some(upto.clone()), window, cx)
                            }))
                            .child(crate::notation::shown(&step.san, &figurine)),
                    )
            }))
    }

    fn render_description(&self, palette: &Palette, cx: &Context<Self>) -> Option<Div> {
        let page = self.description.clone()?;
        let blocks = page.blocks;
        let shown: Vec<DescriptionBlock> = if self.full_description {
            blocks.clone()
        } else {
            blocks
                .iter()
                .find(|block| !block.heading)
                .cloned()
                .into_iter()
                .collect()
        };
        let more = blocks.len() > shown.len() || self.full_description;
        let url = page.url;
        Some(
            v_flex()
                .gap(space::S)
                .children(shown.into_iter().map(|block| {
                    div()
                        .text_size(font::LARGE)
                        .when(block.heading, |text| text.font_weight(FontWeight::MEDIUM))
                        .child(block.text)
                }))
                .when(more, |section| {
                    section.child(
                        h_flex().child(
                            widgets::text_button("description-more")
                                .label(if self.full_description {
                                    text::openings::SHOW_LESS
                                } else {
                                    text::openings::SHOW_MORE
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.full_description = !this.full_description;
                                    cx.notify();
                                })),
                        ),
                    )
                })
                .child(
                    h_flex()
                        .gap(space::XS)
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child(text::openings::EXCERPT_FROM)
                        .child(
                            div()
                                .id("wikibooks")
                                .role(Role::Link)
                                .keyboard_focus(palette.primary)
                                .aria_label(text::openings::WIKIBOOKS)
                                .underline()
                                .cursor_pointer()
                                .on_click(move |_, _, cx| cx.open_url(&url))
                                .child(text::openings::WIKIBOOKS),
                        )
                        .child("·")
                        .child(
                            div()
                                .id("cc-by-sa")
                                .role(Role::Link)
                                .keyboard_focus(palette.primary)
                                .aria_label(text::openings::CC_BY_SA_4_0)
                                .underline()
                                .cursor_pointer()
                                .on_click(|_, _, cx| {
                                    cx.open_url("https://creativecommons.org/licenses/by-sa/4.0/")
                                })
                                .child(text::openings::CC_BY_SA_4_0),
                        ),
                ),
        )
    }

    fn render_popularity(&self, palette: &Palette) -> Div {
        v_flex()
            .pt(space::M)
            .border_t_1()
            .border_color(palette.border)
            .gap(space::XS)
            .child(
                h_flex()
                    .gap(space::XS)
                    .text_size(font::SMALL)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.text_muted)
                    .child(text::openings::popularity_of(&self.popularity_san))
                    .child(
                        div()
                            .id("popularity-about")
                            .tooltip(|window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(
                                    text::openings::SHARE_OF_LICHESS_BLITZ_RAPID_AND.text(),
                                )
                                .build(window, cx)
                            })
                            .child(icon("info").size(icon_size::SMALL)),
                    ),
            )
            .child(self.popularity.clone())
    }
}

fn detail_head(cx: &Context<OpeningsPage>) -> Div {
    h_flex().gap(space::S).child(div().flex_1()).child(
        Button::new("openings-flip")
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon("arrow-up-down"))
            .tooltip_with_action(text::FLIP_BOARD, &kchess_ui_board::FlipBoard, None)
            .accessibility_label(text::FLIP_BOARD)
            .on_click(cx.listener(|this, _, _, cx| this.flip(cx))),
    )
}

fn detail_actions(
    title: &str,
    line: &[String],
    no_moves: bool,
    puzzles: Option<(String, String)>,
) -> Div {
    let train_choice = OpeningChoice {
        name: title.to_string(),
        moves: line.to_vec(),
    };
    let analyse_line = line.to_vec();
    h_flex()
        .flex_wrap()
        .gap(space::S)
        .child(
            Button::new("train-line")
                .primary()
                .icon(icon("graduation-cap"))
                .label(text::openings::TRAIN_THIS_LINE)
                .disabled(no_moves)
                .on_click(move |_, window, cx| {
                    OpeningsPage::train(train_choice.clone(), window, cx)
                }),
        )
        .child(
            Button::new("analyse-line")
                .outline()
                .icon(icon("microscope"))
                .label(text::openings::ANALYSE)
                .on_click(move |_, window, cx| {
                    kchess_ui_board::analysis::open(
                        kchess_ui_board::analysis::Open::Line(analyse_line.clone()),
                        window,
                        cx,
                    )
                }),
        )
        .children(puzzles.map(|(name, _)| {
            Button::new("train-puzzles")
                .outline()
                .icon(icon("puzzle"))
                .label(text::openings::TRAIN_WITH_PUZZLES)
                .on_click(move |_, window, cx| {
                    kchess_ui_nav::link::follow(Link::OpeningPuzzles(name.clone()), window, cx)
                })
        }))
}
