use super::*;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenu};
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

pub(super) fn source_tabs(
    source: Source,
    cx: &mut Context<HistoryPage>,
    palette: &Palette,
) -> impl IntoElement {
    let connected = !crate::accounts::handle(cx).read(cx).connected().is_empty();
    let mut sources = vec![Source::Computer, Source::Board, Source::Lichess];
    if connected {
        sources.extend([Source::Bookmarks, Source::Imported]);
    }
    let page = cx.entity().downgrade();
    widgets::header_pills(
        "history-source",
        sources
            .iter()
            .map(|source| widgets::Pill {
                icon: None,
                label: SharedString::new_static(source.label()),
                badge: None,
                disabled: false,
            })
            .collect(),
        sources.iter().position(|item| *item == source).unwrap_or(0),
        move |index, _, cx| {
            page.update(cx, |page, cx| page.choose_source(sources[index], cx))
                .ok();
        },
        palette,
    )
}

pub(super) fn empty(
    glyph: Icon,
    title: &'static str,
    description: &'static str,
    action: Button,
    palette: &Palette,
) -> impl IntoElement {
    widgets::card(palette)
        .items_center()
        .py(space::XXXL)
        .child(widgets::empty_state(glyph, title, description, palette).child(action))
}

impl HistoryPage {
    pub(super) fn render_open(
        &self,
        game: &PlayedGame,
        replay: &Entity<GameReplay>,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let exported = game.clone();
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .child(
                        Button::new("previous-game")
                            .ghost()
                            .icon(icon("chevron-left"))
                            .tooltip(text::history::PREVIOUS_GAME)
                            .accessibility_label(text::history::PREVIOUS_GAME)
                            .disabled(self.neighbour(-1, cx).is_none())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.step_game(-1, window, cx)),
                            ),
                    )
                    .child(
                        Button::new("next-game")
                            .ghost()
                            .icon(icon("chevron-right"))
                            .tooltip(text::history::NEXT_GAME)
                            .accessibility_label(text::history::NEXT_GAME)
                            .disabled(self.neighbour(1, cx).is_none())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.step_game(1, window, cx)),
                            ),
                    )
                    .child(badge(&self.outcome_of(game, cx), None, palette))
                    .child(text::history::vs_2(
                        game.white.as_str(),
                        game.black.as_str(),
                    ))
                    .child(
                        Button::new("export-open")
                            .outline()
                            .label(text::history::EXPORT_PGN)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.export(&exported, window, cx)
                            })),
                    )
                    .child({
                        let opened = game.clone();
                        Button::new("open-analysis")
                            .primary()
                            .icon(icon("chart-line"))
                            .label(text::history::OPEN_ANALYSIS)
                            .on_click(move |_, window, cx| analyse(&opened, window, cx))
                    })
                    .children(
                        self.message
                            .clone()
                            .map(|message| widgets::caption(message, palette)),
                    ),
            )
            .child(div().flex_1().min_h_0().child(replay.clone()))
            .into_any_element()
    }

    pub(super) fn render_list(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let games = self.games(cx);
        if games.is_empty() && self.all_games(cx).is_empty() {
            let (label, page, description) = if self.source == Source::Computer {
                (
                    text::PLAY_THE_COMPUTER,
                    Page::Computer,
                    text::history::EVERY_GAME_AGAINST_THE_COMPUTER_IS,
                )
            } else {
                (
                    text::history::PLAY_OVER_THE_BOARD,
                    Page::Local,
                    text::history::EVERY_GAME_OVER_THE_BOARD_IS,
                )
            };
            return empty(
                icon("history"),
                text::history::NO_SAVED_GAMES_YET.as_str(),
                description.as_str(),
                Button::new("history-play")
                    .primary()
                    .label(label)
                    .on_click(move |_, window, cx| kchess_ui_nav::shell::open(page, window, cx)),
                palette,
            )
            .into_any_element();
        }
        let outcomes: Vec<String> = games.iter().map(|game| self.outcome_of(game, cx)).collect();
        let filter_tabs = self.render_filters(&outcomes, cx, palette);
        let shown: Vec<(&PlayedGame, &String)> = games
            .iter()
            .copied()
            .zip(&outcomes)
            .filter(|(_, outcome)| self.filter.shows(outcome))
            .collect();
        let nothing_shown = shown.is_empty();
        let nothing_to_export = shown
            .iter()
            .all(|(game, _)| game.source == HistoryKind::Clock);
        let pages = page_count(shown.len());
        let current = self.page.min(pages - 1);
        let narrow = self.narrow();
        let header = self.render_header(narrow, palette);
        let rows = shown
            .iter()
            .skip(current * PAGE_SIZE)
            .take(PAGE_SIZE)
            .enumerate()
            .map(|(index, (game, outcome))| {
                self.render_row(index, game, outcome, narrow, cx, palette)
            })
            .collect::<Vec<_>>();
        let list = widgets::card(palette)
            .text_size(font::LARGE)
            .child(header)
            .children(rows)
            .when(nothing_shown, |card| card.child(no_match(cx)))
            .when(pages > 1, |card| {
                card.child(div().pt(space::L).child(widgets::pager(
                    "history",
                    current,
                    pages,
                    cx.listener(|this, page: &usize, _, cx| {
                        this.page = *page;
                        cx.notify();
                    }),
                )))
            });
        v_flex()
            .gap(space::L)
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(space::M)
                    .child(filter_tabs)
                    .child(div().w(px(200.)).child(widgets::search_input(
                        &self.search_input,
                        text::history::SEARCH_BY_OPPONENT_OR_OPENING,
                    )))
                    .child(self.render_period(cx))
                    .child(self.render_order(cx))
                    .child(
                        Button::new("history-export-all")
                            .outline()
                            .icon(icon("download"))
                            .label(text::history::EXPORT)
                            .tooltip(text::history::SAVE_THE_GAMES_LISTED_AS_ONE)
                            .disabled(nothing_to_export)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.export_shown(window, cx)),
                            ),
                    )
                    .child(render_delete_listed(
                        shown.iter().all(|(game, _)| !game.finished),
                        cx,
                    )),
            )
            .child(list)
            .into_any_element()
    }

    fn render_order(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        Button::new("history-order")
            .ghost()
            .icon(icon("arrow-up-down"))
            .label(if self.oldest_first {
                text::history::OLDEST_FIRST
            } else {
                text::history::NEWEST_FIRST
            })
            .on_click(cx.listener(|this, _, _, cx| this.turn_order(cx)))
    }

    fn render_period(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let page = cx.entity().downgrade();
        let chosen = self.period;
        Button::new("history-period")
            .ghost()
            .icon(icon("calendar-days"))
            .label(chosen.label())
            .dropdown_menu(move |mut menu, _, _| {
                for (period, label) in PERIODS {
                    let page = page.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(period == chosen)
                            .on_click(move |_, _, cx| {
                                page.update(cx, |page, cx| page.choose_period(period, cx))
                                    .ok();
                            }),
                    );
                }
                menu
            })
    }

    fn render_filters(
        &self,
        outcomes: &[String],
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let count = |filter: Filter| filter.count(outcomes);
        let filters = filters(self.source);
        let page = cx.entity().downgrade();
        let choices: Vec<Filter> = filters.iter().map(|(filter, _)| *filter).collect();
        widgets::pills(
            "history-filter",
            filters
                .iter()
                .map(|(filter, label)| {
                    let count = count(*filter);
                    Pill {
                        icon: None,
                        label: (*label).into(),
                        badge: Some(count.to_string().into()),
                        disabled: count == 0 && self.filter != *filter,
                    }
                })
                .collect(),
            choices
                .iter()
                .position(|filter| *filter == self.filter)
                .unwrap_or(0),
            move |index, _, cx| {
                page.update(cx, |page, cx| page.choose_filter(choices[index], cx))
                    .ok();
            },
            true,
            palette,
        )
        .into_any_element()
    }

    fn render_header(&self, narrow: bool, palette: &Palette) -> AnyElement {
        let head = |label: &'static str| {
            div()
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .child(label)
                .into_any_element()
        };
        columns(
            h_flex()
                .id("history-head")
                .pad_start(space::M)
                .pad_end(space::S)
                .pb(space::S)
                .border_b_1()
                .border_color(palette.border),
            [
                head(text::history::RESULT.as_str()),
                head(if self.source == Source::Computer {
                    text::history::OPPONENT.as_str()
                } else {
                    text::PAGE_PLAYERS.as_str()
                }),
                head(text::history::GAME.as_str()),
                head(text::history::DATE.as_str()),
                div().into_any_element(),
            ],
            narrow,
        )
    }

    fn render_row(
        &self,
        index: usize,
        game: &PlayedGame,
        outcome: &str,
        narrow: bool,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let searched = self.search.to_lowercase();
        let id = game.id.clone();
        let clock = game.source == HistoryKind::Clock;
        let side = game.player_side();
        let variant = game.setup.variant;
        let details = [
            (narrow && variant != Variant::Standard)
                .then(|| text::variant_named(variant).as_str().to_string()),
            Some(details(game)),
            self.opening(game).filter(|_| opening_names_shown(cx)),
        ]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        let mut kind = time_label(game.time_control.as_str());
        if variant != Variant::Standard {
            kind.push_str(&format!(" · {}", text::variant_named(variant).as_str()));
        }
        let lit = |text: String| {
            let found = quick_pick::found(&text, &[searched.as_str()], quick_pick::lower);
            widgets::highlighted(text, &found, palette)
        };
        let players = v_flex()
            .min_w_0()
            .child(
                h_flex()
                    .gap(space::S)
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .children(side.map(widgets::side_dot))
                    .child(div().min_w_0().truncate().child(lit(opponent(game)))),
            )
            .when(!details.is_empty(), |cell| {
                cell.child(
                    div()
                        .truncate()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child(lit(details)),
                )
            });
        let game_cell = v_flex()
            .child(if clock {
                text::history::CLOCK_ONLY.to_string()
            } else {
                move_count(game.moves.len())
            })
            .child(widgets::caption(kind, palette));
        let actions = row_actions(&id, game, clock, cx);
        let opened = id.clone();
        let menu = GameMenu {
            id: id.clone(),
            clock,
            finished: game.finished,
            page: cx.entity().downgrade(),
        };
        let row = columns(
            h_flex()
                .id(("history-row", index))
                .role(Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(text::history::vs_2(
                    game.white.as_str(),
                    game.black.as_str(),
                ))
                .pad_start(space::M)
                .pad_end(space::S)
                .py(space::M)
                .when(index > 0, |row| {
                    row.border_t_1().border_color(palette.border)
                })
                .when(!clock, |row| {
                    row.cursor_pointer()
                        .pressable(palette)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(game) = played_game(&opened, cx) {
                                this.open_game(game, window, cx)
                            }
                        }))
                }),
            [
                badge(outcome, Some(BADGE_WIDTH), palette).into_any_element(),
                players.into_any_element(),
                game_cell.into_any_element(),
                div()
                    .text_color(palette.text_muted)
                    .child(crate::game::game_date(game.started_at))
                    .into_any_element(),
                actions.into_any_element(),
            ],
            narrow,
        );
        div()
            .id(("history-row-menu", index))
            .child(row)
            .context_menu(move |popup, _, _| menu.items(popup, true))
            .into_any_element()
    }
}

fn columns(row: Stateful<Div>, cells: [AnyElement; 5], narrow: bool) -> AnyElement {
    let [result, players, game, date, actions] = cells;
    row.test_support()
        .gap(space::M)
        .child(div().w(BADGE_WIDTH).flex_none().child(result))
        .child(div().flex_1().min_w_0().child(players))
        .when(!narrow, |row| {
            row.child(div().w(px(112.)).flex_none().child(game))
                .child(div().w(px(104.)).flex_none().child(date))
        })
        .child(div().w(px(32.)).flex_none().child(actions))
        .into_any_element()
}

#[derive(Clone)]
struct GameMenu {
    id: String,
    clock: bool,
    finished: bool,
    page: WeakEntity<HistoryPage>,
}

impl GameMenu {
    fn items(&self, menu: PopupMenu, open: bool) -> PopupMenu {
        let GameMenu {
            id,
            clock,
            finished,
            page,
        } = self.clone();
        let (opened, exported, deleted) = (id.clone(), id.clone(), id);
        let (open_page, export_page, delete_page) = (page.clone(), page.clone(), page);
        menu.when(open && !clock, |menu| {
            menu.item(
                PopupMenuItem::new(text::DROP_TO_OPEN)
                    .icon(icon("play"))
                    .on_click(move |_, window, cx| {
                        if let Some(game) = played_game(&opened, cx) {
                            open_page
                                .update(cx, |page, cx| page.open_game(game, window, cx))
                                .ok();
                        }
                    }),
            )
            .separator()
        })
        .item(
            PopupMenuItem::new(if clock {
                text::history::COPY_SUMMARY
            } else {
                text::history::EXPORT_PGN
            })
            .icon(if clock {
                icon("copy")
            } else {
                icon("download")
            })
            .on_click(move |_, window, cx| {
                if let Some(game) = played_game(&exported, cx) {
                    export_page
                        .update(cx, |page, cx| page.export(&game, window, cx))
                        .ok();
                }
            }),
        )
        .when(finished, |menu| {
            menu.separator().item(
                PopupMenuItem::new(text::history::DELETE_2)
                    .icon(icon("trash-2"))
                    .on_click(move |_, window, cx| {
                        if let Some(game) = played_game(&deleted, cx) {
                            delete_page
                                .update(cx, |page, cx| page.delete(game, window, cx))
                                .ok();
                        }
                    }),
            )
        })
    }
}

fn row_actions(
    id: &str,
    game: &PlayedGame,
    clock: bool,
    cx: &Context<HistoryPage>,
) -> impl IntoElement + use<> {
    let menu = GameMenu {
        id: id.to_string(),
        clock,
        finished: game.finished,
        page: cx.entity().downgrade(),
    };
    Button::new(SharedString::from(format!("actions-{id}")))
        .ghost()
        .small()
        .size(kchess_ui::widgets::ICON_TARGET)
        .icon(icon("ellipsis"))
        .accessibility_label(text::history::actions_for_the_game_from(
            crate::game::game_date(game.started_at),
        ))
        .tooltip(text::history::ACTIONS)
        .dropdown_menu_with_anchor(Anchor::TopRight, move |popup, _, _| {
            menu.items(popup, false)
        })
}

fn render_delete_listed(nothing: bool, cx: &Context<HistoryPage>) -> impl IntoElement + use<> {
    Button::new("history-delete-listed")
        .ghost()
        .icon(icon("trash-2"))
        .label(text::history::DELETE_THESE_GAMES)
        .disabled(nothing)
        .on_click(cx.listener(|this, _, window, cx| this.ask_delete_listed(window, cx)))
}

fn no_match(cx: &Context<HistoryPage>) -> impl IntoElement + use<> {
    let palette = *cx.global::<Palette>();
    v_flex()
        .items_center()
        .gap(space::S)
        .py(space::XL)
        .child(
            icon("search")
                .size(icon_size::LARGE)
                .text_color(palette.text_muted),
        )
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .text_color(palette.highlighted)
                .child(text::history::NO_GAMES_MATCH),
        )
        .child(
            Button::new("show-all")
                .outline()
                .label(text::history::SHOW_ALL_GAMES)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.clear_search(window, cx);
                    this.choose_period(Period::Any, cx);
                    this.choose_filter(Filter::All, cx)
                })),
        )
}
