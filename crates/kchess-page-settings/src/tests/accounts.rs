use kchess_contracts::types::LichessPreferences;
use std::sync::{Arc, Mutex};

use kchess_contracts::calls;
use kchess_contracts::types::{Account, ChesscomAccount, ConnectedLichess, Reply};

use super::{Section, Settings, open_with};
use kchess_ui_app::fixtures::{account, app_data};

fn accounts_core(script: &kchess_ui_app::scripted::Script, accounts: &Arc<Mutex<Vec<Account>>>) {
    let (read, synced, removed) = (accounts.clone(), accounts.clone(), accounts.clone());
    script
        .on::<calls::LoadData>(move |_| Ok(app_data(read.lock().unwrap().clone())))
        .on::<calls::SyncGames>(move |_| Ok(app_data(synced.lock().unwrap().clone())))
        .on::<calls::RemoveAccount>(move |call| {
            let mut accounts = removed.lock().unwrap();
            accounts.retain(|account| account.username != call.username.as_str());
            Ok(app_data(accounts.clone()))
        })
        .answer::<calls::AccountKid>(Reply::Done(false));
}

fn with_alice(
    cx: &mut gpui_kit::TestAppContext,
    change: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Settings {
    let accounts = Arc::new(Mutex::new(vec![account("alice", true)]));
    let mut settings = open_with(cx, |script| {
        accounts_core(script, &accounts);
        change(script);
    });
    settings.show(Section::Accounts);
    settings
}

#[gpui_kit::test]
fn connecting_lists_the_account_and_syncs_it(cx: &mut gpui_kit::TestAppContext) {
    let accounts = Arc::new(Mutex::new(Vec::new()));
    let mut settings = open_with(cx, |script| {
        accounts_core(script, &accounts);
        let connected = accounts.clone();
        script.on::<calls::ConnectLichess>(move |_| {
            let mut accounts = connected.lock().unwrap();
            accounts.push(account("alice", true));
            Ok(ConnectedLichess {
                data: app_data(accounts.clone()),
                username: "alice".into(),
            })
        });
    });
    settings.show(Section::Accounts);
    assert_eq!(
        settings.label("accounts-connect").as_deref(),
        Some("Connect my account")
    );
    assert!(!settings.shows("account-sync-alice"));
    settings.click("accounts-connect");
    assert_eq!(settings.script.count::<calls::ConnectLichess>(), 1);
    assert_eq!(
        settings.label("accounts-connect").as_deref(),
        Some("Connect another account")
    );
    assert!(settings.shows("account-sync-alice"));
    assert_eq!(
        settings.label("account-remove-alice").as_deref(),
        Some("Disconnect")
    );
    assert_eq!(
        settings.script.count::<calls::SyncGames>(),
        1,
        "the new account is synced"
    );
}

#[gpui_kit::test]
fn disconnecting_asks_first(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = with_alice(cx, |_| {});
    settings.click("account-remove-alice");
    assert!(settings.asking());
    settings.cancel();
    assert_eq!(settings.script.count::<calls::RemoveAccount>(), 0);
    assert!(settings.shows("account-remove-alice"));
    settings.click("account-remove-alice");
    settings.confirm("Disconnect");
    assert_eq!(settings.script.count::<calls::RemoveAccount>(), 1);
    assert!(!settings.shows("account-remove-alice"));
    assert_eq!(
        settings.label("accounts-connect").as_deref(),
        Some("Connect my account")
    );
}

#[gpui_kit::test]
fn chesscom_players_are_added_and_removed(cx: &mut gpui_kit::TestAppContext) {
    let players = Arc::new(Mutex::new(Vec::<ChesscomAccount>::new()));
    let mut settings = open_with(cx, |script| {
        let (read, add, remove) = (players.clone(), players.clone(), players.clone());
        script
            .on::<calls::ChesscomAccounts>(move |_| Ok(read.lock().unwrap().clone()))
            .on::<calls::AddChesscomAccount>(move |call| {
                let mut players = add.lock().unwrap();
                players.push(ChesscomAccount {
                    username: call.username.into_string(),
                    added_at: 0,
                    last_synced_at: Some(0),
                });
                Ok(players.clone())
            })
            .on::<calls::RemoveChesscomAccount>(move |call| {
                let mut players = remove.lock().unwrap();
                players.retain(|player| player.username != call.username.as_str());
                Ok(players.clone())
            });
    });
    settings.show(Section::Accounts);
    assert!(!settings.enabled("chesscom-add"), "nothing typed");
    let page = settings.page.clone();
    settings.app.with_window(|window, cx| {
        let input = page.read(cx).chesscom_input.clone();
        input.update(cx, |input, cx| input.set_value("hikaru", window, cx));
    });
    assert!(settings.enabled("chesscom-add"));
    settings.click("chesscom-add");
    assert_eq!(settings.script.count::<calls::AddChesscomAccount>(), 1);
    assert!(settings.shows("chesscom-remove-hikaru"));
    let typed = settings
        .app
        .cx()
        .update(|cx| page.read(cx).chesscom_input.read(cx).value().to_string());
    assert_eq!(typed, "", "the field is emptied once added");
    settings.click("chesscom-remove-hikaru");
    settings.cancel();
    assert!(settings.shows("chesscom-remove-hikaru"));
    settings.click("chesscom-remove-hikaru");
    settings.confirm("Remove");
    assert_eq!(settings.script.count::<calls::RemoveChesscomAccount>(), 1);
    assert!(!settings.shows("chesscom-remove-hikaru"));
}

#[gpui_kit::test]
fn a_failed_sign_in_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script.fail::<calls::ConnectLichess>("The browser was closed.");
    });
    settings.show(Section::Accounts);
    let before = settings.notifications();
    settings.click("accounts-connect");
    assert_eq!(settings.notifications(), before + 1);
    assert!(settings.enabled("accounts-connect"));
    assert_eq!(
        settings.label("accounts-connect").as_deref(),
        Some("Connect my account")
    );
}

#[gpui_kit::test]
fn lichess_settings_are_applied_once_confirmed(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = with_alice(cx, |script| {
        script.answer::<calls::AccountPreferences>(Reply::Done(LichessPreferences {
            board_theme: Some("blue".into()),
            zen: Some(1),
            ..LichessPreferences::default()
        }));
    });
    let before = settings.settings().frontend;
    assert_ne!(before.board_theme, "blue");
    settings.click("account-prefs-alice");
    assert!(settings.asking());
    settings.cancel();
    assert_eq!(settings.settings().frontend, before);
    settings.click("account-prefs-alice");
    settings.confirm("Apply");
    let after = settings.settings().frontend;
    assert_eq!(after.board_theme, "blue");
    assert!(after.zen_mode);

    let notes = settings.notifications();
    settings.click("account-prefs-alice");
    assert!(!settings.asking());
    assert_eq!(settings.notifications(), notes + 1, "already match Lichess");
}

#[gpui_kit::test]
fn reading_lichess_settings_without_permission_asks_to_reconnect(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut settings = with_alice(cx, |script| {
        script.answer::<calls::AccountPreferences>(Reply::NeedsReconnect);
    });
    let before = settings.settings();
    let notes = settings.notifications();
    settings.click("account-prefs-alice");
    assert!(!settings.asking());
    assert_eq!(settings.notifications(), notes + 1);
    assert_eq!(settings.settings(), before);
}

#[gpui_kit::test]
fn kid_mode_turns_on_on_lichess(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = with_alice(cx, |script| {
        script.answer::<calls::SetAccountKid>(Reply::Done(true));
    });
    assert_eq!(settings.checked("account-kid-alice"), Some(false));
    settings.click("account-kid-alice");
    let calls = settings.script.calls::<calls::SetAccountKid>();
    assert_eq!(calls.len(), 1);
    assert_eq!(settings.checked("account-kid-alice"), Some(true));
}

#[gpui_kit::test]
fn the_account_playing_online_is_chosen(cx: &mut gpui_kit::TestAppContext) {
    let accounts = Arc::new(Mutex::new(vec![
        account("alice", true),
        account("bob", true),
    ]));
    let mut settings = open_with(cx, |script| accounts_core(script, &accounts));
    settings.show(Section::Accounts);
    assert!(!settings.shows("account-activate-alice"), "alice plays");
    assert!(settings.shows("account-activate-bob"));
    settings.click("account-activate-bob");
    assert!(settings.shows("account-activate-alice"));
    assert!(!settings.shows("account-activate-bob"), "bob plays");
}
