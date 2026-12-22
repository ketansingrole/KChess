use super::*;

impl GuessMoves {
    pub(super) fn side_pills(
        &self,
        id: &'static str,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        widgets::pills(
            id,
            [text::SIDE_WHITE, text::SIDE_BLACK]
                .into_iter()
                .map(|label| Pill {
                    icon: None,
                    label: label.into(),
                    badge: None,
                    disabled: false,
                })
                .collect(),
            usize::from(self.side == Color::Black),
            move |index, _, cx| {
                page.update(cx, |this, cx| {
                    let side = if index == 1 {
                        Color::Black
                    } else {
                        Color::White
                    };
                    if side != this.side {
                        this.set_side(side, cx);
                        if this.game.is_some() {
                            this.restart(cx);
                        }
                        cx.notify();
                    }
                })
                .ok();
            },
            false,
            palette,
        )
        .into_any_element()
    }

    pub(super) fn render_home(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let empty = self.pgn.read(cx).value().trim().is_empty();
        let card = widgets::card(palette)
            .child(widgets::heading(text::practice::YOUR_OWN_GAME, palette))
            .child(
                v_flex()
                    .mt(space::M)
                    .gap(space::M)
                    .max_w(px(560.))
                    .child(run::field(
                        text::practice::GAME.as_str(),
                        Textarea::new(&self.pgn).aria_label(text::practice::GAME_PGN),
                        palette,
                    ))
                    .child(run::field(
                        text::practice::YOU_GUESS.as_str(),
                        self.side_pills("guess-side", cx, palette),
                        palette,
                    ))
                    .children(self.error.as_ref().map(|error| {
                        let error = SharedString::from(text::said(error));
                        div()
                            .id("guess-error")
                            .test_support()
                            .aria_label(error.clone())
                            .relative()
                            .text_size(font::LARGE)
                            .text_color(palette.error)
                            .child(widgets::live_region("guess-error-spoken", error.clone()))
                            .child(error)
                    }))
                    .child(
                        h_flex()
                            .gap(space::S)
                            .child(
                                Button::new("guess-start")
                                    .primary()
                                    .label(text::practice::START)
                                    .disabled(empty)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.start_from_field(cx)),
                                    ),
                            )
                            .child(
                                Button::new("guess-file")
                                    .ghost()
                                    .icon(icon("folder-open"))
                                    .label(text::practice::OPEN_FILE)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.choose_file(window, cx)
                                    })),
                            ),
                    ),
            );
        div()
            .id("guess-home")
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .px(side_padding(window))
                    .pt(kchess_ui_nav::play_layout::PAGE_TOP)
                    .pb(kchess_ui_nav::play_layout::PAGE_BOTTOM)
                    .gap(space::L)
                    .child(self.finder.clone())
                    .child(card)
                    .child(super::super::guess_find::famous_games(
                        {
                            let page = cx.entity().downgrade();
                            move |pgn, side, _, cx| {
                                page.update(cx, |page, cx| page.load(pgn, Some(side), cx))
                                    .ok();
                            }
                        },
                        palette,
                    )),
            )
            .into_any_element()
    }

    pub(super) fn summary_banner(&self) -> widgets::StatusBanner {
        let judged: Vec<Judged> = self.guesses.iter().map(|guess| guess.judged).collect();
        let summary = guess::summarize(&judged);
        widgets::StatusBanner::new(
            Tone::Win,
            icon("trophy"),
            text::said(&summary.closeness.label()).into(),
        )
        .detail(
            if summary.flawed > 0 {
                text::practice::guess_summary_flawed(
                    summary.points,
                    points_text(summary.most),
                    summary.percent,
                    summary.matched,
                    summary.guesses,
                    summary.better,
                    summary.flawed,
                )
            } else {
                text::practice::guess_summary(
                    summary.points,
                    points_text(summary.most),
                    summary.percent,
                    summary.matched,
                    summary.guesses,
                )
            }
            .into(),
        )
        .announce()
    }

    pub(super) fn banner(&self) -> Option<widgets::StatusBanner> {
        if let Some(uci) = &self.pending {
            let game = self.game.as_ref()?;
            let mut history = game.moves[..self.ply].to_vec();
            history.push(uci.clone());
            let san = view::sans(&game.setup, &history).pop()?;
            return Some(
                widgets::StatusBanner::new(Tone::Plain, icon("target"), format!("{san}…").into())
                    .busy(true),
            );
        }
        if self.finished() {
            return Some(self.summary_banner());
        }
        self.guess_banner()
    }

    pub(super) fn guess_banner(&self) -> Option<widgets::StatusBanner> {
        let last = self.guesses.last()?;
        let judged = last.judged;
        let points = points_text(judged.points);
        let verdict =
            judged
                .flaw
                .filter(|flaw| flaw.went_wrong())
                .map(|flaw| match last.best_san.as_ref() {
                    Some(best) => {
                        text::practice::by_todays_engines_best(text::said(&flaw.label()), best)
                    }
                    None => text::practice::by_todays_engines(text::said(&flaw.label())),
                });
        let played = format!(
            "{}{}",
            last.played,
            judged.flaw.map(Flaw::glyph).unwrap_or_default()
        );
        let (tone, glyph, title, detail) = match judged.grade {
            Grade::Master => (
                Tone::Win,
                icon("check"),
                format!("{played} ✓"),
                format!("{} · {points}", grade_text(judged.grade)),
            ),
            Grade::Played => (
                Tone::Plain,
                icon("info"),
                format!("{played} ✓"),
                format!("{} · {points}", verdict.unwrap_or_default()),
            ),
            Grade::Better => (
                Tone::Win,
                icon("check"),
                text::practice::played(&played),
                text::practice::your_is_better(&last.san, verdict.unwrap_or_default(), &points),
            ),
            grade => (
                if judged.points > 0 {
                    Tone::Plain
                } else {
                    Tone::Loss
                },
                icon(if judged.points > 0 { "info" } else { "x" }),
                text::practice::played(&played),
                {
                    let grade = if judged.loss.is_some() {
                        grade_text(grade)
                    } else {
                        text::practice::NOT_THE_MOVE_PLAYED
                    };
                    match verdict {
                        Some(verdict) => {
                            text::practice::verdict_your_move(&verdict, &last.san, grade, &points)
                        }
                        None => text::practice::your_move(&last.san, grade, &points),
                    }
                },
            ),
        };
        Some(
            widgets::StatusBanner::new(tone, glyph, title.into())
                .detail(detail.into())
                .announce(),
        )
    }

    pub(super) fn voice_bar(
        &self,
        your_turn: bool,
        cx: &Context<Self>,
    ) -> (AnyElement, Option<AnyElement>) {
        board_bar(
            &self.voice,
            cx.entity().downgrade(),
            Access {
                write: |this: &mut Self| &mut this.voice,
                play: |this: &mut Self, uci, _, cx| this.guess(uci.to_string(), cx),
            },
            BoardBar {
                id: "guess-voice",
                hint: text::practice::SAY_E_FOUR_OR_KNIGHT_F.as_str(),
                active: your_turn,
                listening: your_turn,
                grammar: kchess_domain::voice::grammar(kchess_domain::voice::Grammar::Game)
                    .to_vec(),
            },
            cx,
        )
    }

    pub(super) fn render_moves(
        &self,
        game: &Game,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let page = cx.entity().downgrade();
        let shown = self.viewing.unwrap_or(self.ply);
        let mut sans = game.sans[..self.ply.min(game.sans.len())].to_vec();
        for guessed in &self.guesses {
            if let (Some(san), Some(flaw)) = (sans.get_mut(guessed.ply), guessed.judged.flaw) {
                san.push_str(flaw.glyph());
            }
        }
        widgets::moves_list(
            "guess-moves",
            widgets::MoveSheet {
                sans: &sans,
                shown,
                first: view::first_move(&game.setup),
            },
            text::practice::NO_MOVES_YET.into(),
            move |ply, _, cx| {
                page.update(cx, |this, cx| this.view(ply, cx)).ok();
            },
            crate::notation::figurine(cx),
            palette,
        )
    }

    pub(super) fn render_game(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let Some(game) = self.game.clone() else {
            return div().into_any_element();
        };
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(widgets::MOVE_BOX_ROW, window, cx);
        let your_turn = self.your_turn();
        let finished = self.finished();
        let judged: Vec<Judged> = self.guesses.iter().map(|guess| guess.judged).collect();
        let summary = guess::summarize(&judged);
        let entry = widgets::move_entry(&self.move_box.input, your_turn, palette);
        let (voice, voice_line) = self.voice_bar(your_turn, cx);
        let board_column = v_flex()
            .id("guess-column")
            .test_support()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP)
            .child(crate::board::resizable(&self.board))
            .child(widgets::input_row(entry, voice))
            .children(voice_line)
            .children(self.move_box.message(palette));
        let moves = self.render_moves(&game, palette, cx);
        let score = text::practice::of_matched(
            points_text(summary.points),
            summary.matched,
            summary.guesses,
        );
        let panel = widgets::side_panel(palette)
            .id("guess-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(
                v_flex()
                    .child(widgets::heading(
                        match &game.year {
                            Some(year) => format!("{} – {} · {year}", game.white, game.black),
                            None => format!("{} – {}", game.white, game.black),
                        },
                        palette,
                    ))
                    .child(
                        div()
                            .id("guess-score")
                            .test_support()
                            .aria_label(score.clone())
                            .child(widgets::hint(score, palette)),
                    ),
            )
            .child(run::field(
                text::practice::YOU_GUESS.as_str(),
                self.side_pills("guess-side", cx, palette),
                palette,
            ))
            .when(
                self.engine_ready.is_some() && !self.engine_usable(cx),
                |panel| {
                    panel.child(widgets::hint(
                        text::practice::WITHOUT_THE_ENGINE_ONLY_THE_MOVE,
                        palette,
                    ))
                },
            )
            .children(self.banner())
            .child(div().flex_1().min_h_0().child(moves))
            .child(guess_actions(finished, palette, cx));
        div()
            .size_full()
            .child(self.layout.render("guess", board_column, panel, window, cx))
            .into_any_element()
    }
}

pub(super) fn guess_actions(finished: bool, palette: &Palette, cx: &Context<GuessMoves>) -> Div {
    h_flex()
        .flex_wrap()
        .gap(space::S)
        .pt(space::M)
        .border_t_1()
        .border_color(palette.border)
        .child(
            Button::new("guess-restart")
                .outline()
                .icon(icon("rotate-ccw"))
                .label(if finished {
                    text::practice::AGAIN
                } else {
                    text::practice::RESTART
                })
                .on_click(cx.listener(|this, _, _, cx| this.restart(cx))),
        )
        .child(
            Button::new("guess-another")
                .ghost()
                .label(text::practice::ANOTHER_GAME)
                .on_click(cx.listener(|this, _, _, cx| this.close(cx))),
        )
}
