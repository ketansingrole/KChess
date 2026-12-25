use super::*;

impl HistoryPage {
    pub(super) fn export(
        &mut self,
        game: &PlayedGame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if game.source == HistoryKind::Clock {
            let reason = text::said(&kchess_domain::records::games::recorded(&game.reason));
            let summary = text::history::time_control(
                game.white.as_str(),
                game.black.as_str(),
                reason.as_str(),
                game.clock_summary.as_deref().unwrap_or_default(),
                game.time_control.as_str(),
            );
            cx.write_to_clipboard(ClipboardItem::new_string(summary));
            window.push_notice(text::history::CLOCK_SUMMARY_COPIED, cx);
            return;
        }
        let Some(pgn) = played_game_pgn(game) else {
            self.message = Some(text::history::EXPORT_FAILED.into());
            cx.notify();
            return;
        };
        let name = format!("kchess-{}.pgn", game.id.as_str());
        let saved = crate::export::save_text(&name, pgn, cx);
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            this.update_in(cx, |this, window, cx| {
                this.saved(text::history::SAVED_THE_PGN.into(), saved, window, cx)
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn export_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let games: Vec<PlayedGame> = self
            .listed(cx)
            .into_iter()
            .filter(|game| game.source != HistoryKind::Clock)
            .cloned()
            .collect();
        if games.is_empty() {
            return;
        }
        let name = format!(
            "kchess-{}-games-{}.pgn",
            if self.source == Source::Computer {
                "computer"
            } else {
                "board"
            },
            crate::dates::today_iso()
        );
        let composing = cx.background_spawn(async move {
            let pgns: Vec<String> = games.iter().filter_map(played_game_pgn).collect();
            (pgns.len(), pgns.join("\n\n"))
        });
        let chosen = crate::export::choose_new_path(&name, cx);
        let executor = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let (saved, count) = match chosen.await {
                Some(Ok(path)) => {
                    let (count, text) = composing.await;
                    let written =
                        crate::export::write_file(&executor, path, text.into_bytes()).await;
                    (Some(written), count)
                }
                other => (other, 0),
            };
            let title = text::history::saved(text::games_count(text::Count::of(count as f64)));
            this.update_in(cx, |this, window, cx| {
                this.saved(title.into(), saved, window, cx)
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn saved(
        &mut self,
        title: SharedString,
        saved: Option<Result<std::path::PathBuf, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match saved {
            Some(Ok(path)) => window.push_notice(crate::export::saved_notice(title, path), cx),
            Some(Err(cause)) => {
                self.message = Some(text::history::export_failed_2(&cause).into());
                cx.notify();
            }
            None => {}
        }
    }

    pub(super) fn delete(&mut self, game: PlayedGame, window: &mut Window, cx: &mut Context<Self>) {
        let played = cx.global::<PlayedHandle>().0.clone();
        let id = game.id.clone();
        let Some((index, removed)) =
            played.update(cx, |played: &mut PlayedGames, cx| played.remove(&id, cx))
        else {
            return;
        };
        window.push_notice(
            widgets::action_notification(
                Notice::new().title(text::history::GAME_DELETED),
                "undo-delete-game",
                text::history::UNDO.as_str(),
                move |_, cx| {
                    let (played, removed) = (played.clone(), removed.clone());
                    played.update(cx, |played: &mut PlayedGames, cx| {
                        played.restore(index, removed, cx)
                    });
                },
            ),
            cx,
        );
    }

    pub(super) fn ask_delete_listed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .listed(cx)
            .into_iter()
            .filter(|game| game.finished)
            .map(|game| game.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let page = cx.entity().downgrade();
        let count = text::games_count(text::Count::of(ids.len() as f64));
        widgets::confirm_danger(
            window,
            cx,
            text::history::delete(&count),
            text::history::EVERY_FINISHED_GAME_LISTED_IS_REMOVED,
            text::history::DELETE_2,
            move |window, cx| {
                let ids = ids.clone();
                page.update(cx, |page, cx| page.delete_all(&ids, window, cx))
                    .ok();
            },
        );
    }

    pub(super) fn delete_all(
        &mut self,
        ids: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let played = cx.global::<PlayedHandle>().0.clone();
        let removed: Vec<(usize, PlayedGame)> =
            played.update(cx, |played: &mut PlayedGames, cx| {
                ids.iter().filter_map(|id| played.remove(id, cx)).collect()
            });
        if removed.is_empty() {
            return;
        }
        let title =
            text::history::deleted(text::games_count(text::Count::of(removed.len() as f64)));
        window.push_notice(
            widgets::action_notification(
                Notice::new().title(title),
                "undo-delete-games",
                text::history::UNDO.as_str(),
                move |_, cx| {
                    let removed = removed.clone();
                    played.update(cx, |played: &mut PlayedGames, cx| {
                        for (index, game) in removed.into_iter().rev() {
                            played.restore(index, game, cx);
                        }
                    });
                },
            ),
            cx,
        );
    }
}
