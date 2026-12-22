use super::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::chess;
use kchess_ui::theme::font;

#[derive(Clone, Copy)]
struct TileGrid<'a> {
    fen: &'a str,
    total: u64,
    tile: Pixels,
}

pub(super) fn category(value: Option<TablebaseCategory>, opponent: bool) -> &'static str {
    value.map_or("", |value| {
        if opponent {
            value.for_opponent()
        } else {
            value
        }
        .label()
    })
}

fn count(n: Option<i64>) -> u64 {
    n.map_or(0, |n| n.max(0) as u64)
}

fn games(entry: &LookupMove) -> u64 {
    count(entry.white) + count(entry.draws) + count(entry.black)
}

fn games_by_outcome(entry: &LookupMove) -> [u64; 3] {
    [count(entry.white), count(entry.draws), count(entry.black)]
}

fn shares(counts: [u64; 3]) -> [u64; 3] {
    let total: u64 = counts.iter().sum();
    counts.map(|part| {
        if total == 0 {
            0
        } else {
            (100. * part as f64 / total as f64).round() as u64
        }
    })
}

pub fn result_bar(entry: &LookupMove, min_label: u64, palette: &Palette) -> impl IntoElement {
    let counts = games_by_outcome(entry);
    let percents = shares(counts);
    let looks = [chess::white_wins(), chess::draws(), chess::black_wins()];
    let first = counts.iter().position(|&part| part > 0);
    let last = counts.iter().rposition(|&part| part > 0);
    let title = SharedString::from(text::explorer::white_draw_black(
        counts[0], counts[1], counts[2],
    ));
    h_flex()
        .id(SharedString::from(format!(
            "result-bar-{}-{}-{}",
            counts[0], counts[1], counts[2]
        )))
        .flex_1()
        .min_w(px(40.))
        .h(px(16.))
        .rounded(radii::SMALL)
        .overflow_hidden()
        .border_1()
        .border_color(palette.border)
        .text_size(font::CAPTION)
        .line_height(px(14.))
        .tooltip(move |window, cx| Tooltip::new(title.clone()).build(window, cx))
        .children(
            percents
                .into_iter()
                .zip(looks)
                .enumerate()
                .map(move |(index, (pct, look))| {
                    let ends = (Some(index) == first, Some(index) == last);
                    widgets::bar_segment(div(), ends, radii::SMALL - px(1.))
                        .h_full()
                        .w(relative(pct as f32 / 100.))
                        .overflow_hidden()
                        .bg(look.fill)
                        .text_color(look.text)
                        .flex()
                        .justify_center()
                        .when(pct > min_label, |part| part.child(format!("{pct}%")))
                }),
        )
}

impl PositionExplorer {
    fn render_filters(&self, prefs: &Prefs, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let toggle =
            |id: SharedString, label: String, on: bool| widgets::toggle_button(id, label, on);
        v_flex()
            .gap(space::S)
            .text_size(font::SMALL)
            .when(
                !matches!(
                    prefs.kind,
                    PositionLookupKind::Masters | PositionLookupKind::Database
                ),
                |filters| {
                    filters.child(h_flex().flex_wrap().gap(space::XS).children(
                        Speed::ALL.iter().map(|&speed| {
                            toggle(
                                SharedString::from(format!("speed-{}", speed.as_str())),
                                widgets::speed_label(speed).into(),
                                prefs.speeds.contains(&speed),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.update_prefs(cx, |prefs| {
                                        prefs.speeds = toggled(&prefs.speeds, &speed)
                                    });
                                    this.filters_changed(cx);
                                },
                            ))
                        }),
                    ))
                },
            )
            .when(prefs.kind == PositionLookupKind::Database, |filters| {
                filters.child(
                    h_flex()
                        .flex_wrap()
                        .gap(space::XS)
                        .children(MIN_ELOS.map(|elo| {
                            let label = match elo {
                                0 => text::explorer::ANY_RATING.to_string(),
                                elo => format!("{elo}+"),
                            };
                            toggle(
                                SharedString::from(format!("min-elo-{elo}")),
                                label,
                                prefs.min_elo == elo,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.update_prefs(cx, |prefs| prefs.min_elo = elo);
                                    this.filters_changed(cx);
                                },
                            ))
                        })),
                )
            })
            .when(prefs.kind == PositionLookupKind::Opening, |filters| {
                filters.child(
                    h_flex()
                        .flex_wrap()
                        .gap(space::XS)
                        .children(EXPLORER_RATINGS.map(|rating| {
                            toggle(
                                SharedString::from(format!("rating-{rating}")),
                                format!("{rating}"),
                                prefs.ratings.contains(&rating),
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.update_prefs(cx, |prefs| {
                                        prefs.ratings = toggled(&prefs.ratings, &rating)
                                    });
                                    this.filters_changed(cx);
                                },
                            ))
                        }))
                        .child(
                            div()
                                .text_color(palette.text_muted)
                                .child(text::explorer::NONE_SELECTED_ALL_RATINGS),
                        ),
                )
            })
            .child(
                h_flex().gap(space::S).child(text::explorer::SINCE).child(
                    div().w(px(96.)).child(
                        Input::new(&self.since)
                            .xsmall()
                            .aria_label(text::explorer::SINCE),
                    ),
                ),
            )
    }

    fn render_player(&self, prefs: &Prefs, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let colors = [Color::White, Color::Black];
        let chosen = colors
            .iter()
            .position(|color| *color == prefs.color)
            .unwrap_or_default();
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .child(
                div().w(px(144.)).child(
                    Input::new(&self.player)
                        .xsmall()
                        .aria_label(text::explorer::PLAYER),
                ),
            )
            .children(
                self.accounts
                    .iter()
                    .filter(|name| **name != prefs.player)
                    .enumerate()
                    .map(|(index, name)| {
                        let name = name.clone();
                        Button::new(("explorer-account", index))
                            .outline()
                            .label(name.clone())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_player(name.clone(), window, cx)
                            }))
                    }),
            )
            .child(widgets::pills(
                "explorer-color",
                vec![
                    Pill {
                        icon: None,
                        label: text::explorer::AS_WHITE.into(),
                        badge: None,
                        disabled: false,
                    },
                    Pill {
                        icon: None,
                        label: text::explorer::AS_BLACK.into(),
                        badge: None,
                        disabled: false,
                    },
                ],
                chosen,
                {
                    let explorer = cx.entity().downgrade();
                    move |index, _, cx| {
                        explorer
                            .update(cx, |this, cx| {
                                this.update_prefs(cx, |prefs| prefs.color = colors[index]);
                                this.filters_changed(cx);
                            })
                            .ok();
                    }
                },
                true,
                palette,
            ))
    }

    fn render_database(&self, prefs: &Prefs, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let handle = cx.global::<GameDbHandle>().0.clone();
        let (count, importing) = {
            let db = handle.read(cx);
            (db.databases(cx).len(), db.busy(cx))
        };
        let sides = [None, Some(Color::White), Some(Color::Black)];
        let chosen = sides
            .iter()
            .position(|side| *side == prefs.db_color)
            .unwrap_or_default();
        let pill = |label: &'static str| Pill {
            icon: None,
            label: label.into(),
            badge: None,
            disabled: false,
        };
        v_flex()
            .gap(space::S)
            .when(count > 0, |column| {
                column.child(
                    h_flex()
                        .flex_wrap()
                        .gap(space::S)
                        .when(count > 1, |row| {
                            row.child(
                                div().w(px(160.)).child(
                                    Select::new(&self.databases)
                                        .accessibility_label(text::PAGE_DATABASE),
                                ),
                            )
                        })
                        .child(div().w(px(144.)).child(
                            Input::new(&self.db_player).aria_label(text::explorer::PLAYER_NAME),
                        ))
                        .when(!prefs.db_player.trim().is_empty(), |row| {
                            row.child(widgets::pills(
                                "explorer-db-side",
                                vec![
                                    pill(text::explorer::EITHER_SIDE.as_str()),
                                    pill(text::explorer::AS_WHITE.as_str()),
                                    pill(text::explorer::AS_BLACK.as_str()),
                                ],
                                chosen,
                                {
                                    let explorer = cx.entity().downgrade();
                                    move |index, _, cx| {
                                        explorer
                                            .update(cx, |this, cx| {
                                                this.update_prefs(cx, |prefs| {
                                                    prefs.db_color = sides[index]
                                                });
                                                this.filters_changed(cx);
                                            })
                                            .ok();
                                    }
                                },
                                true,
                                palette,
                            ))
                        }),
                )
            })
            .when(count == 0 || importing, |column| {
                column.child(game_db::import_card(cx, false, palette))
            })
    }

    fn render_moves(
        &mut self,
        result: &PositionLookup,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let moves = &result.saved.moves;
        let tablebase = result.saved.kind == PositionLookupKind::Tablebase;
        if self.layout == Layout::Grid {
            return self.render_move_tiles(result, cx, palette);
        }
        let figurine = crate::notation::figurine(cx);
        let (fen, variant) = (&result.saved.fen, self.variant.unwrap_or_default());
        v_flex()
            .gap(space::XS)
            .children(moves.iter().enumerate().map(|(index, entry)| {
                let (uci, san) = (entry.uci.clone(), entry.san.clone());
                let reached = kchess_domain::replay::replay_positions_in(
                    variant,
                    fen,
                    std::slice::from_ref(&uci),
                )
                .get(1)
                .map(|position| position.fen.clone());
                let tip = reached.map(|reached| {
                    crate::board::preview_tip(reached, uci.clone(), variant, Color::White)
                });
                h_flex()
                    .gap(space::S)
                    .child(
                        div()
                            .id(("explorer-move", index))
                            .test_support()
                            .role(Role::Button)
                            .keyboard_focus(palette.primary)
                            .aria_label(text::explorer::play(&san))
                            .w(px(56.))
                            .text_size(font::BODY)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.primary)
                            .cursor_pointer()
                            .pressable_link()
                            .when_some(tip, |cell, tip| cell.tooltip(tip))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(ExplorerEvent::Play(uci.clone()))
                            }))
                            .child(crate::notation::shown(&san, &figurine)),
                    )
                    .when(!tablebase, |row| {
                        row.child(
                            div()
                                .w(px(64.))
                                .text_align_end()
                                .text_size(font::SMALL)
                                .text_color(palette.text_muted)
                                .child(widgets::format_count(games(entry) as f64)),
                        )
                        .child(result_bar(entry, 12, palette))
                    })
                    .when(tablebase, |row| {
                        row.child(div().text_size(font::SMALL).child(
                            text::explorer::for_the_current_player(category(entry.category, true)),
                        ))
                    })
            }))
            .into_any_element()
    }

    fn render_move_tiles(
        &mut self,
        result: &PositionLookup,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let moves = &result.saved.moves;
        let fen = result.saved.fen.clone();
        let total = result
            .saved
            .total
            .map(|n| n.max(0) as u64)
            .filter(|total| *total > 0)
            .unwrap_or_else(|| moves.iter().map(games).sum());
        let width = self.area.size().width;
        let (columns, tile) = widgets::columns(width.max(TILE_MIN), TILE_MIN, TILE_GAP);
        let grid = TileGrid {
            fen: &fen,
            total,
            tile,
        };
        let tiles: Vec<AnyElement> = moves
            .iter()
            .enumerate()
            .map(|(index, entry)| self.move_tile(index, entry, &grid, cx, palette))
            .collect();
        let mut rows = Vec::new();
        let mut tiles = tiles.into_iter().peekable();
        while tiles.peek().is_some() {
            rows.push(
                h_flex()
                    .gap(TILE_GAP)
                    .items_start()
                    .children(tiles.by_ref().take(columns)),
            );
        }
        v_flex()
            .w_full()
            .gap(TILE_GAP)
            .children(rows)
            .into_any_element()
    }

    fn move_tile(
        &mut self,
        index: usize,
        entry: &LookupMove,
        grid: &TileGrid,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let TileGrid { fen, total, tile } = *grid;
        let (uci, san) = (entry.uci.clone(), entry.san.clone());
        let next = crate::next_fen(fen, &uci);
        let share = if total == 0 {
            0
        } else {
            (100. * games(entry) as f64 / total as f64).round() as u64
        };
        let opening = self.moves.as_ref().and_then(|moves| {
            let line: Vec<String> = moves.iter().cloned().chain([uci.clone()]).collect();
            kchess_domain::training::openings::opening_at(
                "standard",
                STANDARD_FEN,
                &line,
                line.len() as f64,
            )
            .map(|opening| opening.name)
        });
        let board = self.preview(&next, &uci, cx);
        let label = match &opening {
            Some(name) => format!("{san}, {name}"),
            None => san.clone(),
        };
        v_flex()
            .id(("explorer-tile", index))
            .test_support()
            .role(Role::Button)
            .keyboard_focus(palette.primary)
            .w(tile)
            .gap(space::XS)
            .p(space::S_NUDGE)
            .border_1()
            .border_color(palette.border)
            .rounded(radii::BOX)
            .text_size(font::BODY)
            .cursor_pointer()
            .pressable(palette)
            .aria_label(label)
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(ExplorerEvent::Play(uci.clone()))))
            .child(div().w_full().h(tile - px(14.)).child(board))
            .child(
                h_flex()
                    .justify_between()
                    .items_baseline()
                    .gap(space::S)
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(crate::notation::shown(&san, &crate::notation::figurine(cx))),
                    )
                    .child(widgets::caption(format!("{share}%"), palette)),
            )
            .children(opening.map(|name| {
                div()
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .truncate()
                    .child(name)
            }))
            .child(h_flex().child(result_bar(entry, 20, palette)))
            .into_any_element()
    }

    fn render_games(
        &self,
        result: &PositionLookup,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<Div> {
        let list = result
            .saved
            .games
            .as_ref()
            .filter(|games| !games.is_empty())?;
        let guessable = matches!(
            result.saved.kind,
            PositionLookupKind::Masters | PositionLookupKind::Database
        );
        let title = if guessable {
            text::explorer::TOP_GAMES
        } else {
            text::RECENT_GAMES
        };
        Some(
            v_flex()
                .gap(space::XXS)
                .child(
                    div()
                        .text_size(font::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(title),
                )
                .children(list.iter().enumerate().map(|(index, game)| {
                    let rating = |rating: Option<f64>| {
                        rating.map(|rating| format!("{rating}")).unwrap_or_default()
                    };
                    let score = match game.winner {
                        Some(Color::White) => "1-0",
                        Some(Color::Black) => "0-1",
                        None => "½-½",
                    };
                    let when = game
                        .year
                        .map(|year| year.to_string())
                        .or_else(|| game.month.clone())
                        .unwrap_or_default();
                    let muted = palette.text_muted;
                    let chosen = game.clone();
                    let guessed = game.clone();
                    let row = h_flex()
                        .id(("explorer-game", index))
                        .test_support()
                        .role(Role::Button)
                        .keyboard_focus(palette.primary)
                        .aria_label(text::explorer::OPEN_GAME)
                        .justify_between()
                        .gap(space::S)
                        .px(space::XS)
                        .py(space::XXS)
                        .rounded(radii::BOX)
                        .text_size(font::SMALL)
                        .cursor_pointer()
                        .pressable(palette)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_game(chosen.clone(), window, cx)
                        }))
                        .child(
                            h_flex()
                                .min_w_0()
                                .gap(space::XS)
                                .overflow_hidden()
                                .child(game.white.clone())
                                .child(div().text_color(muted).child(rating(game.white_rating)))
                                .child("–")
                                .child(game.black.clone())
                                .child(div().text_color(muted).child(rating(game.black_rating))),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(muted)
                                .child(format!("{score} {when}")),
                        );
                    h_flex()
                        .gap(space::XXS)
                        .child(row.flex_1().min_w_0())
                        .when(guessable, |line| {
                            line.child(
                                Button::new(("explorer-guess", index))
                                    .ghost()
                                    .small()
                                    .size(kchess_ui::widgets::ICON_TARGET)
                                    .icon(icon("target"))
                                    .tooltip(text::explorer::GUESS_THE_MOVES)
                                    .accessibility_label(text::explorer::GUESS_THE_MOVES)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.guess_game(guessed.clone(), window, cx)
                                    })),
                            )
                        })
                })),
        )
    }
}

impl PositionExplorer {
    fn render_head(
        &self,
        prefs: &Prefs,
        kinds: Vec<PositionLookupKind>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let chosen = kinds
            .iter()
            .position(|kind| *kind == prefs.kind)
            .unwrap_or_default();
        let about = if prefs.kind == PositionLookupKind::Database {
            text::explorer::FROM_A_GAME_DATABASE_ON_THIS
        } else {
            text::explorer::SENDS_THIS_POSITION_TO_LICHESS_RESULTS
        };
        let choose_kind = {
            let explorer = cx.entity().downgrade();
            let kinds = kinds.clone();
            move |index: usize, window: &mut Window, cx: &mut App| {
                let kind = kinds[index];
                explorer
                    .update(cx, |this, cx| {
                        this.lookup(Some(kind), true, Some(window), cx)
                    })
                    .ok();
            }
        };
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .child(widgets::pills(
                "explorer-kind",
                kinds
                    .iter()
                    .map(|kind| Pill {
                        icon: None,
                        label: kind_label(*kind).into(),
                        badge: None,
                        disabled: false,
                    })
                    .collect(),
                chosen,
                choose_kind,
                true,
                palette,
            ))
            .when(
                !matches!(
                    prefs.kind,
                    PositionLookupKind::Tablebase | PositionLookupKind::Masters
                ),
                |head| {
                    head.child(
                        Button::new("explorer-filters")
                            .size(px(24.))
                            .ghost()
                            .icon(icon("sliders-horizontal"))
                            .selected(self.show_filters)
                            .tooltip(text::explorer::EXPLORER_FILTERS)
                            .accessibility_label(text::explorer::EXPLORER_FILTERS)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_filters = !this.show_filters;
                                cx.notify();
                            })),
                    )
                },
            )
            .child(widgets::info_tip("explorer-about", about, palette))
    }

    fn render_result(
        &mut self,
        result: &PositionLookup,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let total = result.saved.total.filter(|total| *total > 0);
        let fetched = crate::dates::local_format(
            result.saved.fetched_at as f64,
            kchess_ui::locale::Form::Date,
        );
        let empty = result.saved.moves.is_empty();
        v_flex()
            .gap(space::S)
            .text_size(font::BODY)
            .child(
                h_flex()
                    .gap(space::XS)
                    .child(self.heading(result, cx))
                    .children(total.map(|total| {
                        div()
                            .text_color(palette.text_muted)
                            .child(text::explorer::games(widgets::format_count(total as f64)))
                    })),
            )
            .when(result.saved.kind == PositionLookupKind::Tablebase, |body| {
                let dtz = result
                    .saved
                    .dtz
                    .flatten()
                    .map_or_else(|| "unknown".to_string(), |dtz| dtz.to_string());
                body.child(
                    div()
                        .id("tablebase-dtz")
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .underline()
                        .tooltip(|window, cx| {
                            Tooltip::new(text::explorer::PLIES_TO_A_PAWN_MOVE_OR.text())
                                .build(window, cx)
                        })
                        .child(text::explorer::dtz(&dtz)),
                )
            })
            .when(result.cached, |body| {
                body.child(widgets::caption(
                    format!(
                        "{} · {fetched}",
                        result
                            .message
                            .as_ref()
                            .map_or_else(|| text::explorer::SAVED_LOOKUP.to_string(), text::said)
                    ),
                    palette,
                ))
            })
            .when(empty, |body| {
                body.child(text::explorer::NO_MOVES_FOUND_FOR_THIS_POSITION)
            })
            .child(self.render_moves(result, cx, palette))
            .children(self.render_games(result, cx, palette))
    }

    fn render_lookup_bar(&self, prefs: &Prefs, disabled: bool, cx: &mut Context<Self>) -> Div {
        h_flex()
            .flex_wrap()
            .gap(space::M)
            .text_size(font::BODY)
            .child(
                Button::new("explorer-lookup")
                    .xsmall()
                    .min_h(px(24.))
                    .outline()
                    .icon(icon("search"))
                    .label(text::explorer::LOOK_UP_THIS_POSITION)
                    .loading(self.busy)
                    .disabled(disabled)
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.lookup(None, true, Some(window), cx)
                        }),
                    ),
            )
            .child(widgets::labelled_switch(
                "explorer-follow",
                text::explorer::FOLLOW_MOVES,
                prefs.follow,
                false,
                {
                    let explorer = cx.entity().downgrade();
                    move |on, _, cx| {
                        let on = *on;
                        explorer
                            .update(cx, |this, cx| {
                                this.update_prefs(cx, |prefs| prefs.follow = on);
                                if on {
                                    this.lookup(None, false, None, cx);
                                }
                            })
                            .ok();
                    }
                },
            ))
    }

    fn render_failure(
        &self,
        failure: &CoreError,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        if failure.kind == Some(ErrorKind::Login) {
            return h_flex()
                .id("explorer-signed-out")
                .flex_wrap()
                .gap(space::S)
                .text_size(font::BODY)
                .text_color(palette.text_muted)
                .child(text::explorer::NO_LICHESS_ACCOUNT_CONNECTED)
                .child(widgets::connect_lichess("explorer-connect", cx).small())
                .into_any_element();
        }
        if self.layout == Layout::List {
            return div()
                .text_size(font::BODY)
                .text_color(palette.error)
                .child(text::said(&failure.said))
                .into_any_element();
        }
        widgets::retry_line(
            "explorer-retry",
            text::said(&failure.said),
            palette.error,
            cx.listener(|this, _, window, cx| this.lookup(None, true, Some(window), cx)),
        )
        .into_any_element()
    }
}

impl Render for PositionExplorer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let prefs = self.shown_prefs(cx);
        let kinds: Vec<PositionLookupKind> = KINDS
            .into_iter()
            .filter(|kind| self.layout.offers(*kind))
            .filter(|kind| self.answers(*kind))
            .collect();
        let needs_player = self.needs_player(cx);
        let needs_database = self.needs_database(cx);
        let head = self.render_head(&prefs, kinds, cx, &palette);
        let status = if self.busy {
            Some(if prefs.kind == PositionLookupKind::Player {
                text::explorer::INDEXING_THE_PLAYERS_GAMES_THIS_CAN
            } else {
                text::explorer::LOADING_POSITION_LOOKUP
            })
        } else {
            None
        };
        let result = self.result.clone();
        let body = result.map(|result| self.render_result(&result, cx, &palette));
        v_flex()
            .relative()
            .w_full()
            .gap(space::S)
            .child(self.area.probe(cx))
            .child(head)
            .when(prefs.kind == PositionLookupKind::Player, |explorer| {
                explorer.child(self.render_player(&prefs, cx, &palette))
            })
            .when(prefs.kind == PositionLookupKind::Database, |explorer| {
                explorer.child(self.render_database(&prefs, cx, &palette))
            })
            .when(
                self.show_filters && prefs.kind != PositionLookupKind::Tablebase,
                |explorer| explorer.child(self.render_filters(&prefs, cx, &palette)),
            )
            .when(self.layout == Layout::List, |explorer| {
                explorer.child(self.render_lookup_bar(&prefs, needs_player || needs_database, cx))
            })
            .when(needs_player, |explorer| {
                explorer.child(widgets::hint(
                    text::explorer::ENTER_A_LICHESS_USERNAME_TO_SEE,
                    &palette,
                ))
            })
            .children(status.map(|status| widgets::loading(status, &palette)))
            .children(
                self.failure
                    .as_ref()
                    .map(|failure| self.render_failure(failure, cx, &palette)),
            )
            .children(body)
    }
}
