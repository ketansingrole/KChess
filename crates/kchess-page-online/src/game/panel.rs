use super::actions::flip;
use super::connection::{Failure, connection, connection_failure};
use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

impl Steps for OnlinePage {
    fn steps(&self, cx: &App) -> Option<(usize, usize)> {
        let online = crate::state::handle(cx);
        let online = online.read(cx);
        Some((online.ply(), online.moves().len()))
    }

    fn step_to(&mut self, ply: usize, _: &mut Window, cx: &mut Context<Self>) {
        crate::state::handle(cx).update(cx, |online, cx| online.view_ply(ply, cx));
    }

    fn wheel(&mut self) -> &mut view::Wheel {
        &mut self.wheel
    }
}

impl OnlinePage {
    pub(crate) fn render_game_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let online_entity = cx.global::<OnlineHandle>().0.clone();
        let online = online_entity.read(cx);
        let model = online.model().clone();
        let board_size = self.layout.board_size(window, cx);
        let page = cx.weak_entity();
        self.game_panel(online, &model, page, cx, &palette)
            .h(self.layout.panel_height(board_size))
            .into_any_element()
    }

    fn confirm_or_cancel_pending_move(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !crate::board::page_has_keys(&self.focus, window, cx)
            || event.keystroke.modifiers.modified()
        {
            return;
        }
        if self.pending.is_some() {
            match event.keystroke.key.as_str() {
                "enter" => self.confirm_move(cx),
                "escape" => self.cancel_move(cx),
                _ => {}
            }
            if matches!(event.keystroke.key.as_str(), "enter" | "escape") {
                cx.stop_propagation();
            }
        }
    }

    pub(crate) fn game_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let board_size = self.layout.board_size(window, cx);
        let panel = if self.layout.is_stacked() {
            self.render_game_panel(window, cx)
        } else {
            self.game_panel
                .clone()
                .cached(panel_style(
                    self.layout.panel_height_px(board_size),
                    PANEL_MAX,
                ))
                .into_any_element()
        };
        let palette = *cx.global::<Palette>();
        let online_entity = cx.global::<OnlineHandle>().0.clone();
        let online = online_entity.read(cx);
        let model = online.model().clone();
        let settings = cx.global::<SettingsHandle>().0.read(cx).settings.clone();
        let setup = online.setup();
        let moves = online.moves();
        let ply = online.ply();
        let color = online.color();
        let orientation = online.orientation();
        let playing = online.phase() == Phase::Playing;
        let correspondence = online.correspondence();
        let has_clock = model.online_clock_config.is_some() || correspondence;
        let position = view::position_at(setup, &moves, ply);
        let live_turn = view::turn(view::position_at(setup, &moves, moves.len()).as_ref());
        let fen = position
            .as_ref()
            .map(kchess_domain::rules::make_fen)
            .unwrap_or_default();
        let opponent = text::said(&model.online_opponent);
        let opponent_id = model.opponent_id.clone();
        let mut pockets = [
            crate::board::pocket(&self.board, Color::White, cx),
            crate::board::pocket(&self.board, Color::Black, cx),
        ];
        let mut line =
            |side: Color| {
                let mine = side == color;
                let rating = if mine {
                    model.online_rating
                } else {
                    model.online_opponent_rating
                };
                let shown = player_name(mine, rating, &opponent, &opponent_id, &palette);
                let running = playing && live_turn == side;
                widgets::player_line(
                    h_flex()
                        .gap(space::S)
                        .child(widgets::avatar(
                            icon("user"),
                            if side == Color::White {
                                Side::White
                            } else {
                                Side::Black
                            },
                            running,
                            &palette,
                        ))
                        .child(shown)
                        .children(pockets[usize::from(side == Color::Black)].take().or_else(
                            || {
                                widgets::material(
                                    &fen,
                                    side == Color::White,
                                    &settings.frontend.piece_set,
                                    &palette,
                                )
                            },
                        )),
                    connection(online, mine, &palette),
                    has_clock.then(|| {
                        widgets::clock(
                            side,
                            online.clock_text(kchess_domain::color::name(side)).into(),
                            running,
                            &palette,
                        )
                        .into_any_element()
                    }),
                )
            };
        let board_column = v_flex()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(line(!orientation))
            .child(crate::board::resizable(&self.board))
            .child(line(orientation));
        let board_column = surface::wheel(board_column, cx);

        let page = self
            .layout
            .render("online-game", board_column, panel, window, cx);
        surface::keys(page, &self.focus, cx)
            .capture_key_down(cx.listener(Self::confirm_or_cancel_pending_move))
            .children(self.chat_dock(cx, &palette))
    }

    fn game_panel(
        &self,
        online: &OnlineState,
        model: &Model,
        page: WeakEntity<OnlinePage>,
        cx: &App,
        palette: &Palette,
    ) -> Div {
        let playing = online.phase() == Phase::Playing;
        let moves = online.moves();
        let setup = online.setup();
        let ply = online.ply();
        let sans = view::sans(setup, &moves);
        let reviewing = playing && !can_play(online);
        let variant_name =
            (!setup.variant.is_standard()).then(|| text::variant_named(setup.variant).as_str());
        let rated = model.online_game_rated;
        let status = model
            .online_status
            .as_ref()
            .map(text::said)
            .unwrap_or_default();
        let turn_line = playing.then(|| turn_line(online, model, reviewing));
        let banner = end_banner(online, &status);
        let notices = self.notices(online, model, page, palette);
        let select = move |ply: usize, _: &mut Window, cx: &mut App| {
            crate::state::handle(cx).update(cx, |online, cx| online.view_ply(ply, cx));
        };
        let flip: widgets::ClickHandler = Box::new(move |_, _, cx| flip(cx));
        let actions = self.actions(online, model, cx);
        widgets::side_panel(palette)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .child(
                h_flex()
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .font_weight(FontWeight::MEDIUM)
                    .child(format!(
                        "{}{}",
                        variant_name
                            .map(|name| format!("{name} · "))
                            .unwrap_or_default(),
                        if rated {
                            text::online::RATED
                        } else {
                            text::online::CASUAL
                        }
                    ))
                    .child(div().flex_1())
                    .child(widgets::view_toggles(cx)),
            )
            .children(banner.map(|(glyph, title, detail)| {
                widgets::StatusBanner::new(Tone::Plain, icon(glyph), title.into())
                    .announce()
                    .when(
                        online.phase() != Phase::Disconnected,
                        widgets::StatusBanner::enter,
                    )
                    .when_some(
                        (!detail.is_empty()).then(|| detail.into()),
                        |banner, value| banner.detail(value),
                    )
                    .when(online.phase() == Phase::Disconnected, |banner| {
                        banner.extra(Self::connection_actions(online).into_any_element())
                    })
            }))
            .children(turn_line)
            .children(notices)
            .child(
                div().flex_1().min_h(px(120.)).child(
                    widgets::moves_list(
                        "online-moves",
                        widgets::MoveSheet {
                            sans: &sans,
                            shown: ply,
                            first: view::first_move(setup),
                        },
                        text::online::NO_MOVES_YET.into(),
                        select,
                        crate::notation::figurine(cx),
                        palette,
                    )
                    .game(setup, &moves, online.orientation()),
                ),
            )
            .child(widgets::move_controls(
                ply,
                moves.len(),
                select,
                widgets::TurnButton::Flip(flip),
            ))
            .child(
                div()
                    .pt(space::M)
                    .border_t_1()
                    .border_color(palette.border)
                    .child(actions),
            )
    }
}

fn player_name(
    mine: bool,
    rating: Option<f64>,
    opponent: &str,
    opponent_id: &str,
    palette: &Palette,
) -> AnyElement {
    let name = match (mine, rating) {
        (true, Some(rating)) => text::online::you_2(&rating),
        (true, None) => text::online::YOU.into(),
        (false, Some(rating)) => format!("{opponent} ({rating})"),
        (false, None) => opponent.to_string(),
    };
    if !mine && !opponent_id.is_empty() {
        let link = opponent.to_string();
        div()
            .id("online-opponent-name")
            .role(Role::Link)
            .keyboard_focus(palette.primary)
            .aria_label(link.clone())
            .cursor_pointer()
            .pressable_link()
            .on_click(move |_, window, cx| {
                kchess_ui_data::player_search::open_player(&link, window, cx)
            })
            .child(name)
            .into_any_element()
    } else {
        widgets::spoken(name).into_any_element()
    }
}

fn turn_line(online: &OnlineState, model: &Model, reviewing: bool) -> widgets::StatusBanner {
    let moves = online.moves();
    let setup = online.setup();
    if reviewing {
        let last = moves.len();
        widgets::StatusBanner::reviewing(move |_, _, cx| {
            crate::state::handle(cx).update(cx, |online, cx| online.view_ply(last, cx));
        })
    } else {
        let turn = view::turn(view::position_at(setup, &moves, moves.len()).as_ref());
        widgets::StatusBanner::turn(if turn == online.color() {
            text::YOUR_MOVE.text()
        } else {
            text::online::s_move(text::said(&model.online_opponent)).into()
        })
    }
}

fn end_banner(online: &OnlineState, status: &str) -> Option<(&'static str, String, String)> {
    if online.phase() == Phase::Playing {
        None
    } else if online.phase() == Phase::Disconnected {
        let failure = connection_failure(online);
        Some((
            "triangle-alert",
            failure.title().into(),
            if matches!(failure, Failure::Interrupted | Failure::Checking) {
                text::online::clocks_are_paused_until_a_fresh(status)
            } else {
                status.to_string()
            },
        ))
    } else {
        Some((
            "flag",
            if status.is_empty() {
                text::online::GAME_OVER.into()
            } else {
                status.to_string()
            },
            String::new(),
        ))
    }
}
