use gpui_kit::Pixels;
use kchess_contracts::calls;
use kchess_contracts::types::{Account, AppData, BroadcastPage, EngineStatus, Reply};
use kchess_ui_app::core::{AppCore, ClientEvent, CoreEvent};
use kchess_ui_board::testing::{PageWindow, RecordingBoard, Started};
use serde_json::{Value, json};

use super::WatchPage;

mod broadcasts;
mod reconnect;
mod tv;

pub(super) struct Watch {
    driver: PageWindow<WatchPage>,
    _board: RecordingBoard,
}

impl std::ops::Deref for Watch {
    type Target = PageWindow<WatchPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Watch {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

pub(super) fn from<T: serde::de::DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("a fixture the contract reads")
}

pub(super) fn channel(key: &str, label: &str, name: Option<&str>) -> Value {
    let mut channel =
        json!({ "key": key, "label": { "id": "said-data", "args": { "text": label } } });
    if let Some(name) = name {
        channel["player"] = json!({ "name": name, "title": "GM", "rating": 2800 });
    }
    channel
}

fn script_defaults(script: &kchess_ui_app::scripted::Script) {
    let engine: EngineStatus = from(json!({
        "ready": true, "path": "", "bundled": true, "canDownload": false,
        "managed": { "installed": false, "path": "" },
    }));
    script
        .answer::<calls::SetViewPreference>(())
        .answer::<calls::EngineStatus>(engine)
        .answer::<calls::TvChannels>(from(json!([
            channel("bullet", "Bullet", Some("Speedy")),
            channel("blitz", "Blitz", Some("Blitzer")),
            channel("atomic", "Atomic", None),
        ])))
        .answer::<calls::TvChannelGames>(Vec::new())
        .answer::<calls::Watch>(1)
        .answer::<calls::StopWatching>(())
        .answer::<calls::StopGames>(())
        .answer::<calls::Crosstable>(from(json!({ "users": {}, "nbGames": 0 })))
        .answer::<calls::GameChat>(Vec::new())
        .answer::<calls::Broadcasts>(Vec::new())
        .answer::<calls::BroadcastAlerts>(Vec::new())
        .answer::<calls::OfficialBroadcasts>(Vec::new())
        .answer::<calls::UserBroadcasts>(BroadcastPage::default())
        .answer::<calls::MyBroadcastRounds>(Reply::Done(Vec::new()))
        .answer::<calls::StopAnalysis>(())
        .answer::<calls::LiveStreamers>(Vec::new())
        .answer::<calls::CurrentSimuls>(Vec::new());
}

pub(super) fn accounts(cx: &mut gpui_kit::App, followed: &[&str], me: Option<&str>) {
    let settings = kchess_contracts::defaults::default_settings().core();
    let account = |username: &str, connected: bool| Account {
        username: username.into(),
        connected,
        last_synced_at: None,
        synced_play_time: None,
        game_alerts: true,
    };
    let accounts = followed
        .iter()
        .map(|name| account(name, false))
        .chain(me.map(|name| account(name, true)))
        .collect();
    kchess_ui_app::accounts::handle(cx).update(cx, |held, cx| {
        held.data = Some(AppData {
            settings,
            accounts,
            game_count: 0,
        });
        cx.notify();
    });
}

pub(super) fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    followed: &[&str],
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Watch {
    let (mut app, scripted) = Started::scripted(cx);
    script_defaults(&scripted);
    script(&scripted);
    let followed: Vec<String> = followed.iter().map(|name| name.to_string()).collect();
    let board = app.with_window(|_, cx| {
        let followed: Vec<&str> = followed.iter().map(String::as_str).collect();
        accounts(cx, &followed, None);
        RecordingBoard::install(cx)
    });
    app.cx().run_until_parked();
    let driver = PageWindow::open(app, scripted, size(), WatchPage::new);
    Watch {
        driver,
        _board: board,
    }
}

impl Watch {
    pub(super) fn emit(&mut self, event: CoreEvent) {
        self.in_window(move |_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
        });
    }

    pub(super) fn tab(&mut self, tab: super::Tab) {
        self.on_page(|page, window, cx| page.show_tab(tab, window, cx));
    }
}
