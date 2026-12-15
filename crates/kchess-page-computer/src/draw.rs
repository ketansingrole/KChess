use super::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

impl ComputerPage {
    fn switch_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = event.keystroke.key.as_str() == "s"
            && !event.keystroke.modifiers.modified()
            && crate::board::page_has_keys(&self.focus, window, cx);
        if keys && self.actions(cx).contains(&Action::SwitchSides) {
            self.act(Action::SwitchSides, window, cx);
            cx.stop_propagation();
        }
    }

    fn opening(&self) -> Option<(SharedString, SharedString)> {
        let opening = crate::game::opening_at(self.game().setup(), &self.moves(), self.ply())?;
        Some((opening.eco.into(), opening.name.into()))
    }

    pub(super) fn clock_text(&self, color: Color) -> Option<SharedString> {
        if !self.game().timed() {
            return None;
        }
        let remaining = self.game().remaining(color, self.host().now);
        Some(format_clock(remaining).into())
    }

    fn render_banner(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.engine == Engine::Missing {
            return self.render_missing_engine(cx);
        }
        use kchess_ui_board::live_game::{Pause, check_again_button};
        let pause = kchess_ui_board::live_game::handle(cx).read(cx).pause();
        if pause == Some(Pause::Unverified) && !self.game().over() {
            return widgets::StatusBanner::new(
                Tone::Alert,
                icon("triangle-alert"),
                Pause::Unverified.text().into(),
            )
            .extra(check_again_button("assistance-check-again").into_any_element())
            .into_any_element();
        }
        if let Some(result) = self.game().result() {
            let (tone, glyph) = match result.kind {
                computer::Kind::Win => (Tone::Win, icon("trophy")),
                computer::Kind::Loss => (Tone::Loss, icon("flag")),
                computer::Kind::Draw => (Tone::Plain, icon("handshake")),
            };
            return widgets::StatusBanner::new(tone, glyph, text::said(&result.title).into())
                .announce()
                .enter()
                .detail(SharedString::from(text::said(&result.detail)))
                .when_some(
                    self.can_review().then(|| {
                        Button::new("review-game")
                            .outline()
                            .small()
                            .label(text::computer::REVIEW_GAME)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.review_game(window, cx)),
                            )
                            .into_any_element()
                    }),
                    |banner, value| banner.extra(value),
                )
                .into_any_element();
        }
        if self.ply() != self.moves().len() {
            return widgets::StatusBanner::reviewing(cx.listener(|this, _, _, cx| {
                let last = this.moves().len();
                this.show_ply(last, cx)
            }))
            .into_any_element();
        }
        if self.thinking() {
            let thinking = match self.opponent() {
                Opponent::Engine => text::computer::STOCKFISH_IS_THINKING.text(),
                Opponent::Player(sparring) => text::computer::is_thinking(&sparring.player).into(),
                Opponent::People(band) => text::computer::are_thinking(human::name(band)).into(),
            };
            return widgets::StatusBanner::turn(thinking).into_any_element();
        }
        let position = self.position_at(self.ply());
        let turn = position
            .as_ref()
            .map_or(Color::White, shakmaty::Position::turn);
        let check = position.as_ref().is_some_and(shakmaty::Position::is_check);
        widgets::StatusBanner::turn(if turn == self.user_color() {
            text::YOUR_MOVE.into()
        } else {
            match self.opponent() {
                Opponent::Engine => text::computer::STOCKFISHS_MOVE.text(),
                Opponent::Player(sparring) => text::computer::s_move(&sparring.player).into(),
                Opponent::People(_) => text::computer::THEIR_MOVE.text(),
            }
        })
        .when(check, |banner| banner.detail(text::computer::CHECK.into()))
        .into_any_element()
    }

    fn render_missing_engine(&self, cx: &Context<Self>) -> AnyElement {
        let checking = self.engine == Engine::Checking;
        let check = Button::new("check-engine")
            .link()
            .small()
            .icon(icon("rotate-cw"))
            .label(text::computer::CHECK_AGAIN)
            .loading(checking)
            .on_click(cx.listener(|this, _, _, cx| this.check_engine(cx)))
            .into_any_element();
        if self.setup_variant().standard_rules() {
            return kchess_ui_nav::engine_setup::banner(
                "engine-setup",
                text::computer::TO_PLAY.as_str(),
                Some(check),
            )
            .into_any_element();
        }
        widgets::StatusBanner::new(
            Tone::Alert,
            icon("triangle-alert"),
            text::computer::FAIRY_STOCKFISH_NOT_FOUND.into(),
        )
        .extra(h_flex().gap(space::M).child(check).into_any_element())
        .into_any_element()
    }

    fn render_opponent_identity(&self, turn: Color, fen: &str, palette: &Palette, cx: &App) -> Div {
        let user = self.user_color();
        let live = self.game().result().is_none();
        let untimed = !self.game().timed();
        let piece_set = crate::settings::frontend(cx).piece_set.clone();
        h_flex()
            .min_w_0()
            .gap(space::S)
            .child(widgets::avatar(
                icon("cpu"),
                side_of(!user),
                live && turn != user && untimed,
                palette,
            ))
            .child(widgets::spoken(self.opponent_name()))
            .children(self.out_of_their_games().map(|out| {
                div()
                    .flex_none()
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .font_weight(FontWeight::NORMAL)
                    .child(if out {
                        text::computer::OUT_OF_THEIR_GAMES.text()
                    } else {
                        text::computer::THEIR_OPENINGS.text()
                    })
            }))
            .when(self.opponent().people().is_none(), |line| {
                line.child(
                    h_flex()
                        .w(px(236.))
                        .min_w_0()
                        .pad_start(space::S)
                        .gap(space::XS)
                        .rounded(radii::BOX)
                        .bg(palette.elevated)
                        .text_color(palette.highlighted)
                        .font_weight(FontWeight::NORMAL)
                        .child(
                            icon("gauge")
                                .size(icon_size::SMALL)
                                .text_color(palette.text_muted),
                        )
                        .child(
                            div().flex_1().min_w_0().child(
                                Select::new(&self.level)
                                    .small()
                                    .appearance(false)
                                    .menu_width(px(260.))
                                    .accessibility_label(text::computer::DIFFICULTY),
                            ),
                        ),
                )
            })
            .children(widgets::material(
                fen,
                user != Color::White,
                &piece_set,
                palette,
            ))
    }

    fn render_panel_head(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        let clock_label = self
            .game()
            .clock()
            .map(|clock| widgets::time_control(clock.minutes, clock.increment));
        let zen = crate::settings::frontend(cx).zen_mode;
        let setup_label = crate::game::setup_label(self.game().setup());
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .text_size(font::SMALL)
            .text_color(palette.text_muted)
            .children(setup_label.map(|label| div().font_weight(FontWeight::MEDIUM).child(label)))
            .children(clock_label)
            .child(div().flex_1())
            .child(
                Button::new("game-options")
                    .ghost()
                    .small()
                    .icon(icon("settings-2"))
                    .label(text::computer::GAME_OPTIONS)
                    .on_click(cx.listener(|this, _, window, cx| this.open_options(window, cx))),
            )
            .when(!zen, |row| {
                row.child(crate::export::export_menu(
                    "computer-export",
                    &self.exporter,
                    self.game_export(),
                    Anchor::TopRight,
                    true,
                    cx,
                ))
            })
            .child(widgets::view_toggles(cx))
    }

    fn render_game_actions(&self, narrow: bool, palette: &Palette, cx: &Context<Self>) -> Div {
        let in_progress = self.in_progress();
        let result = self.game().result();
        div()
            .pt(space::M)
            .border_t_1()
            .border_color(palette.border)
            .child(widgets::panel_actions(
                narrow,
                [
                    Some(
                        Button::new("takeback")
                            .outline()
                            .w_full()
                            .icon(icon("undo-2"))
                            .label(text::computer::TAKE_BACK)
                            .disabled(!self.can_takeback())
                            .on_click(cx.listener(|this, _, _, cx| this.takeback(cx))),
                    ),
                    in_progress.then(|| {
                        Button::new("resign")
                            .outline()
                            .w_full()
                            .icon(icon("flag"))
                            .label(text::computer::RESIGN)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.ask(Question::Resign, window, cx)
                            }))
                    }),
                    Some(
                        Button::new("new-game")
                            .when(result.is_some(), |button| button.primary())
                            .when(result.is_none(), |button| button.outline())
                            .w_full()
                            .icon(icon("plus"))
                            .label(text::computer::NEW_GAME)
                            .tooltip_with_action(
                                text::computer::NEW_GAME,
                                &kchess_ui_nav::page::New,
                                None,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.ask(Question::NewGame, window, cx)
                            })),
                    ),
                ]
                .into_iter()
                .flatten()
                .map(|button| button.into_any_element().into()),
            ))
    }

    pub(crate) fn clock_lit(&self, color: Color) -> bool {
        self.game().result().is_none() && self.game().timed() && self.game().board().turn() == color
    }

    fn render_board_column(
        &self,
        board_size: Pixels,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let user = self.user_color();
        let position = self.position_at(self.ply());
        let turn = position
            .as_ref()
            .map_or(Color::White, shakmaty::Position::turn);
        let live = self.game().result().is_none();
        let interactive = self.interactive();
        let fen = position
            .as_ref()
            .map(kchess_domain::rules::make_fen)
            .unwrap_or_default();
        let piece_set = crate::settings::frontend(cx).piece_set.clone();
        let untimed = !self.game().timed();
        let computer_line = widgets::player_line(
            self.render_opponent_identity(turn, &fen, palette, cx),
            None,
            self.clock_text(!user).map(|text| {
                widgets::clock(!user, text, self.clock_lit(!user), palette).into_any_element()
            }),
        );
        let entry = widgets::move_entry(&self.moves.input, interactive, palette);
        let (voice, voice_line) = kchess_ui_board::voice::moves::board_bar(
            &self.voice,
            cx.entity().downgrade(),
            kchess_ui_board::voice::moves::Access {
                write: |this: &mut Self| &mut this.voice,
                play: |this: &mut Self, uci, _, cx| this.play(uci, cx),
            },
            kchess_ui_board::voice::moves::BoardBar {
                id: "computer-voice",
                hint: text::computer::SAY_E_FOUR_KNIGHT_F_THREE.as_str(),
                active: self.voice_taking(),
                listening: self.voice_listening(),
                grammar: kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Game)
                    .to_vec(),
            },
            cx,
        );
        let you_line = widgets::player_line(
            h_flex()
                .gap(space::S)
                .child(widgets::avatar(
                    icon("user"),
                    side_of(user),
                    live && turn == user && untimed,
                    palette,
                ))
                .child(widgets::spoken(text::computer::YOU))
                .children(widgets::material(
                    &fen,
                    user == Color::White,
                    &piece_set,
                    palette,
                )),
            Some(widgets::move_row(entry, voice)),
            self.clock_text(user).map(|text| {
                widgets::clock(user, text, self.clock_lit(user), palette).into_any_element()
            }),
        );
        let (top, bottom) = if self.flipped {
            (you_line, computer_line)
        } else {
            (computer_line, you_line)
        };
        v_flex()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(top)
            .child(surface::wheel(
                div().child(crate::board::resizable(&self.board)),
                cx,
            ))
            .child(bottom)
            .children(voice_line)
            .children(self.moves.message(palette))
    }
}

impl Render for ComputerPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let board_size = self.layout.board_size(window, cx);
        let max_width = if crate::settings::frontend(cx).zen_mode {
            PANEL_ZEN
        } else {
            PANEL_MAX
        };
        let narrow = widgets::is_narrow(self.layout.panel_width(board_size, max_width, window));
        let user = self.user_color();
        let sans = self.sans();
        let moves = self.moves();
        let ply = self.ply();
        let first = view::first_move(self.game().setup());
        let board_column = self.render_board_column(board_size, &palette, cx);

        let page = cx.entity().downgrade();
        let select = move |ply: usize, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| page.show_ply(ply, cx)).ok();
        };
        let other = if user == Color::White {
            "black"
        } else {
            "white"
        };
        let flip_page = cx.entity().downgrade();
        let flip: widgets::ClickHandler = Box::new(move |_, window, cx| {
            flip_page
                .update(cx, |page, cx| page.ask(Question::SwitchSides, window, cx))
                .ok();
        });
        let frontend = crate::settings::frontend(cx);
        let show_opening = frontend.show_opening_name && self.setup_variant() == Variant::Standard;
        let opening = show_opening.then(|| self.opening()).flatten();
        let panel = widgets::side_panel(&palette)
            .relative()
            .h(self.layout.panel_height(board_size))
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(max_width)
            .child(self.render_panel_head(&palette, cx))
            .child(self.render_banner(cx))
            .children(self.errors(cx).into_iter().map(|error| {
                div()
                    .text_size(font::SMALL)
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(self.session.stalled(), |panel| {
                panel.child(
                    h_flex().child(
                        widgets::try_again_beside("try-again")
                            .on_click(cx.listener(|this, _, _, cx| this.try_again(cx))),
                    ),
                )
            })
            .child(widgets::section_title(
                text::computer::MOVES.as_str(),
                opening.map(|(eco, name)| format!("{eco} {name}")),
                &palette,
            ))
            .child(
                div().flex_1().min_h(px(120.)).child(
                    widgets::moves_list(
                        "computer-moves",
                        widgets::MoveSheet {
                            sans: &sans,
                            shown: ply,
                            first,
                        },
                        text::computer::NO_MOVES_YET.into(),
                        select.clone(),
                        crate::notation::figurine(cx),
                        &palette,
                    )
                    .game(self.game().setup(), &moves, self.orientation()),
                ),
            )
            .child(widgets::move_controls(
                ply,
                moves.len(),
                select,
                widgets::TurnButton::Named(text::computer::switch_sides_play_2(other).into(), flip),
            ))
            .child(self.render_game_actions(narrow, &palette, cx));

        let page = self
            .layout
            .render("computer-page", board_column, panel, window, cx)
            .on_action(
                cx.listener(|this, _: &Undo, window, cx| this.act(Action::TakeBack, window, cx)),
            )
            .on_action(cx.listener(|this, _: &Redo, window, cx| this.act(Action::Redo, window, cx)))
            .on_key_down(cx.listener(Self::switch_key));
        surface::keys(page, &self.focus, cx)
    }
}

impl ComputerPage {
    fn errors(&self, cx: &App) -> Vec<SharedString> {
        self.error
            .as_ref()
            .map(|error| SharedString::from(text::said(error)))
            .into_iter()
            .chain(self.saver.problems(cx))
            .collect()
    }
}

fn side_of(color: Color) -> Side {
    if color == Color::White {
        Side::White
    } else {
        Side::Black
    }
}
