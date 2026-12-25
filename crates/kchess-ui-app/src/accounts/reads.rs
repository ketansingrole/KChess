use gpui_kit::Context;
use kchess_contracts::calls;
use kchess_contracts::types::AppData;

use super::Accounts;
use crate::core::{Answer, AppCore, Edits};
use crate::log::ResultExt as _;

impl Accounts {
    pub(super) fn adopt(&mut self, data: AppData) {
        self.data = Some(data);
        self.reads.edited();
    }

    pub(super) fn adopt_answer(&mut self, sent: Edits, data: AppData, cx: &mut Context<Self>) {
        let stale = self.reads.edited_since(sent);
        self.adopt(data);
        self.read_new_details(cx);
        if stale {
            self.refresh(cx);
        }
    }

    pub(super) fn answered(&mut self, sent: Edits, data: AppData, cx: &mut Context<Self>) {
        if self.reads.edited_since(sent) {
            self.refresh(cx);
        } else {
            self.adopt(data);
            self.read_new_details(cx);
        }
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let read = self.reads.start();
        let usage_read = self.usage_reads.start();
        let core = cx.global::<AppCore>().clone();
        let (data, usage, chesscom) = (
            core.lookup(calls::LoadData {}),
            core.lookup(calls::Usage {}),
            core.lookup(calls::ChesscomAccounts {}),
        );
        self.refreshing = Some(cx.spawn(async move |this, cx| {
            let (data, usage, chesscom) = (data.await, usage.await, chesscom.await);
            this.update(cx, |this, cx| {
                match this.reads.answer(read) {
                    Answer::Show => {}
                    Answer::Again => return this.refresh(cx),
                    Answer::Superseded => return,
                }
                if let Some(data) = data.warn_on_err() {
                    this.data = Some(data);
                    this.read_new_details(cx);
                }
                this.adopt_usage(usage_read, usage);
                if let Some(chesscom) = chesscom.warn_on_err() {
                    this.chesscom = chesscom;
                }
                this.read_storage_if_shown(cx);
                cx.notify();
            })
            .ok();
        }));
    }
}

#[cfg(test)]
mod tests {
    use crate::accounts::handle;
    use crate::accounts::testing::*;

    #[gpui_kit::test]
    fn a_sync_sent_before_a_follow_leaves_the_player_followed(cx: &mut gpui_kit::TestAppContext) {
        let (_core, _window) = accounts_holding(vec![account("me", true)], cx);
        cx.update(|cx| {
            handle(cx).update(cx, |this, cx| {
                let stale = this.data.clone().expect("the accounts");
                let sent = this.reads.edits();
                let mut followed = stale.clone();
                followed.accounts.push(account("dana", false));
                this.adopt(followed);
                this.answered(sent, stale, cx);
                let names: Vec<String> = this
                    .tracked()
                    .into_iter()
                    .map(|account| account.username)
                    .collect();
                assert_eq!(names, ["dana"]);
            });
        });
    }
}
