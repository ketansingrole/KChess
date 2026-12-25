use super::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;

impl PuzzlesPage {
    fn render_exhausted(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let difficulty = difficulty(cx);
        let label = DIFFICULTIES
            .iter()
            .find(|(key, _)| *key == difficulty)
            .map_or(text::puzzles::NORMAL, |(_, label)| *label);
        let index = DIFFICULTIES
            .iter()
            .position(|(key, _)| *key == difficulty)
            .unwrap_or(2);
        let angle = crate::prefs::get(cx)
            .puzzle_angle
            .clone()
            .unwrap_or_else(|| "mix".into());
        let mode = Self::mode(cx);
        let mut actions: Vec<Button> = Vec::new();
        if index > 0 {
            let (key, easier) = DIFFICULTIES[index - 1];
            actions.push(
                Button::new("try-easier")
                    .icon(icon("chevrons-down"))
                    .label(text::puzzles::try_text(easier))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.choose_difficulty(key, window, cx)
                    })),
            );
        }
        if angle != "mix" {
            actions.push(
                Button::new("try-mix")
                    .icon(icon("shuffle"))
                    .label(text::puzzles::TRY_HEALTHY_MIX)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.choose_angle("mix", window, cx)),
                    ),
            );
        }
        if mode != PuzzleTrainMode::Offline {
            actions.push(
                Button::new("try-offline")
                    .icon(icon("hard-drive"))
                    .label(text::puzzles::USE_DOWNLOADED_PUZZLES)
                    .on_click(
                        cx.listener(|this, _, _, cx| {
                            this.choose_mode(PuzzleTrainMode::Offline, cx)
                        }),
                    ),
            );
        }
        let actions: Vec<Button> = actions
            .into_iter()
            .enumerate()
            .map(|(order, action)| {
                if order == 0 {
                    action.primary()
                } else {
                    action.outline()
                }
            })
            .collect();
        widgets::empty_state(
            icon("puzzle"),
            text::puzzles::no_more_puzzles_for_this_theme(label),
            text::puzzles::CHOOSE_ANOTHER_THEME_OR_DIFFICULTY_TO,
            palette,
        )
        .child(
            h_flex()
                .gap(space::S)
                .flex_wrap()
                .justify_center()
                .children(actions),
        )
        .into_any_element()
    }

    fn render_failed(&self, palette: &Palette, cx: &mut Context<Self>) -> AnyElement {
        widgets::empty_state(
            icon("triangle-alert"),
            String::from(text::puzzles::COULD_NOT_GET_A_PUZZLE),
            SharedString::from(
                self.session
                    .state()
                    .train_error
                    .as_ref()
                    .map(text::said)
                    .unwrap_or_default(),
            ),
            palette,
        )
        .child(
            h_flex()
                .flex_wrap()
                .justify_center()
                .gap(space::S)
                .child(
                    crate::widgets::try_again("try-again")
                        .on_click(cx.listener(|this, _, _, cx| this.load_next(cx))),
                )
                .when(Self::mode(cx) != PuzzleTrainMode::Offline, |row| {
                    row.child(
                        Button::new("error-offline")
                            .outline()
                            .label(text::puzzles::USE_DOWNLOADED_PUZZLES)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.choose_mode(PuzzleTrainMode::Offline, cx)
                            })),
                    )
                }),
        )
        .into_any_element()
    }

    fn render_placeholder(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let empty = |glyph: Icon, title: String, description: String| {
            widgets::empty_state(glyph, title, description, palette)
        };
        let online = crate::network::online(cx);
        let other = |cx: &mut Context<Self>| {
            let (label, mode) = if online {
                (text::puzzles::PRACTICE_INSTEAD, PuzzleTrainMode::Practice)
            } else {
                (
                    text::puzzles::USE_DOWNLOADED_PUZZLES,
                    PuzzleTrainMode::Offline,
                )
            };
            Button::new("other-mode")
                .outline()
                .label(label)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_mode(mode, cx)))
        };
        let connect = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let busy = crate::accounts::handle(cx).read(cx).busy;
            widgets::connect_lichess(id, cx)
                .label(label)
                .disabled(!online || busy)
                .when(!online, |button| {
                    button.tooltip(text::NEEDS_LICHESS_CONNECTION)
                })
        };
        let actions = |id, label, cx: &mut Context<Self>| {
            h_flex()
                .flex_wrap()
                .justify_center()
                .gap(space::S)
                .child(connect(id, label, cx))
                .child(other(cx))
        };
        let content: AnyElement = match self.session.phase() {
            Phase::NoAccount => empty(
                icon("user-plus"),
                text::puzzles::RATED_PUZZLES_NEED_A_LICHESS_ACCOUNT.into(),
                text::puzzles::PRACTICE_AND_DOWNLOADED_PUZZLES_WORK_WITHOUT.into(),
            )
            .child(actions(
                "connect-lichess",
                text::CONNECT_LICHESS.as_str(),
                cx,
            ))
            .into_any_element(),
            Phase::Reconnect => empty(
                icon("key-round"),
                text::puzzles::LICHESS_NEEDS_YOUR_PERMISSION_FOR_PUZZLES.into(),
                text::puzzles::sign_in_to_on_lichess_org(self.account(cx)),
            )
            .child(actions(
                "reconnect-lichess",
                text::puzzles::RECONNECT.as_str(),
                cx,
            ))
            .into_any_element(),
            Phase::NoDatabase => crate::puzzle_db::card(cx, palette).into_any_element(),
            Phase::Exhausted if self.session.replay().is_some() => empty(
                icon("check"),
                text::puzzles::NO_MISTAKES_LEFT_TO_REPLAY.into(),
                text::puzzles::EVERY_PUZZLE_YOU_MISSED_IN_THIS.into(),
            )
            .child(
                Button::new("replay-done")
                    .primary()
                    .label(text::puzzles::BACK_TO_TRAINING)
                    .on_click(cx.listener(|this, _, _, cx| this.stop_replay(cx))),
            )
            .into_any_element(),
            Phase::Exhausted => self.render_exhausted(palette, cx),
            Phase::Error => self.render_failed(palette, cx),
            Phase::Idle | Phase::Loading | Phase::Ready => h_flex()
                .gap(space::S)
                .text_color(palette.text_muted)
                .child(crate::widgets::spinner(
                    crate::widgets::SpinnerSize::BesideText,
                ))
                .child(text::puzzles::FINDING_A_PUZZLE)
                .into_any_element(),
        };
        content
    }

    fn render_replay(&self, cx: &mut Context<Self>, palette: &Palette) -> Option<AnyElement> {
        let replay = self.session.replay()?;
        let theme = if replay.name.is_empty() {
            theme_name(&replay.theme, &self.theme_list)
        } else {
            replay.name.clone()
        };
        let left = if replay.listed && replay.total > 0 {
            let played_with_shown = (replay.total - replay.remaining.len()).max(1);
            text::puzzles::of(played_with_shown, replay.total)
        } else {
            String::new()
        };
        Some(
            h_flex()
                .id("puzzle-replay")
                .test_support()
                .role(gpui_kit::Role::Status)
                .aria_label(SharedString::from(text::puzzles::replaying_mistakes(
                    &theme, &left,
                )))
                .gap(space::S)
                .text_size(font::BODY)
                .child(
                    icon("rotate-ccw")
                        .size(icon_size::SMALL)
                        .text_color(palette.primary),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(text::puzzles::replaying_mistakes(&theme, &left)),
                )
                .child(
                    Button::new("replay-stop")
                        .ghost()
                        .small()
                        .label(text::puzzles::STOP)
                        .on_click(cx.listener(|this, _, _, cx| this.stop_replay(cx))),
                )
                .into_any_element(),
        )
    }

    fn render_tally(&self, cx: &Context<Self>, palette: &Palette) -> Div {
        let tally = &self.session.state().session;
        let parts = [
            (tally.solved, "solved", palette.success, true),
            (
                tally.hinted,
                text::puzzles::WITH_HINT_2.as_str(),
                palette.success,
                false,
            ),
            (tally.partial, "partial", palette.info, false),
            (tally.missed, "missed", palette.error, true),
            (tally.revealed, "revealed", palette.text, false),
        ];
        let tried = tally.moves_tried;
        let rating = self.session.state().rating;
        let day_streak = f64::from(self.progress.day_streak);
        let mut line = h_flex()
            .flex_wrap()
            .gap_x(space::M)
            .gap_y(space::XS)
            .text_size(font::BODY)
            .text_color(palette.text_muted);
        for (value, label, tone, always) in parts {
            if always || value > 0. {
                line = line.child(
                    h_flex()
                        .gap(space::XS)
                        .child(
                            div()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tone)
                                .child(format!("{value}")),
                        )
                        .child(label),
                );
            }
        }
        if tried > 0. {
            line = line.child(
                h_flex()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.text)
                            .child(format!("{}", tally.moves_found)),
                    )
                    .child(text::puzzles::moves_right(&tried)),
            );
        }
        if let Some(rating) = rating.filter(|_| Self::mode(cx) == PuzzleTrainMode::Rated) {
            let change = tally.rating_change;
            line = line.child(text::puzzles::rating_2(
                &rating,
                &(if change != 0. {
                    format!(" ({}{change})", if change > 0. { "+" } else { "" })
                } else {
                    String::new()
                }),
            ));
        }
        line = line.child(
            h_flex()
                .margin_start(auto())
                .gap(space::S)
                .when(day_streak >= 2., |row| {
                    row.child(
                        h_flex()
                            .gap(space::XXS)
                            .text_color(palette.warning)
                            .child(icon("flame").size(icon_size::SMALL))
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(palette.text)
                                    .child(format!("{day_streak}")),
                            ),
                    )
                })
                .child(
                    Button::new("puzzle-reset")
                        .ghost()
                        .small()
                        .label(text::puzzles::RESET)
                        .on_click(cx.listener(|this, _, _, cx| this.reset_session(cx))),
                ),
        );
        line
    }

    pub(super) fn source_text(&self, mode: PuzzleTrainMode, cx: &App) -> Option<String> {
        let is_retry = self.session.state().is_retry;
        let account = self.account(cx);
        if is_retry && self.reviewing {
            Some(match self.reviews.len() {
                0 => text::puzzles::MISSED_PUZZLE_UNRATED.to_string(),
                left => text::puzzles::missed_puzzle_more(left),
            })
        } else if is_retry {
            Some(text::puzzles::RETRY_UNRATED.to_string())
        } else if mode == PuzzleTrainMode::Rated {
            Some(if account.is_empty() {
                text::puzzles::RATED.to_string()
            } else {
                text::puzzles::rated_2(&account)
            })
        } else {
            None
        }
    }

    fn rating_text(&self, mode: PuzzleTrainMode) -> Option<(String, bool)> {
        let is_retry = self.session.state().is_retry;
        let sending = mode == PuzzleTrainMode::Rated
            && !is_retry
            && self.session.state().attempt_outcome.is_some()
            && self.session.state().last_report.is_none();
        let rating_text = self.session.state().last_report.as_ref().map(|report| {
            if let Some(failed) = &report.failed {
                (text::said(failed), true)
            } else if let Some(diff) = report.rating_diff {
                let rating = self
                    .session
                    .state()
                    .rating
                    .map(|rating| format!(" → {rating}"))
                    .unwrap_or_default();
                (
                    text::puzzles::lichess_puzzle_rating(
                        if diff >= 0. { "+" } else { "" },
                        &diff,
                        &rating,
                    ),
                    false,
                )
            } else {
                (text::puzzles::SENT_TO_LICHESS.to_string(), false)
            }
        });
        rating_text
            .or_else(|| sending.then(|| (text::puzzles::SENDING_TO_LICHESS.to_string(), false)))
    }

    fn render_session(&self, cx: &mut Context<Self>, palette: &Palette) -> impl IntoElement {
        let line = self.render_tally(cx, palette);
        let oldest_first: Vec<PuzzleAttempt> = self.progress.recent.iter().rev().cloned().collect();
        let strip = (!oldest_first.is_empty()).then(|| {
            h_flex().flex_wrap().gap(space::XS).mt(space::S).children(
                oldest_first
                    .into_iter()
                    .enumerate()
                    .map(|(index, attempt)| attempt_button(index, attempt, palette, cx)),
            )
        });
        v_flex().child(line).children(strip)
    }

    fn render_board_column(
        &self,
        ready: bool,
        board_size: Pixels,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        if ready {
            div()
                .w(board_size)
                .flex_none()
                .child(self.puzzle.clone())
                .into_any_element()
        } else {
            v_flex()
                .w(board_size)
                .h(board_size)
                .flex_none()
                .items_center()
                .justify_center()
                .p(space::XXL)
                .border_1()
                .border_color(palette.border)
                .rounded(radii::BOX)
                .bg(palette.elevated)
                .child(self.render_placeholder(cx, palette))
                .into_any_element()
        }
    }

    pub(super) fn render_train(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        use kchess_ui::text::puzzles::{ACCOUNT, DIFFICULTY, MODE, PLAY_AS, THEME};
        let (board_size, panel_height) =
            self.layout
                .board_and_panel(self.puzzle.read(cx).around(), window, cx);
        let mode = Self::mode(cx);
        let ready = self.puzzle.read(cx).puzzle().is_some() && self.session.phase() == Phase::Ready;
        let board_column = self.render_board_column(ready, board_size, cx, palette);
        let mode_tabs = mode_pills(mode, palette, cx);
        let is_retry = self.session.state().is_retry;
        let source = self.source_text(mode, cx);
        let rating_text = self.rating_text(mode);
        let panel = widgets::side_panel(palette)
            .id("train-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(field(MODE.as_str(), mode_tabs.into_any_element(), palette))
            .child(widgets::caption(
                match &source {
                    Some(source) => source.clone(),
                    None => mode_hint(mode).to_string(),
                },
                palette,
            ))
            .when(
                mode == PuzzleTrainMode::Rated && self.accounts(cx).len() > 1,
                |panel| {
                    panel.child(field(
                        ACCOUNT.as_str(),
                        Select::new(&self.account_select)
                            .small()
                            .icon(icon("user"))
                            .accessibility_label(ACCOUNT)
                            .into_any_element(),
                        palette,
                    ))
                },
            )
            .child(field(
                THEME.as_str(),
                Select::new(&self.theme_select)
                    .small()
                    .accessibility_label(THEME)
                    .into_any_element(),
                palette,
            ))
            .child(
                h_flex()
                    .gap(space::S)
                    .child(
                        div().flex_1().child(field(
                            DIFFICULTY.as_str(),
                            Select::new(&self.difficulty_select)
                                .small()
                                .accessibility_label(DIFFICULTY)
                                .into_any_element(),
                            palette,
                        )),
                    )
                    .child(
                        div().flex_1().child(field(
                            PLAY_AS.as_str(),
                            Select::new(&self.color_select)
                                .small()
                                .disabled(mode == PuzzleTrainMode::Offline)
                                .accessibility_label(PLAY_AS)
                                .into_any_element(),
                            palette,
                        )),
                    ),
            )
            .when(ready, |panel| {
                panel
                    .child(div().h(px(1.)).bg(palette.border))
                    .child(status_panel(
                        &self.puzzle,
                        &self.theme_list,
                        Some(Box::new({
                            let page = cx.entity().downgrade();
                            move |_, cx| {
                                page.update(cx, |page, cx| page.next(cx)).ok();
                            }
                        })),
                        mode == PuzzleTrainMode::Rated && !is_retry,
                        cx,
                        palette,
                    ))
                    .children(rating_text.map(|(text, failed)| rated_line(text, failed, palette)))
            })
            .child(div().h(px(1.)).bg(palette.border))
            .children(self.render_replay(cx, palette))
            .child(self.render_session(cx, palette));
        self.layout
            .render("puzzle-train", board_column, panel, window, cx)
            .into_any_element()
    }
}

fn field(label: &'static str, control: AnyElement, palette: &Palette) -> Div {
    v_flex()
        .gap(space::S)
        .child(
            div()
                .text_label()
                .text_color(palette.highlighted)
                .child(label),
        )
        .child(control)
}

fn mode_pills(
    mode: PuzzleTrainMode,
    palette: &Palette,
    cx: &Context<PuzzlesPage>,
) -> impl IntoElement {
    let page = cx.entity().downgrade();
    widgets::pills(
        "puzzle-mode",
        MODES
            .iter()
            .map(|(_, label)| Pill {
                icon: None,
                label: (*label).into(),
                badge: None,
                disabled: false,
            })
            .collect(),
        MODES.iter().position(|(key, _)| *key == mode).unwrap_or(0),
        move |index, _, cx| {
            page.update(cx, |page, cx| page.choose_mode(MODES[index].0, cx))
                .ok();
        },
        false,
        palette,
    )
}

fn attempt_button(
    index: usize,
    attempt: PuzzleAttempt,
    palette: &Palette,
    cx: &Context<PuzzlesPage>,
) -> impl IntoElement + use<> {
    let (glyph, fg, bg) = match attempt.outcome {
        PuzzleAttemptOutcome::Solved => (
            icon("check"),
            palette.success,
            tint(palette.success, kchess_ui::theme::Tint::Faint),
        ),
        PuzzleAttemptOutcome::Hinted => (icon("lightbulb"), palette.success, palette.bg),
        PuzzleAttemptOutcome::Partial => (
            icon("chart-no-axes-column"),
            palette.info,
            tint(palette.info, kchess_ui::theme::Tint::Faint),
        ),
        PuzzleAttemptOutcome::Revealed => (icon("eye"), palette.toned, palette.elevated),
        PuzzleAttemptOutcome::Missed => (
            icon("x"),
            palette.error,
            tint(palette.error, kchess_ui::theme::Tint::Faint),
        ),
    };
    let moves = match attempt.wrong {
        0 => text::puzzles::moves_found(attempt.found, attempt.total),
        wrong => text::puzzles::moves_found_wrong(attempt.found, attempt.total, wrong),
    };
    let label = text::puzzles::attempt_rated(
        match attempt.outcome {
            PuzzleAttemptOutcome::Solved => text::puzzles::SOLVED,
            PuzzleAttemptOutcome::Hinted => text::puzzles::WITH_HINT,
            PuzzleAttemptOutcome::Partial => text::puzzles::PARTIAL,
            PuzzleAttemptOutcome::Revealed => text::puzzles::REVEALED,
            PuzzleAttemptOutcome::Missed => text::puzzles::MISSED,
        },
        &moves,
        &attempt.puzzle.rating,
    );
    let (puzzle, wrong) = (
        attempt.puzzle.clone(),
        attempt.wrong_moves.clone().unwrap_or_default(),
    );
    let page = cx.entity().downgrade();
    Button::new(("attempt", index))
        .custom(
            ButtonCustomVariant::new(cx)
                .color(bg)
                .foreground(fg)
                .hover(tint(fg, kchess_ui::theme::Tint::Soft))
                .active(tint(fg, kchess_ui::theme::Tint::Medium)),
        )
        .size(px(24.))
        .p_0()
        .border_1()
        .border_color(tint(fg, kchess_ui::theme::Tint::Strong))
        .tooltip(label.clone())
        .accessibility_label(label)
        .child(glyph.size(icon_size::SMALL))
        .dropdown_menu(move |menu, _, _| {
            let (puzzle, wrong, page) = (puzzle.clone(), wrong.clone(), page.clone());
            let studied = puzzle.clone();
            menu.item(
                PopupMenuItem::new(text::TRY_AGAIN)
                    .icon(icon("rotate-ccw"))
                    .on_click(move |_, _, cx| {
                        page.update(cx, |page, cx| page.retry(puzzle.clone(), cx))
                            .ok();
                    }),
            )
            .item(
                PopupMenuItem::new(text::PAGE_ANALYSIS)
                    .icon(icon("microscope"))
                    .on_click(move |_, window, cx| {
                        kchess_ui_board::analysis::open(
                            kchess_ui_board::analysis::Open::Puzzle {
                                puzzle: studied.clone(),
                                wrong_moves: wrong.clone(),
                            },
                            window,
                            cx,
                        )
                    }),
            )
        })
}

fn rated_line(text: String, failed: bool, palette: &Palette) -> impl IntoElement + use<> {
    div()
        .id("puzzle-rated")
        .test_support()
        .role(gpui_kit::Role::Status)
        .aria_label(SharedString::from(text.clone()))
        .text_size(font::SMALL)
        .text_color(if failed {
            palette.error
        } else {
            palette.text_muted
        })
        .child(text)
}
