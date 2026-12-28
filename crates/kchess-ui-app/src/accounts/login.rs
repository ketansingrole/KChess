use futures::FutureExt as _;
use gpui_kit::{Context, Window};
use kchess_contracts::Level;
use kchess_contracts::calls;
use kchess_contracts::check::Username;
use kchess_contracts::types::{AppData, RelationAction};
use kchess_ui::text;

use super::{Accounts, SignedIn, hooks, say};
use crate::core::AppCore;
use crate::prefs::ViewPreference;

impl Accounts {
    pub fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let known: Vec<String> = self
            .connected()
            .iter()
            .map(|name| name.to_lowercase())
            .collect();
        let sent = self.reads.edits();
        let connected = cx.global::<AppCore>().request(calls::ConnectLichess {});
        cx.spawn_in(window, async move |this, cx| {
            let result = connected.await;
            let connected = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                cx.notify();
                let result = match result {
                    Ok(result) => result,
                    Err(cause) => {
                        say(window, cx, crate::loading::failure("accounts", &cause));
                        return false;
                    }
                };
                this.adopt_answer(sent, result.data, cx);
                this.check_logins(cx);
                let username = result.username;
                if known.contains(&username.to_lowercase()) {
                    say(
                        window,
                        cx,
                        text::services::was_already_connected_so_its_login(&username),
                    );
                    cx.emit(SignedIn);
                    return true;
                }
                super::set_active_account(&username, cx);
                cx.emit(SignedIn);
                say(window, cx, text::services::connected(&username));
                this.sync(Some(username), window, cx);
                true
            });
            if matches!(connected, Ok(true)) {
                cx.update(|_, cx| hooks(cx).connected.map(|connected| connected(cx)))
                    .ok();
            }
        })
        .detach();
    }

    pub fn logout(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let account = self.active(cx);
        if !all && account.is_none() {
            return;
        }
        let core = cx.global::<AppCore>().clone();
        let call = if all {
            core.request(calls::LogoutAll {}).boxed_local()
        } else {
            core.request(calls::build(|| {
                Ok(calls::Logout {
                    username: Username::new(account.unwrap_or_default())?,
                })
            }))
            .boxed_local()
        };
        self.after_sign_out(call, None, window, cx);
    }

    pub fn remove(&mut self, username: String, window: &mut Window, cx: &mut Context<Self>) {
        let connected = self
            .connected()
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&username));
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::RemoveAccount {
                username: Username::new(username.clone())?,
            })
        }));
        let note = (!connected)
            .then(|| text::services::removed_their_stored_games_were_deleted(&username));
        if !connected {
            self.set_relation(
                username.clone(),
                RelationAction::Unfollow,
                window,
                cx,
                |_, _, _| {},
            );
        }
        self.after_sign_out(call, note, window, cx);
    }

    fn after_sign_out(
        &mut self,
        call: impl std::future::Future<Output = Result<AppData, kchess_contracts::CoreError>> + 'static,
        note: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        cx.notify();
        let sent = self.reads.edits();
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                let data = match result {
                    Ok(data) => data,
                    Err(cause) => {
                        say(window, cx, crate::loading::failure("accounts", &cause));
                        cx.notify();
                        return;
                    }
                };
                this.adopt_answer(sent, data, cx);
                let active = this.active(cx).unwrap_or_default();
                crate::prefs::set(cx, ViewPreference::OnlineAccount(Some(active.clone())));
                if let Some(note) = note {
                    say(window, cx, note);
                    this.refresh(cx);
                    return;
                }
                if let Some(signed_out) = hooks(cx).signed_out {
                    signed_out(!active.is_empty(), cx);
                }
                crate::log::write(
                    Level::Info,
                    "accounts",
                    "signed out; starting the pages afresh",
                );
                this.refresh(cx);
                if let Some(restart) = hooks(cx).restart_pages {
                    window.defer(cx, restart);
                }
            })
            .ok();
        })
        .detach();
    }
}
