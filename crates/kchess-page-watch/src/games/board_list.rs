use super::*;

impl WatchPage {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn watch_list(
        &self,
        heading: &'static str,
        refresh: (&'static str, &'static str),
        on_refresh: fn(&mut Self, &mut Context<Self>),
        load: &Loading,
        empty: (&'static str, &'static str),
        rows: Vec<WatchRow>,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let disabled = Self::playing_own_game(cx);
        let header = h_flex()
            .justify_between()
            .px(space::S)
            .child(widgets::heading(heading, palette))
            .child(
                Button::new(refresh.0)
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("refresh-cw"))
                    .accessibility_label(refresh.1)
                    .on_click(cx.listener(move |this, _, _, cx| on_refresh(this, cx))),
            );
        let none = rows.is_empty() && !load.busy() && load.error().is_none();
        super::lists::list_card(palette)
            .child(header)
            .children(load.error().map(|error| {
                div()
                    .px(space::S)
                    .text_size(font::SMALL)
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(none, |card| {
                card.child(
                    div()
                        .id(empty.0)
                        .test_support()
                        .px(space::S)
                        .child(widgets::hint(empty.1, palette)),
                )
            })
            .child(
                v_flex()
                    .id(SharedString::from(format!("{}-list", rows_id(refresh.0))))
                    .gap(space::XXS)
                    .overflow_y_scroll()
                    .children(rows.into_iter().enumerate().map(|(index, row)| {
                        let WatchRow {
                            id,
                            shown,
                            line,
                            watch,
                        } = row;
                        let enabled = !disabled && watch.is_some();
                        h_flex()
                            .id((id, index))
                            .test_support()
                            .when(watch.is_some(), |row| {
                                row.role(Role::Button)
                                    .keyboard_focus(palette.primary)
                                    .aria_label(text::watch::watch(&shown))
                            })
                            .when(watch.is_none(), |row| {
                                row.aria_label(match &line {
                                    Some(line) => format!("{shown}, {line}"),
                                    None => shown.clone(),
                                })
                            })
                            .gap(space::M)
                            .p(space::S)
                            .rounded(radii::BOX)
                            .when(disabled && watch.is_some(), |row| {
                                row.opacity(kchess_ui::theme::fade::DISABLED)
                            })
                            .when_some(watch.filter(|_| enabled), |row, watch| {
                                row.cursor_pointer()
                                    .pressable(palette)
                                    .on_click(cx.listener(move |this, _, _, cx| match &watch {
                                        Watch::Player(name) => this.watch_player(name, cx),
                                        Watch::Game(id) => this.watch_from_list(id, cx),
                                    }))
                            })
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .child(div().text_label().truncate().child(shown))
                                    .children(line.map(|line| {
                                        div()
                                            .text_size(font::SMALL)
                                            .text_color(palette.text_muted)
                                            .truncate()
                                            .child(line)
                                    })),
                            )
                    })),
            )
    }

    pub(super) fn picked_board(
        &mut self,
        index: usize,
        id: &String,
        cell_width: Pixels,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let game = self
            .games
            .boards
            .iter()
            .find(|game| game.id == *id)
            .cloned();
        let board = self.games.board_previews.board(
            id.clone(),
            || {
                game.as_ref().and_then(preview_state).unwrap_or_else(|| {
                    BoardState::preview(
                        kchess_domain::rules::INITIAL_FEN,
                        Default::default(),
                        Color::White,
                        None,
                    )
                })
            },
            cx,
        );
        let name = |side: Color| {
            div()
                .text_size(font::SMALL)
                .truncate()
                .child(game.as_ref().map_or_else(String::new, |game| {
                    label(player_of(&game.white, &game.black, side))
                }))
                .into_any_element()
        };
        let status = game
            .as_ref()
            .map_or_else(|| text::watch::CONNECTING.into(), game_status);
        let open = id.clone();
        let removed = id.clone();
        game_card(
            ("watch-board", index).into(),
            board,
            cell_width,
            name(Color::Black),
            name(Color::White),
            h_flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .id(("watch-board-status", index))
                        .test_support()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child(status),
                )
                .child(
                    Button::new(("watch-board-remove", index))
                        .small()
                        .size(kchess_ui::widgets::ICON_TARGET)
                        .ghost()
                        .icon(icon("x"))
                        .accessibility_label(text::watch::REMOVE_BOARD)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.remove_board(&removed, cx)),
                        ),
                )
                .into_any_element(),
            game.as_ref()
                .map_or_else(
                    || text::watch::WATCH_GAME.into(),
                    |game| text::watch::watch_2(pairing(game)),
                )
                .into(),
            cx.listener(move |this, _, _, cx| this.watch_game(&open, cx)),
            palette,
        )
        .into_any_element()
    }
}

pub(super) enum Watch {
    Player(String),
    Game(String),
}

pub(super) struct WatchRow {
    pub(super) id: &'static str,
    pub(super) shown: String,
    pub(super) line: Option<String>,
    pub(super) watch: Option<Watch>,
}

pub(super) fn rows_id(refresh: &'static str) -> &'static str {
    refresh.strip_suffix("-refresh").unwrap_or(refresh)
}

pub(super) fn simul_line(simul: &Simul) -> String {
    let mut parts = Vec::new();
    if let Some(rating) = simul.host_rating {
        parts.push(rating.to_string());
    }
    if !simul.variants.is_empty() {
        parts.push(simul.variants.join(", "));
    }
    if simul.running {
        parts.push(match simul.pairings {
            1 => text::watch::N1_GAME.to_string(),
            games => text::watch::games(games),
        });
    } else {
        parts.push(match simul.applicants {
            1 => text::watch::N1_WAITING.to_string(),
            waiting => text::watch::waiting(waiting),
        });
        if let Some(at) = simul.starts_at {
            parts.push(text::watch::starts_2(crate::dates::local_format(
                at as f64,
                kchess_ui::locale::Form::DayTime,
            )));
        }
    }
    parts.join(" · ")
}
