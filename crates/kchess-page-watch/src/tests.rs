
use super::Tab;
use super::ViewPreference;
use super::WatchPage;
use kchess_ui_nav::page::PageTab as _;
use kchess_ui_nav::page::PageView as _;


#[gpui_kit::test]
fn other_pages_open_watch_at_what_they_asked(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let mut app = kchess_ui_board::testing::Started::new(cx);
    let (page, shell) = app.with_window(|window, cx| {
        let page = cx.new(|cx| WatchPage::new(window, cx));
        let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        (page, shell)
    });
    let channel = app.with_window(|window, cx| {
        super::open_channel("blitz".into(), window, cx);
        crate::prefs::get(cx)
            .watch_channel
            .clone()
            .unwrap_or_default()
    });
    assert_eq!(channel, "blitz");
    let tab = app.with_window(|window, cx| {
        super::watch_game("g1", window, cx);
        page.read(cx).tab
    });
    assert_eq!(tab, Tab::Friends);
    let tab = app.with_window(|window, cx| {
        let link = crate::game::BroadcastLink::Tour("abcdEFGH".into());
        super::open_broadcast(link, window, cx);
        page.read(cx).tab
    });
    assert_eq!(tab, Tab::Broadcasts);
    assert_eq!(*shell.opened.borrow(), ["Watch"; 3]);

    let tab = app.with_window(|window, cx| {
        let link = kchess_ui_nav::link::Link::WatchGame("g2".into());
        kchess_ui_nav::link::follow(link, window, cx);
        page.read(cx).tab
    });
    assert_eq!(tab, Tab::Friends);
    assert_eq!(
        shell.opened.borrow().last().map(String::as_str),
        Some(r#"Watch:WatchGame("g2")"#)
    );
    let places = app.with_window(|_, cx| WatchPage::places(cx).len());
    assert_eq!(places, Tab::ALL.len());
}

fn lichess() -> kchess_testkit::Server {
    kchess_testkit::Server::start(|request, out| match request.path() {
        "/api/broadcast/search" => kchess_testkit::json(
            out,
            200,
            &serde_json::json!({ "currentPageResults": [
                { "tour": { "id": "tourid01", "name": "Open" }, "round": null }
            ] }),
        ),
        "/api/broadcast/tourid01" => kchess_testkit::json(
            out,
            200,
            &serde_json::json!({
                "tour": { "id": "tourid01", "name": "Open" },
                "rounds": [{ "id": "roundid1", "name": "Round 1", "finished": true }],
                "defaultRoundId": "roundid1"
            }),
        ),
        _ => kchess_testkit::respond(out, 500, "text/plain", b""),
    })
    .expect("a stand-in Lichess")
}

#[gpui_kit::test]
fn a_dropped_feed_offers_try_again_beside_why(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    use gpui_kit::test::TestWindowExt as _;
    let mut app = kchess_ui_board::testing::Started::new(cx);
    let window = app.cx().add_window(WatchPage::new);
    window
        .update(app.cx(), |page, _, cx| {
            page.tab = Tab::Friends;
            page.target = Some(super::Target::Game("g1".into()));
            page.phase = Some(super::WatchPhase::Error);
            page.error = Some("The game's feed stopped.".into());
            cx.notify();
        })
        .expect("the window");
    let (message, retry) = app
        .cx()
        .update_window(window.into(), |_, window, cx| {
            window.render_frame(cx);
            (
                window.find("watch-error").bounds(),
                window.find("watch-retry").bounds(),
            )
        })
        .expect("the window");
    assert!(
        retry.top() >= message.top() && retry.bottom() <= message.bottom(),
        "Try again {retry:?} is not on the message's line {message:?}"
    );
}

#[gpui_kit::test]
fn channels_that_fail_to_load_show_and_log_why(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let server = lichess();
    let mut app =
        kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
    let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
    let before = kchess_ui_app::tests::logged_in("watch");
    app.with_window(|_, cx| page.update(cx, |page, cx| page.load_channels(cx)));
    app.wait_for("the failure logged", |_, _| {
        kchess_ui_app::tests::logged_in("watch") > before
    });
    app.wait_for("the failure shown", |_, cx| {
        page.read(cx).channels_error.is_some()
    });
}

#[gpui_kit::test]
fn an_earlier_channel_list_does_not_replace_a_later_one(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let asked = Arc::new(AtomicUsize::new(0));
    let server = {
        let asked = Arc::clone(&asked);
        kchess_testkit::Server::start(move |request, out| match request.path() {

            "/api/tv/channels" => {
                let name = if asked.fetch_add(1, Ordering::SeqCst) == 0 {
                    "Old"
                } else {
                    "New"
                };
                kchess_testkit::json(
                    out,
                    200,
                    &serde_json::json!({ "blitz": { "user": { "name": name } } }),
                )
            }
            _ => kchess_testkit::respond(out, 500, "text/plain", b""),
        })
        .expect("a stand-in Lichess")
    };
    let mut app =
        kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
    let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
    let early = app.with_window(|_, cx| {
        cx.global::<super::AppCore>()
            .bridge
            .hold(<super::calls::TvChannels as kchess_contracts::calls::CoreCall>::METHOD)
    });
    app.with_window(|_, cx| page.update(cx, |page, cx| page.load_channels(cx)));
    app.wait_for("the first list asked for", |_, _| {
        early.held() == 1 && asked.load(Ordering::SeqCst) == 1
    });
    early.stop_holding();
    app.with_window(|_, cx| page.update(cx, |page, cx| page.load_channels(cx)));
    let blitz = |cx: &gpui_kit::App| {
        page.read(cx)
            .channels
            .iter()
            .find(|channel| channel.key == "blitz")
            .and_then(|channel| channel.player.as_ref())
            .map(|player| player.name.clone())
    };
    app.wait_for("the later list", |_, cx| {
        blitz(cx).as_deref() == Some("New")
    });

    let waiting = |cx: &gpui_kit::App| cx.global::<super::AppCore>().bridge.waiting();
    let mut broke = false;
    app.wait_for("the earlier read cancelled", |_, cx| {
        broke |= blitz(cx).as_deref() != Some("New");
        broke || waiting(cx) == 0
    });

    early.release();
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.cx().run_until_parked();
        app.with_window(|_, cx| broke |= blitz(cx).as_deref() != Some("New"));
    }
    let shown = app.with_window(|_, cx| blitz(cx));
    assert!(
        !broke && shown.as_deref() == Some("New"),
        "the earlier list was shown"
    );
}

#[gpui_kit::test]
fn watching_a_game_points_the_page_at_it(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let server = lichess();
    let mut app =
        kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
    let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
    let (target, pending) = app.with_window(|_, cx| {
        page.update(cx, |page, cx| {
            page.watch(super::Target::Game("g1".into()), cx);
            (
                matches!(&page.target, Some(super::Target::Game(id)) if id == "g1"),
                page.pending == Some(super::Pending::Watch),
            )
        })
    });
    assert!(target && pending);
}

#[gpui_kit::test]
fn presence_that_fails_to_load_shows_and_logs_why(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let server = lichess();
    let mut app =
        kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
    app.with_account("bob", false);
    let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
    let before = kchess_ui_app::tests::logged_in("watch");
    app.with_window(|_, cx| page.update(cx, |page, cx| page.refresh_presence(cx)));
    app.wait_for("the failure logged", |_, _| {
        kchess_ui_app::tests::logged_in("watch") > before
    });
    app.wait_for("the failure shown", |_, cx| {
        page.read(cx).presence_error.is_some()
    });
}

#[gpui_kit::test]
fn broadcasts_load_search_and_open(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let server = lichess();
    let mut app =
        kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
    let page = app.with_window(|window, cx| cx.new(|cx| WatchPage::new(window, cx)));
    let before = kchess_ui_app::tests::logged_in("watch");
    app.with_window(|_, cx| page.update(cx, |page, cx| page.broadcasts.load(cx)));
    app.wait_for("the failure logged", |_, _| {
        kchess_ui_app::tests::logged_in("watch") > before
    });
    app.wait_for("the failure shown", |_, cx| {
        page.read(cx).broadcasts.loading.error().is_some()
    });

    app.with_window(|window, cx| {
        let query = page.read(cx).broadcasts.query.clone();
        query.update(cx, |query, cx| query.set_value("open", window, cx));
        page.update(cx, |page, cx| page.search(cx));
    });
    app.wait_for("the results shown", |_, cx| {
        page.read(cx).broadcasts.results.len() == 1
    });

    app.with_window(|window, cx| {
        page.update(cx, |page, cx| {
            page.open_tour_at("tourid01".into(), None, String::new(), window, cx)
        })
    });
    app.wait_for("the round opened", |_, cx| {
        page.read(cx).broadcast_round() == "roundid1"
    });
    let tour = app.with_window(|_, cx| page.read(cx).broadcasts.tour.is_some());
    assert!(tour);
    let toolbar = app.with_window(|_, cx| {
        let palette = *cx.global::<crate::theme::Palette>();
        page.update(cx, |page, cx| {
            page.broadcasts_toolbar(cx, &palette).is_some()
        })
    });
    assert!(toolbar, "an open tour has its toolbar");
}

#[gpui_kit::test]
fn broadcasts_show_their_covers(cx: &mut gpui_kit::TestAppContext) {
    const NEW: &str =
        "https://image.lichess.org/display?fmt=webp&h=400&op=thumbnail&path=new.png&w=800&sig=0f0e";
    const OLD: &str =
        "https://image.lichess1.org/display?h=400&op=thumbnail&path=old.png&w=800&sig=9ff3";
    const REFUSED: &str = "https://image.lichess.org/display?path=refused.png";

    const PNG: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    let tour = |id: &str, image: &str| {
        serde_json::json!({
            "tour": { "id": id, "name": format!("Open {id}"), "image": image },
            "round": { "id": "roundid1", "name": "Round 1", "ongoing": true }
        })
    };
    let listing = serde_json::json!({
        "active": [tour("tourid01", NEW), tour("tourid02", OLD), tour("tourid03", REFUSED)],
        "upcoming": [],
        "past": { "currentPageResults": [] }
    });
    let server = kchess_testkit::Server::start(move |request, out| {
        match (request.path(), request.query("path").as_deref()) {
            ("/api/broadcast/top", _) => kchess_testkit::json(out, 200, &listing),
            ("/display", Some("new.png")) => {
                kchess_testkit::respond(out, 200, "image/png", PNG)
            }

            ("/display", Some("old.png")) => {
                let head = kchess_testkit::sized_head(
                    301,
                    &[(
                        "Location",
                        "https://image.lichess.org/display?h=400&op=thumbnail&path=new.png&w=800&sig=9ff3",
                    )],
                    0,
                );
                std::io::Write::write_all(out, head.as_bytes())
            }

            ("/display", Some("refused.png")) => kchess_testkit::respond(
                out,
                403,
                "text/html; charset=UTF-8",
                b"<!DOCTYPE html><html></html>",
            ),
            _ => kchess_testkit::respond(out, 404, "text/plain", b""),
        }
    })
    .expect("a stand-in Lichess");
    let mut app =
        kchess_ui_board::testing::Started::with_lichess(cx, Some(server.base().to_string()));
    let before = kchess_ui_app::tests::logged_in("app");
    let window = app.cx().add_window(WatchPage::new);
    window
        .update(app.cx(), |page, _, cx| {
            page.tab = Tab::Broadcasts;
            page.broadcasts.load(cx);
        })
        .expect("the window");
    let covers = app.with_window(|_, cx| crate::remote_image::handle(cx));

    app.wait_for("the covers", |_, cx| {
        window.update(cx, |_, window, _| window.refresh()).ok();
        let covers = covers.read(cx);
        use crate::remote_image::probe::{arrived, failed};
        arrived(covers, NEW) && arrived(covers, OLD) && failed(covers, REFUSED)
    });
    app.wait_for("the refusal logged", |_, _| {
        kchess_ui_app::tests::logged_in("app") > before
    });
}

#[gpui_kit::test]
fn watch_follows_the_live_game(cx: &mut gpui_kit::TestAppContext) {
    let mut app = kchess_ui_board::testing::Started::new(cx);
    app.wait_for_engine_help();
    let read = |app: &mut kchess_ui_board::testing::Started| {
        app.with_window(|_, cx| {
            (
                crate::broadcast_engine::assistance(cx),
                crate::broadcasts::grid_evaluations(cx),
                WatchPage::playing_own_game(cx),
            )
        })
    };
    let live = |app: &mut kchess_ui_board::testing::Started, allowed: bool, busy: bool| {
        app.with_window(|_, cx| {
            kchess_ui_board::live_game::handle(cx).update(cx, |live, cx| {
                live.set(
                    (!allowed).then_some(kchess_ui_board::live_game::Pause::LiveGame),
                    busy,
                    cx,
                )
            })
        })
    };
    assert_eq!(read(&mut app), (true, true, false), "no live game");
    app.with_window(|_, cx| {
        crate::prefs::init(cx);
        crate::prefs::set(cx, ViewPreference::BroadcastGridEvaluations(Some(false)));
    });
    assert_eq!(read(&mut app), (true, false, false), "the bars turned off");
    app.with_window(|_, cx| {
        crate::prefs::set(cx, ViewPreference::BroadcastGridEvaluations(Some(true)))
    });
    live(&mut app, false, true);
    assert_eq!(read(&mut app), (false, false, true), "a live game");
}
