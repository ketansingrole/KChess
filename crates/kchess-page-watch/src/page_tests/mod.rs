mod lists;
use gpui_kit::Pixels;
use kchess_contracts::calls;
use kchess_contracts::types::{Account, AppData, BroadcastPage, EngineStatus, Reply};
use kchess_ui_app::core::{AppCore, ClientEvent, CoreEvent};
use kchess_ui_board::testing::Opened;
use kchess_ui_board::testing::{PageWindow, RecordingBoard, Started};
use serde_json::{Value, json};

use super::WatchPage;

mod broadcasts;
mod reconnect;
mod tv;

pub(super) struct Watch {
    driver: PageWindow<WatchPage>,
    board: RecordingBoard,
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
    Watch { driver, board }
}

impl Watch {
    pub(super) fn emit(&mut self, event: CoreEvent) {
        self.in_window(move |_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Event(event)));
        });
    }

    pub(super) fn tab(&mut self, tab: super::Tab) {
        self.on_page(|page, window, cx| page.choose_tab(tab, window, cx));
    }

    pub(super) fn covers_shown(&mut self) -> usize {
        let asked = self.script.calls::<calls::LichessPicture>();
        self.in_window(|_, cx| {
            let covers = crate::remote_image::handle(cx).read(cx);
            asked
                .iter()
                .filter_map(|call| call[0].as_str())
                .filter(|url| covers.get(url).is_some())
                .count()
        })
    }

    pub(super) fn reconnect(&mut self) {
        self.in_window(|_, cx| {
            let events = cx.global::<AppCore>().events.clone();
            events.update(cx, |_, cx| cx.emit(ClientEvent::Reconnected));
        });
    }

    pub(super) fn watched(&self) -> Vec<Value> {
        self.script
            .calls::<calls::Watch>()
            .into_iter()
            .map(|args| args[0].clone())
            .collect()
    }

    pub(super) fn last_watched(&self) -> Value {
        self.watched().pop().expect("a watch asked for")
    }

    pub(super) fn opened_on_board(&self) -> std::cell::Ref<'_, Vec<Opened>> {
        self.board.opened()
    }

    pub(super) fn reveal(&mut self, id: impl Into<gpui_kit::ElementId>) {
        use gpui_kit::test::TestWindowExt as _;
        use gpui_kit::{InputEvent as _, Modifiers, ScrollDelta, ScrollEvent, point, px};
        let id = id.into();
        for _ in 0..40 {
            let over = self.drawn(|window, _| {
                let height = window.viewport_size().height;
                let bounds = window.try_find(id.clone())?.bounds();
                (bounds.bottom() > height).then(|| {
                    point(
                        bounds.origin.x + px(4.),
                        bounds.origin.y.min(height - px(4.)),
                    )
                })
            });
            let Some(over) = over else {
                return;
            };
            self.in_window(|window, cx| {
                let event = ScrollEvent {
                    position: over,
                    delta: ScrollDelta::Pixels(point(px(0.), px(-200.))),
                    modifiers: Modifiers::default(),
                    touch_phase: gpui_kit::TouchPhase::Moved,
                    source: Default::default(),
                }
                .to_platform_input();
                window.dispatch_event(event, cx);
            });
        }
        panic!("{id:?} never came into the window");
    }

    pub(super) fn own_game(&mut self, busy: bool) {
        self.app.cx().update(|cx| {
            kchess_ui_board::live_game::handle(cx).update(cx, |live, cx| {
                live.set(
                    busy.then_some(kchess_ui_board::live_game::Pause::LiveGame),
                    busy,
                    cx,
                )
            })
        });
        self.settle();
    }
}

pub(super) fn player(name: &str) -> Value {
    json!({ "name": name })
}

pub(super) fn frame(session: u64, game: &str, fields: Value) -> CoreEvent {
    let mut frame = json!({
        "session": session, "source": "tv", "channel": "blitz", "gameId": game,
        "white": { "name": "Alice", "rating": 2500 }, "black": { "name": "Bob", "title": "GM" },
        "orientation": "white",
        "fen": "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
        "lastMove": "e7e5", "variant": "standard", "speed": "blitz", "rated": true,
        "clock": { "initial": 180, "increment": 2 }, "whiteClock": 170.0, "blackClock": 175.0,
        "finished": false,
        "startFen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        "moves": ["e2e4", "e7e5"],
    });
    for (key, value) in fields.as_object().expect("fields") {
        frame[key] = value.clone();
    }
    CoreEvent::WatchFrame(Box::new(from(frame)))
}

pub(super) fn live_game(id: &str, white: &str, black: &str) -> Value {
    json!({
        "id": id, "white": player(white), "black": player(black), "variant": "standard",
        "speed": "blitz", "finished": false,
        "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1", "lastMove": "e2e4",
    })
}

pub(super) fn open(cx: &mut gpui_kit::TestAppContext) -> Watch {
    let mut page = open_with(cx, &[], |_| {});
    page.show();
    page
}
