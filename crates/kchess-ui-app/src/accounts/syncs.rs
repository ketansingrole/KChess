use gpui_kit::{Context, Window};
use kchess_contracts::calls;
use kchess_contracts::check::Username;
use kchess_ui::text;

use super::{Accounts, say};
use crate::core::AppCore;

impl Accounts {
    pub fn sync(&mut self, username: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if username.is_none() && self.syncing() {
            return;
        }
        if username.is_none() && !self.chesscom().is_empty() {
            self.sync_chesscom(None, window, cx);
        }
        self.syncs += 1;
        cx.notify();
        let core = cx.global::<AppCore>().clone();
        let before: f64 = self.total_downloaded();
        let sent = self.reads.edits();
        let synced = core.request(calls::build(|| {
            Ok(calls::SyncGames {
                username: username.map(Username::new).transpose()?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = synced.await;
            let Ok(usage_read) = this.update(cx, |this, _| this.usage_reads.start()) else {
                return;
            };
            let usage = core.request(calls::Usage {}).await;
            this.update_in(cx, |this, window, cx| {
                this.syncs -= 1;
                this.adopt_usage(usage_read, usage);
                this.read_storage_if_shown(cx);
                match result {
                    Ok(data) => {
                        this.answered(sent, data, cx);
                        let downloaded = this.total_downloaded() - before;
                        let message = if downloaded > 0. {
                            text::services::lichess_games_synced_downloaded(
                                kchess_ui::widgets::format_bytes(downloaded),
                            )
                        } else {
                            text::services::LICHESS_GAMES_SYNCED.into()
                        };
                        say(window, cx, message);
                    }
                    Err(cause) => say(window, cx, crate::loading::failure("accounts", &cause)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
