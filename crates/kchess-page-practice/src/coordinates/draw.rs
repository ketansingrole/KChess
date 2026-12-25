use super::*;

impl Coordinates {
    pub(super) fn render_prompt(&self, board_size: Pixels) -> impl IntoElement + use<> {
        v_flex()
            .id("coordinates-target")
            .test_support()
            .aria_label(self.target.clone())
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .line_height(relative(1.))
            .child(shadowed(
                self.target.clone(),
                board_size * 0.2,
                FontWeight::MEDIUM,
                0.9,
            ))
            .child(shadowed(
                self.upcoming.clone(),
                board_size * 0.08,
                FontWeight::NORMAL,
                0.6,
            ))
    }

    pub(super) fn render_row(
        &self,
        page: WeakEntity<Self>,
        running: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> (Div, Option<AnyElement>) {
        if self.mode == Mode::Name {
            let (voice, line) = self.voice.board_bar(
                page.clone(),
                |this: &mut Self| &mut this.voice,
                BarSpec {
                    id: "coordinates-voice",
                    hint: text::practice::SAY_E_FOUR_OR_ECHO_FOUR.as_str(),
                    active: running,
                    grammar: kchess_domain::voice::grammar(
                        kchess_domain::voice::Grammar::Coordinate,
                    )
                    .to_vec(),
                },
                cx,
            );
            let row = under_board::row(Some((&self.square_box, running)), Some(voice), palette);
            (row, line)
        } else {
            (under_board::row(None, None, palette), None)
        }
    }

    pub(super) fn mode_pills(
        &self,
        page: WeakEntity<Self>,
        running: bool,
        palette: &Palette,
    ) -> impl IntoElement {
        widgets::pills(
            "coordinates-mode",
            vec![
                Pill {
                    icon: Some(icon("mouse-pointer-click")),
                    label: text::practice::FIND_THE_SQUARE.into(),
                    badge: None,
                    disabled: running,
                },
                Pill {
                    icon: Some(icon("keyboard")),
                    label: text::practice::NAME_THE_SQUARE.into(),
                    badge: None,
                    disabled: running,
                },
            ],
            MODES
                .iter()
                .position(|mode| *mode == self.mode)
                .unwrap_or(0),
            {
                let page = page.clone();
                move |index, _, cx| {
                    page.update(cx, |this, cx| {
                        this.mode = MODES[index];
                        if this.mode != Mode::Name && this.voice.enabled {
                            this.voice.toggle(false, Vec::new(), false, cx);
                        }
                        this.voice.stop_waiting_to_start();
                        this.redraw(cx);
                    })
                    .ok();
                }
            },
            false,
            palette,
        )
    }

    pub(super) fn side_pills(
        &self,
        page: WeakEntity<Self>,
        running: bool,
        palette: &Palette,
    ) -> impl IntoElement {
        let sides = [ColorChoice::White, ColorChoice::Black, ColorChoice::Random];
        widgets::pills(
            "coordinates-side",
            [text::SIDE_WHITE, text::SIDE_BLACK, text::practice::RANDOM]
                .into_iter()
                .map(|label| Pill {
                    icon: None,
                    label: label.into(),
                    badge: None,
                    disabled: running,
                })
                .collect(),
            sides
                .iter()
                .position(|side| *side == self.side)
                .unwrap_or(0),
            {
                let page = page.clone();
                move |index, _, cx| {
                    page.update(cx, |this, cx| {
                        this.side = sides[index];
                        this.redraw(cx);
                    })
                    .ok();
                }
            },
            false,
            palette,
        )
    }

    pub(super) fn render_drill(&self, palette: &Palette, cx: &Context<Self>) -> Div {
        let mut drill = v_flex().gap(space::M);
        drill = drill.child(run::hud(
            &self.run,
            f64::from(self.tally.score),
            "correct",
            palette,
        ));
        if self.mode == Mode::Name {
            let pending = self.pending_file.clone();
            drill = drill.child(
                v_flex()
                    .gap(space::S)
                    .child(h_flex().gap(space::XS).children(FILES.iter().map(|file| {
                        let chosen = pending.as_deref() == Some(*file);
                        Button::new(SharedString::from(format!("answer-{file}")))
                            .small()
                            .flex_1()
                            .when(chosen, |button| button.primary())
                            .when(!chosen, |button| button.outline())
                            .label(*file)
                            .on_click(cx.listener(move |this, _, _, cx| this.press(file, cx)))
                    })))
                    .child(h_flex().gap(space::XS).children(RANKS.iter().map(|rank| {
                        Button::new(SharedString::from(format!("answer-{rank}")))
                            .small()
                            .flex_1()
                            .outline()
                            .label(*rank)
                            .disabled(pending.is_none())
                            .on_click(cx.listener(move |this, _, _, cx| this.press(rank, cx)))
                    }))),
            );
        }
        drill = drill.child(
            Button::new("coordinates-end")
                .outline()
                .icon(icon("flag"))
                .label(text::practice::END_RUN)
                .on_click(cx.listener(|this, _, _, cx| this.finish(cx))),
        );
        drill
    }

    pub(super) fn with_board_settings<E: ParentElement + gpui_kit::prelude::FluentBuilder>(
        &self,
        panel: E,
        limited: bool,
        running: bool,
        cx: &mut Context<Self>,
    ) -> E {
        panel
            .child(Self::switch(
                "coordinates-limited",
                text::practice::PRACTICE_ONLY_SOME_FILES_RANKS.as_str(),
                (
                    |prefs| prefs.coordinates_limited,
                    ViewPreference::CoordinatesLimited,
                ),
                running,
                cx,
            ))
            .when(limited, |panel| {
                panel.child(
                    v_flex()
                        .gap(space::S)
                        .child(self.file_rank_row(
                            &FILES,
                            Self::files(cx),
                            "kchess:coordinates-files",
                            ViewPreference::CoordinatesFiles,
                            running,
                            cx,
                        ))
                        .child(self.file_rank_row(
                            &RANKS,
                            Self::ranks(cx),
                            "kchess:coordinates-ranks",
                            ViewPreference::CoordinatesRanks,
                            running,
                            cx,
                        )),
                )
            })
            .child(Self::switch(
                "coordinates-show",
                text::practice::SHOW_COORDINATES.as_str(),
                (
                    |prefs| prefs.coordinates_show,
                    ViewPreference::CoordinatesShow,
                ),
                running,
                cx,
            ))
            .child(Self::switch(
                "coordinates-on-squares",
                text::practice::COORDINATES_ON_EVERY_SQUARE.as_str(),
                (
                    |prefs| prefs.coordinates_on_squares,
                    ViewPreference::CoordinatesOnSquares,
                ),
                running,
                cx,
            ))
            .child(Self::switch(
                "coordinates-pieces",
                text::practice::SHOW_PIECES.as_str(),
                (
                    |prefs| prefs.coordinates_pieces,
                    ViewPreference::CoordinatesPieces,
                ),
                running,
                cx,
            ))
    }

    pub(super) fn with_results<E: ParentElement>(
        &self,
        mut panel: E,
        length: u32,
        cx: &Context<Self>,
    ) -> E {
        let palette = *cx.global::<Palette>();
        if self.run.stage() == Stage::Over {
            let is_best = self.run.is_best();
            let detail = if self.run_limited {
                text::practice::NOT_SAVED_SOME_FILES_RANKS_ONLY.to_string()
            } else if self.run.untimed() {
                text::practice::in_text(self.run.clock())
            } else if is_best {
                text::practice::NEW_PERSONAL_BEST.to_string()
            } else {
                let best = self.run.best_of_saved();
                text::practice::best_so_far(&best.unwrap_or(f64::from(self.tally.score)))
            };
            panel = panel.child(
                widgets::StatusBanner::new(
                    if is_best { Tone::Win } else { Tone::Plain },
                    if is_best {
                        icon("trophy")
                    } else {
                        icon("timer")
                    },
                    text::practice::correct_accuracy(self.tally.score, self.tally.accuracy())
                        .into(),
                )
                .announce()
                .detail(detail.into()),
            );
        }
        if length != 0 {
            for (color, scores, average) in self.side_scores(cx) {
                let name = if color == "white" {
                    text::SIDE_WHITE
                } else {
                    text::SIDE_BLACK
                };
                panel = panel.child(
                    v_flex()
                        .gap(space::XS)
                        .child(
                            h_flex()
                                .gap(space::XS)
                                .text_size(font::LARGE)
                                .child(text::practice::average_as(name))
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(format!("{average}")),
                                ),
                        )
                        .when(scores.len() > 1, |row| {
                            row.child(run::sparkline(scores, &palette))
                        }),
                );
            }
        }
        if self.run.stage() != Stage::Over && length != 0 {
            let best = self.run.best(&self.record_variant(cx));
            panel = panel.child(widgets::caption(
                text::practice::best(
                    match self.mode {
                        Mode::Find => "find",
                        Mode::Name if self.spoken() => "voice",
                        Mode::Name => "name",
                    },
                    run::length_label(length),
                    best.map_or_else(|| "—".to_string(), |best| best.to_string()),
                ),
                &palette,
            ));
        }
        panel = panel.child(
            Button::new("coordinates-start")
                .primary()
                .large()
                .w_full()
                .icon(icon("play"))
                .label(if self.run.stage() == Stage::Over {
                    text::practice::PLAY_AGAIN
                } else {
                    text::practice::START
                })
                .loading(self.voice.waiting_to_start())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.square_box.clear(window, cx);
                    this.start(cx)
                })),
        );
        panel
    }
}
