use gpui_kit::{App, Context, Window};
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::{FriendList, Username};
use kchess_contracts::types::{RelationAction, Reply};
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;

use super::{Accounts, handle, say};
use crate::core::AppCore;

impl Accounts {
    pub fn follow(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(bool, &mut Window, &mut App) + 'static,
    ) {
        let typed = name.trim().trim_start_matches('@').to_lowercase();
        self.busy = true;
        cx.notify();
        let sent = self.reads.edits();
        let added = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AddAccount {
                username: Username::new(name)?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = added.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(data) => {
                        this.adopt_answer(sent, data, cx);
                        let username = this
                            .all()
                            .iter()
                            .map(|account| account.username.as_str())
                            .find(|username| username.to_lowercase() == typed)
                            .map(str::to_string);
                        window.defer(cx, move |window, cx| done(true, window, cx));
                        if let Some(name) = username.clone().filter(|name| !this.is_connected(name))
                        {
                            this.set_relation(
                                name,
                                RelationAction::Follow,
                                window,
                                cx,
                                |_, _, _| {},
                            );
                        }
                        this.sync(username, window, cx);
                    }
                    Err(cause) => {
                        say(window, cx, crate::loading::failure("accounts", &cause));
                        window.defer(cx, move |window, cx| done(false, window, cx));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn is_connected(&self, username: &str) -> bool {
        self.connected()
            .iter()
            .any(|name| name.eq_ignore_ascii_case(username))
    }

    pub fn set_relation(
        &mut self,
        username: String,
        action: RelationAction,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(bool, &mut Window, &mut App) + 'static,
    ) {
        let Some(account) = self.active(cx) else {
            return;
        };
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::SetRelation {
                account: Username::new(account.clone())?,
                username: Username::new(username)?,
                action,
            })
        }));
        let action = action.as_str();
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |_, window, cx| {
                let took = match answer {
                    Ok(Reply::Done(took)) => took,
                    Ok(Reply::NeedsReconnect) => {
                        let note = kchess_ui::notice::Notice::warning(
                            text::services::connect_again_to_players_on_lichess(&account, action),
                        )
                        .title(text::services::LICHESS_NEEDS_A_NEW_PERMISSION);
                        let reconnect = note.action(
                            "relation-reconnect",
                            text::services::RECONNECT.as_str(),
                            |window, cx| {
                                handle(cx).update(cx, |accounts, cx| accounts.connect(window, cx))
                            },
                        );
                        window.push_notice(reconnect, cx);
                        false
                    }
                    Err(cause) => {
                        crate::log::write(
                            Level::Warn,
                            "accounts",
                            &format!("Lichess {action} failed: {}", cause.message),
                        );
                        say(window, cx, cause.message);
                        false
                    }
                };
                window.defer(cx, move |window, cx| done(took, window, cx));
            })
            .ok();
        })
        .detach();
    }

    pub fn clear_data(&mut self, username: String, window: &mut Window, cx: &mut Context<Self>) {
        let sent = self.reads.edits();
        let cleared = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::ClearAccountData {
                username: Username::new(username.clone())?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = cleared.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(data) => {
                        this.answered(sent, data, cx);
                        this.refresh(cx);
                        say(
                            window,
                            cx,
                            text::services::cleared_s_synced_data_you_still(&username),
                        );
                    }
                    Err(cause) => say(window, cx, crate::loading::failure("accounts", &cause)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn import(&mut self, names: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let count = names.len();
        self.busy = true;
        cx.notify();
        let sent = self.reads.edits();
        let added = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AddFriends {
                usernames: FriendList::new(names)?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = added.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(data) => {
                        this.answered(sent, data, cx);
                        this.refresh(cx);
                        say(
                            window,
                            cx,
                            text::services::added_to_following_their_games_arent(
                                text::services::players_count(text::Count::of(count as f64)),
                            ),
                        );
                    }
                    Err(cause) => say(window, cx, crate::loading::failure("accounts", &cause)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn set_game_alerts(
        &mut self,
        username: String,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sent = self.reads.edits();
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::SetGameAlerts {
                username: Username::new(username)?,
                on,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(data) => this.answered(sent, data, cx),
                    Err(cause) => say(window, cx, crate::loading::failure("accounts", &cause)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
