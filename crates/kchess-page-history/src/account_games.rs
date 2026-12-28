use super::*;
use kchess_contracts::check::LichessId;
use kchess_contracts::types::UploadedGame;

pub(crate) struct AccountGames<T> {
    pub games: Option<Vec<T>>,
    pub account: Option<String>,
    pub loading: Loading,
}

impl<T> Default for AccountGames<T> {
    fn default() -> Self {
        AccountGames {
            games: None,
            account: None,
            loading: Loading::default(),
        }
    }
}

impl<T> AccountGames<T> {
    fn reset(&mut self) {
        self.games = None;
        self.account = None;
    }

    fn read_as_another(&self, active: Option<&str>) -> bool {
        (self.games.is_some() || self.loading.busy()) && self.account.as_deref() != active
    }

    pub(super) fn unanswered(&self) -> bool {
        let never_asked = !self.loading.busy()
            && !self.loading.needs_reconnect()
            && self.loading.error().is_none();
        self.games.is_none() && (never_asked || self.loading.unanswered())
    }

    fn adopt(&mut self, answer: Result<Reply<Vec<T>>, kchess_contracts::CoreError>) {
        if let Ok(Reply::Done(games)) = answer {
            self.games = Some(games);
        }
    }
}

fn online_account(cx: &App) -> Option<String> {
    crate::accounts::handle(cx)
        .read(cx)
        .active(cx)
        .filter(|_| crate::network::online(cx))
}

impl HistoryPage {
    pub(super) fn account_changed(&mut self, cx: &mut Context<Self>) {
        let active = online_account(cx);
        if self.bookmarks.read_as_another(active.as_deref()) {
            self.load_bookmarks(cx);
        }
        if self.imported.read_as_another(active.as_deref()) {
            self.load_imported(cx);
        }
    }

    pub(super) fn signed_in(&mut self, cx: &mut Context<Self>) {
        if self.bookmarks.loading.needs_reconnect() {
            self.load_bookmarks(cx);
        }
        if self.imported.loading.needs_reconnect() {
            self.load_imported(cx);
        }
    }

    pub(super) fn load_bookmarks(&mut self, cx: &mut Context<Self>) {
        self.bookmarks.reset();
        let Some(account) = online_account(cx) else {
            self.bookmarks.loading.stop();
            return;
        };
        self.bookmarks.account = Some(account.clone());
        let games = cx.global::<crate::core::AppCore>().lookup(calls::build(|| {
            Ok(calls::BookmarkedGames {
                account: Username::new(account)?,
            })
        }));
        self.bookmarks.loading.load_reply(
            cx,
            "history",
            |this: &mut Self| &mut this.bookmarks.loading,
            games,
            |this, answer, _| this.bookmarks.adopt(answer),
        );
    }

    pub(super) fn load_imported(&mut self, cx: &mut Context<Self>) {
        self.imported.reset();
        let Some(account) = online_account(cx) else {
            self.imported.loading.stop();
            return;
        };
        self.imported.account = Some(account.clone());
        let games = cx.global::<crate::core::AppCore>().lookup(calls::build(|| {
            Ok(calls::ImportedGames {
                account: Username::new(account)?,
            })
        }));
        self.imported.loading.load_reply(
            cx,
            "history",
            |this: &mut Self| &mut this.imported.loading,
            games,
            |this, answer, _| this.imported.adopt(answer),
        );
    }

    pub(super) fn bookmarked(&self, id: &str) -> Option<bool> {
        let games = self.bookmarks.games.as_ref()?;
        Some(games.iter().any(|game| game.id == id))
    }

    pub(super) fn want_bookmarks(&mut self, cx: &mut Context<Self>) {
        if self.bookmarks.games.is_none() && !self.bookmarks.loading.busy() {
            self.load_bookmarks(cx);
        }
    }

    pub(super) fn set_bookmark(
        &mut self,
        game: LichessGame,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(account) = online_account(cx) else {
            return;
        };
        if !self.bookmarking.insert(game.id.clone()) {
            return;
        }
        cx.notify();
        let set = cx
            .global::<crate::core::AppCore>()
            .request(calls::build(|| {
                Ok(calls::SetBookmark {
                    account: Username::new(account.clone())?,
                    id: LichessId::new(game.id.clone())?,
                    on,
                })
            }));
        cx.spawn_in(window, async move |this, cx| {
            let answer = set.await;
            this.update_in(cx, |this, window, cx| {
                this.bookmarking.remove(&game.id);
                if crate::loading::needs_reconnect(&answer) {
                    this.bookmarks.loading.show_reconnect();
                }
                match answer {
                    Ok(Reply::Done(_)) if this.bookmarks.account.as_deref() != Some(&account) => {}
                    Ok(Reply::Done(_)) => {
                        if let Some(games) = &mut this.bookmarks.games {
                            games.retain(|kept| kept.id != game.id);
                            if on {
                                games.insert(0, game);
                            }
                        }
                    }
                    Ok(_) => {}
                    Err(cause) => {
                        let message = crate::loading::failure("history", &cause);
                        kchess_ui_app::notifications::error(None, message, window, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn bookmark_button(&self, game: &LichessGame, cx: &mut Context<Self>) -> Button {
        let on = self.bookmarked(&game.id);
        let busy = self.bookmarking.contains(&game.id);
        let chosen = game.clone();
        Button::new("lichess-bookmark")
            .ghost()
            .small()
            .icon(icon(if on == Some(true) {
                "bookmark-check"
            } else {
                "bookmark"
            }))
            .label(if on == Some(true) {
                text::history::BOOKMARKED
            } else {
                text::history::BOOKMARK
            })
            .loading(busy)
            .disabled(on.is_none() || busy || !crate::network::online(cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                let on = this.bookmarked(&chosen.id) != Some(true);
                this.set_bookmark(chosen.clone(), on, window, cx)
            }))
    }

    pub(super) fn render_bookmarks(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        use kchess_ui_board::game_rows::RowDetail;
        let detail = if self.narrow() {
            RowDetail::Brief
        } else {
            RowDetail::NoReview
        };
        let rows = self.bookmarks.games.as_ref().map(|games| {
            games
                .iter()
                .enumerate()
                .map(|(index, game)| {
                    let (chosen, removed) = (game.clone(), game.clone());
                    let busy = self.bookmarking.contains(&game.id);
                    h_flex()
                        .gap(space::XS)
                        .child(div().flex_1().min_w_0().child(
                            kchess_ui_board::game_rows::game_row(
                                ("history-bookmark", index),
                                game,
                                None,
                                detail,
                                move |window, cx| {
                                    kchess_ui_board::analysis::open_lichess_game(
                                        chosen.clone(),
                                        window,
                                        cx,
                                    )
                                },
                                palette,
                            ),
                        ))
                        .child(
                            Button::new(("history-unbookmark", index))
                                .ghost()
                                .small()
                                .size(kchess_ui::widgets::ICON_TARGET)
                                .icon(icon("x"))
                                .accessibility_label(
                                    text::history::remove_the_bookmark_of_the_game(&game.opponent),
                                )
                                .tooltip(text::history::REMOVE_BOOKMARK)
                                .loading(busy)
                                .disabled(busy)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.set_bookmark(removed.clone(), false, window, cx)
                                })),
                        )
                        .into_any_element()
                })
                .collect()
        });
        self.account_card(
            "bookmarks",
            &self.bookmarks.loading,
            rows,
            (
                icon("bookmark"),
                text::history::NO_BOOKMARKS.as_str(),
                text::history::GAMES_YOU_MARK_ON_LICHESS_ARE,
            ),
            cx,
            palette,
        )
    }

    pub(super) fn render_imported(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let rows = self.imported.games.as_ref().map(|games| {
            games
                .iter()
                .enumerate()
                .map(|(index, game)| imported_row(index, game, palette))
                .collect()
        });
        self.account_card(
            "imported",
            &self.imported.loading,
            rows,
            (
                icon("upload"),
                text::history::NO_IMPORTED_GAMES.as_str(),
                text::history::GAMES_YOU_IMPORT_ON_LICHESS_ARE,
            ),
            cx,
            palette,
        )
    }

    fn account_card(
        &self,
        what: &'static str,
        loading: &Loading,
        rows: Option<Vec<AnyElement>>,
        (glyph, none, holds): (Icon, &'static str, text::Message),
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let account = crate::accounts::handle(cx)
            .read(cx)
            .active(cx)
            .unwrap_or_default();
        let card = widgets::card(palette).gap(space::S);
        let note =
            |text: String, color: Hsla| div().text_size(font::BODY).text_color(color).child(text);
        if !crate::network::online(cx) {
            return card
                .child(note(
                    text::history::offline_reconnect_to_see(what),
                    palette.text_muted,
                ))
                .into_any_element();
        }
        if loading.needs_reconnect() {
            return card
                .child(widgets::reconnect_banner(
                    SharedString::from(format!("{what}-reconnect")),
                    text::history::connect_again_to_see_your(&account, what),
                    false,
                ))
                .into_any_element();
        }
        if let Some(error) = loading.error() {
            return card
                .child(note(error.to_string(), palette.error))
                .child(
                    h_flex().child(
                        widgets::try_again(SharedString::from(format!("{what}-retry")))
                            .on_click(cx.listener(|this, _, _, cx| this.load_source(cx))),
                    ),
                )
                .into_any_element();
        }
        match rows {
            None => card
                .child(widgets::loading_rows(
                    SharedString::from(format!("history-{what}-loading")),
                    text::history::LOADING,
                    3,
                    palette,
                ))
                .into_any_element(),
            Some(rows) if rows.is_empty() => card
                .items_center()
                .py(space::XXXL)
                .child(widgets::empty_state(
                    glyph,
                    text::history::on(none, &account),
                    holds,
                    palette,
                ))
                .into_any_element(),
            Some(rows) => card.children(rows).into_any_element(),
        }
    }
}

fn imported_row(index: usize, game: &UploadedGame, palette: &Palette) -> AnyElement {
    let players = format!("{} – {}", game.white, game.black);
    let place: Vec<&str> = [game.event.as_deref(), game.date.as_deref()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty() && !part.contains('?'))
        .collect();
    let pgn = game.pgn.clone();
    h_flex()
        .id(("history-imported", index))
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(SharedString::from(players.clone()))
        .px(space::M)
        .py(space::S)
        .gap(space::M)
        .rounded(crate::theme::radii::BOX)
        .text_size(font::BODY)
        .cursor_pointer()
        .pressable(palette)
        .on_click(move |_, window, cx| {
            kchess_ui_board::analysis::open(
                kchess_ui_board::analysis::Open::Import(pgn.clone()),
                window,
                cx,
            )
        })
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(players))
                .when(!place.is_empty(), |column| {
                    column.child(
                        div()
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .truncate()
                            .child(place.join(" · ")),
                    )
                }),
        )
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .font_features(widgets::tabular())
                .child(game.result.as_str()),
        )
        .into_any_element()
}
