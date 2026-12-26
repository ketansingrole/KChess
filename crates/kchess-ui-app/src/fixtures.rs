use gpui_kit::App;
use kchess_contracts::types::{
    Account, AppData, DatabaseInfo, DatabaseSource, EngineManaged, EngineStatus,
};

pub fn account(username: &str, connected: bool) -> Account {
    Account {
        username: username.into(),
        connected,
        last_synced_at: None,
        synced_play_time: None,
        game_alerts: true,
    }
}

pub fn app_data(accounts: Vec<Account>) -> AppData {
    AppData {
        settings: kchess_contracts::defaults::default_settings().core(),
        accounts,
        game_count: 0,
    }
}

pub fn signed_in(usernames: &[impl AsRef<str>]) -> AppData {
    let accounts = usernames
        .iter()
        .map(|username| account(username.as_ref(), true));
    app_data(accounts.collect())
}

pub fn hold_accounts(data: AppData, cx: &mut App) {
    crate::accounts::handle(cx).update(cx, |accounts, cx| {
        accounts.data = Some(data);
        cx.notify();
    });
}

pub fn database(id: &str, name: &str, source: DatabaseSource, games: u64) -> DatabaseInfo {
    DatabaseInfo {
        id: id.into(),
        name: name.into(),
        source,
        games,
        bytes: games * 1024,
        updated_at: 0,
        index_depth: 0,
        attribution: None,
        player: None,
        lichess_rating: None,
    }
}

pub fn engine_status(ready: bool) -> EngineStatus {
    EngineStatus {
        ready,
        path: String::new(),
        bundled: true,
        managed: EngineManaged {
            installed: false,
            path: String::new(),
            version: None,
            bytes: 0,
        },
        can_download: false,
        identity: ready.then(|| "stockfish".into()),
    }
}
