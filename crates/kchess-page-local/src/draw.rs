use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

const MODE_BAR: Pixels = px(48.);
pub(super) const FACE_GAP: Pixels = px(16.);

pub(super) fn mode_tabs(mode: Mode, palette: &Palette, cx: &mut Context<LocalPage>) -> Div {
    let page = cx.entity().downgrade();
    div().h(MODE_BAR).child(widgets::header_pills(
        "local-mode",
        [
            ("users", text::local::SHARED_BOARD),
            ("timer", text::local::CHESS_CLOCK),
        ]
        .into_iter()
        .map(|(glyph, label)| widgets::Pill {
            icon: Some(icon(glyph)),
            label: label.into(),
            badge: None,
            disabled: false,
        })
        .collect(),
        usize::from(mode == Mode::Clock),
        move |index, _, cx| {
            let mode = if index == 1 { Mode::Clock } else { Mode::Board };
            crate::prefs::set(cx, crate::prefs::ViewPreference::LocalMode(Some(mode)));
            page.update(cx, |page, cx| page.after_change(cx)).ok();
        },
        palette,
    ))
}

impl Render for LocalPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        if self.mode(cx) == Mode::Clock {
            let clock = self.render_clock(&palette, window, cx);
            return surface::keys(div().size_full(), &self.focus, cx)
                .on_key_down(cx.listener(Self::clock_key))
                .child(clock)
                .into_any_element();
        }
        let board_size = self.board_size(window, cx);
        let moves = self.moves();
        let shown = self.shown_ply();
        let live = self.game().result().is_none();
        let orientation = self.orientation(cx);
        let display = view::position_at(self.setup(), &moves, shown);
        let display_turn = view::turn(display.as_ref());
        let frontend = crate::settings::frontend(cx).clone();
        let fen = display
            .as_ref()
            .map(kchess_domain::rules::make_fen)
            .unwrap_or_default();
        let (timed, paused) = (self.game().timed(), self.game().paused());
        let running = faces_active(live && timed && !paused, self.turn());
        // gpui-lints: allow(assign_in_render) a tick redraws only the clock faces, which read this
        self.faces_active = running;
        let mut pockets = [
            crate::board::pocket(&self.board, Color::White, cx),
            crate::board::pocket(&self.board, Color::Black, cx),
        ];
        let mut line =
            |color: Color, middle: Option<AnyElement>| {
                let name = if color == Color::White {
                    text::SIDE_WHITE
                } else {
                    text::SIDE_BLACK
                };
                let active = live && display_turn == color;
                widgets::player_line(
                    h_flex()
                        .gap(space::S)
                        .child(widgets::avatar(
                            icon("user"),
                            if color == Color::White {
                                PieceSide::White
                            } else {
                                PieceSide::Black
                            },
                            active,
                            &palette,
                        ))
                        .child(name)
                        .children(pockets[usize::from(color == Color::Black)].take().or_else(
                            || {
                                widgets::material(
                                    &fen,
                                    color == Color::White,
                                    &frontend.piece_set,
                                    &palette,
                                )
                            },
                        )),
                    middle,
                    timed.then(|| self.faces[face(color)].clone().into_any_element()),
                )
            };
        let interactive = self.interactive();
        let entry = widgets::move_entry(&self.moves.input, interactive, &palette);
        let (voice, voice_line) = self.voice_bar(cx);
        let board_column = v_flex()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(line(!orientation, None))
            .child(crate::board::resizable(&self.board))
            .child(line(orientation, Some(widgets::move_row(entry, voice))))
            .children(voice_line)
            .children(self.moves.message(&palette))
            .children(self.saver.problems(cx).into_iter().map(|error| {
                div()
                    .text_size(font::SMALL)
                    .text_color(palette.error)
                    .child(error)
            }));
        let board_column = surface::wheel(board_column, cx);

        let panel = self.board_panel(board_size, frontend.zen_mode, window, cx);
        let tabs = mode_tabs(Mode::Board, &palette, cx).into_any_element();
        let page = self
            .layout
            .render_under(
                "local-page",
                tabs,
                board_column,
                Some(panel.into_any_element()),
                window,
                cx,
            )
            .on_action(
                cx.listener(|this, _: &Undo, window, cx| this.act(Action::TakeBack, window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &Redo, window, cx| this.act(Action::Redo, window, cx)),
            );
        surface::keys(page, &self.focus, cx).into_any_element()
    }
}

impl LocalPage {
    fn voice_bar(&self, cx: &mut Context<Self>) -> (AnyElement, Option<AnyElement>) {
        crate::voice::moves::board_bar(
            &self.voice,
            cx.entity().downgrade(),
            crate::voice::moves::Access {
                write: |this: &mut Self| &mut this.voice,
                play: |this: &mut Self, uci, _, cx| this.play(uci, cx),
            },
            crate::voice::moves::BoardBar {
                id: "local-voice",
                hint: text::local::EITHER_PLAYER_CAN_SAY_E_FOUR.as_str(),
                active: self.voice_taking(),
                listening: self.voice_taking(),
                grammar: kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Move)
                    .to_vec(),
            },
            cx,
        )
    }

    fn board_panel(
        &mut self,
        board_size: Pixels,
        zen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.layout.is_stacked() {
            self.render_panel(window, cx)
        } else {
            let max_width = if zen { PANEL_ZEN } else { PANEL_MAX };
            self.panel
                .clone()
                .cached(panel_style(
                    self.layout.panel_height_px(board_size),
                    max_width,
                ))
                .into_any_element()
        }
    }
}

impl LocalPage {
    pub(super) fn board_size(&self, window: &Window, cx: &App) -> Pixels {
        self.layout.board_size_in(px(0.), MODE_BAR, window, cx)
    }

    fn status_banner(&self, check: bool, cx: &Context<Self>) -> Option<widgets::StatusBanner> {
        let (timed, paused) = (self.game().timed(), self.game().paused());
        match &self.game().result() {
            Some(result) => {
                let winner = result.winner;
                Some(
                    widgets::StatusBanner::new(
                        if winner.is_some() {
                            Tone::Win
                        } else {
                            Tone::Plain
                        },
                        if winner.is_some() {
                            icon("trophy")
                        } else {
                            icon("handshake")
                        },
                        SharedString::new_static(result_title(winner)),
                    )
                    .announce()
                    .enter()
                    .detail(SharedString::from(text::said(&result.reason))),
                )
            }
            None if !self.at_live() => Some(widgets::StatusBanner::reviewing(cx.listener(
                |this, _, _, cx| {
                    let last = this.moves().len();
                    this.show_ply(last, cx)
                },
            ))),
            None => turn_detail(timed && paused && !self.moves().is_empty(), check).map(|detail| {
                widgets::StatusBanner::turn(
                    if self.turn() == Color::White {
                        text::local::WHITE_TO_MOVE
                    } else {
                        text::local::BLACK_TO_MOVE
                    }
                    .into(),
                )
                .detail(SharedString::new_static(detail))
            }),
        }
    }

    fn render_actions(&self, narrow: bool, cx: &Context<Self>) -> Div {
        let palette = *cx.global::<Palette>();
        let moves = self.moves();
        let over = self.game().over();
        let (timed, paused) = (self.game().timed(), self.game().paused());
        let in_progress = !over && !moves.is_empty();
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .pt(space::M)
            .border_t_1()
            .border_color(palette.border)
            .child(
                Button::new("local-takeback")
                    .outline()
                    .flex_1()
                    .when(narrow, |button| button.min_w(relative(0.45)))
                    .icon(icon("undo-2"))
                    .label(text::local::TAKE_BACK)
                    .disabled(moves.is_empty() || self.timed_out())
                    .on_click(cx.listener(|this, _, _, cx| this.takeback(cx))),
            )
            .when(timed && !over, |row| {
                row.child(
                    Button::new("local-pause")
                        .outline()
                        .flex_1()
                        .when(narrow, |button| button.min_w(relative(0.45)))
                        .icon(if paused { icon("play") } else { icon("pause") })
                        .label(if paused {
                            text::local::RESUME
                        } else {
                            text::local::PAUSE
                        })
                        .disabled(moves.is_empty())
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_pause(cx))),
                )
            })
            .when(in_progress, |row| {
                row.child(
                    Button::new("local-draw")
                        .outline()
                        .flex_1()
                        .when(narrow, |button| button.min_w(relative(0.45)))
                        .icon(icon("handshake"))
                        .label(text::local::DRAW)
                        .on_click(cx.listener(|this, _, _, cx| this.agree_draw(cx))),
                )
                .child(
                    Button::new("local-resign")
                        .outline()
                        .danger()
                        .flex_1()
                        .when(narrow, |button| button.min_w(relative(0.45)))
                        .icon(icon("flag"))
                        .label(text::local::RESIGN)
                        .on_click(cx.listener(|this, _, window, cx| this.ask_resign(window, cx))),
                )
            })
            .child(
                Button::new("local-new")
                    .primary()
                    .flex_1()
                    .when(narrow, |button| button.min_w(relative(0.45)))
                    .icon(icon("plus"))
                    .label(text::local::NEW_GAME)
                    .tooltip_with_action(text::local::NEW_GAME, &kchess_ui_nav::page::New, None)
                    .on_click(cx.listener(|this, _, window, cx| this.open_new_game(window, cx))),
            )
    }

    fn render_panel_head(&self, cx: &Context<Self>) -> Div {
        let palette = *cx.global::<Palette>();
        let auto_flip = self.auto_flip(cx);
        h_flex()
            .gap(space::S)
            .flex_wrap()
            .text_size(font::SMALL)
            .text_color(palette.text_muted)
            .children(
                crate::game::setup_label(self.setup())
                    .map(|label| div().font_weight(FontWeight::MEDIUM).child(label)),
            )
            .children(self.game().clock().map(clock_label))
            .child(div().flex_1())
            .child({
                let page = cx.entity().downgrade();
                widgets::labelled_switch(
                    "auto-flip",
                    text::local::FLIP_AFTER_EACH_MOVE,
                    auto_flip,
                    false,
                    move |on, _, cx| {
                        page.update(cx, |this, cx| this.set_auto_flip(*on, cx)).ok();
                    },
                )
                .text_size(font::SMALL)
            })
            .child(widgets::view_toggles(cx))
    }

    fn render_panel_actions(&self, narrow: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let moves = self.moves();
        widgets::panel_actions(
            narrow,
            [
                Button::new("copy-pgn")
                    .ghost()
                    .small()
                    .w_full()
                    .icon(icon("copy"))
                    .label(text::local::COPY_PGN)
                    .disabled(moves.is_empty())
                    .on_click(cx.listener(|this, _, window, cx| this.copy_pgn(window, cx)))
                    .into_any_element()
                    .into(),
                crate::export::export_menu(
                    "local-export",
                    &self.exporter,
                    self.played_game(cx),
                    Anchor::BottomCenter,
                    false,
                    cx,
                )
                .into_any_element()
                .into(),
            ]
            .into_iter()
            .chain([Button::new("local-analyse")
                .ghost()
                .small()
                .w_full()
                .icon(icon("microscope"))
                .label(text::local::ANALYSE)
                .disabled(moves.is_empty())
                .on_click(cx.listener(|this, _, window, cx| this.analyse(window, cx)))
                .into_any_element()
                .into()]),
        )
    }

    pub(super) fn render_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let board_size = self.board_size(window, cx);
        let max_width = if crate::settings::frontend(cx).zen_mode {
            PANEL_ZEN
        } else {
            PANEL_MAX
        };
        let narrow = widgets::is_narrow(self.layout.panel_width(board_size, max_width, window));
        let moves = self.moves();
        let sans = self.game().board().sans();
        let shown = self.shown_ply();
        let display = view::board_position_at(self.game().board(), shown);
        let frontend = crate::settings::frontend(cx).clone();
        let timed = self.game().timed();
        let banner = self.status_banner(
            display.as_ref().is_some_and(shakmaty::Position::is_check),
            cx,
        );
        let opening = (frontend.show_opening_name && self.setup().variant == Variant::Standard)
            .then(|| {
                let opening = crate::game::opening_at(self.setup(), &moves, shown)?;
                Some((opening.eco, opening.name))
            });
        let page = cx.entity().downgrade();
        let select = move |ply: usize, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| page.show_ply(ply, cx)).ok();
        };
        let flip_page = cx.entity().downgrade();
        let flip: widgets::ClickHandler = Box::new(move |_, _, cx| {
            flip_page.update(cx, |page, cx| page.flip(cx)).ok();
        });
        widgets::side_panel(&palette)
            .relative()
            .h(self.layout.panel_height(board_size))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(max_width)
            .child(self.render_panel_head(cx))
            .child(match banner {
                Some(banner) => banner.into_any_element(),
                None => div().h(px(24.)).flex_none().into_any_element(),
            })
            .child(widgets::section_title(
                text::local::MOVES.as_str(),
                opening.flatten().map(|(eco, name)| format!("{eco} {name}")),
                &palette,
            ))
            .child(
                div().flex_1().min_h(px(120.)).child(
                    widgets::moves_list(
                        "local-moves",
                        widgets::MoveSheet {
                            sans,
                            shown,
                            first: view::first_move(self.setup()),
                        },
                        if !timed {
                            text::local::NO_MOVES_YET.into()
                        } else {
                            text::local::THE_FIRST_MOVE_STARTS_THE_CLOCK.into()
                        },
                        select.clone(),
                        crate::notation::figurine(cx),
                        &palette,
                    )
                    .game(self.setup(), &moves, self.orientation(cx)),
                ),
            )
            .child(widgets::move_controls(
                shown,
                moves.len(),
                select,
                widgets::TurnButton::Flip(flip),
            ))
            .child(self.render_actions(narrow, cx))
            .when(!frontend.zen_mode, |panel| {
                panel.child(self.render_panel_actions(narrow, cx))
            })
            .into_any_element()
    }

    pub(super) fn render_clock_face(&mut self, color: Color, cx: &mut Context<Self>) -> AnyElement {
        let palette = *cx.global::<Palette>();
        let text = clock_face(self.game().remaining(color, self.now()));
        widgets::clock(color, text.into(), self.faces_active[face(color)], &palette)
            .into_any_element()
    }
}

fn faces_active(running: bool, turn: Color) -> [bool; 2] {
    [Color::White, Color::Black].map(|color| running && turn == color)
}

fn clock_label(clock: LocalClock) -> String {
    let mut label = widgets::time_control(clock.white.minutes, clock.white.increment);
    if clock.black.minutes != clock.white.minutes {
        label.push_str(&text::local::black_min(widgets::clock_minutes(
            clock.black.minutes,
        )));
    }
    label
}

fn result_title(winner: Option<Color>) -> &'static str {
    match winner {
        Some(Color::White) => text::local::WHITE_WINS.as_str(),
        Some(Color::Black) => text::local::BLACK_WINS.as_str(),
        None => text::local::DRAW.as_str(),
    }
}

fn turn_detail(paused: bool, check: bool) -> Option<&'static str> {
    if paused {
        Some(text::local::CLOCK_PAUSED.as_str())
    } else if check {
        Some(text::local::CHECK.as_str())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::clock_label;
    use super::faces_active;
    use super::result_title;
    use super::turn_detail;
    use kchess_domain::games::Clock;
    use kchess_domain::games::local::LocalClock;
    use shakmaty::Color;

    fn even(minutes: f64, increment: f64) -> LocalClock {
        LocalClock::even(Clock { minutes, increment })
    }

    #[test]
    fn only_the_side_to_moves_clock_runs_while_the_clocks_run() {
        assert_eq!(faces_active(true, Color::White), [true, false]);
        assert_eq!(faces_active(true, Color::Black), [false, true]);
        assert_eq!(faces_active(false, Color::Black), [false, false]);
    }

    #[test]
    fn the_clock_label_names_the_time_control() {
        assert_eq!(clock_label(even(5., 3.)), "5+3");
        assert_eq!(clock_label(even(0.5, 0.)), "½+0");
    }

    #[test]
    fn the_clock_label_names_blacks_minutes_when_they_give_odds() {
        let clock = LocalClock {
            black: Clock {
                minutes: 3.,
                increment: 2.,
            },
            ..even(10., 2.)
        };
        assert_eq!(clock_label(clock), "10+2 (Black 3 min)");
    }

    #[test]
    fn the_result_names_the_winner_or_a_draw() {
        assert_eq!(result_title(Some(Color::White)), "White wins");
        assert_eq!(result_title(Some(Color::Black)), "Black wins");
        assert_eq!(result_title(None), "Draw");
    }

    #[test]
    fn a_paused_clock_is_said_before_a_check() {
        assert_eq!(turn_detail(true, true), Some("Clock paused"));
        assert_eq!(turn_detail(false, true), Some("Check"));
        assert_eq!(turn_detail(false, false), None);
    }
}
