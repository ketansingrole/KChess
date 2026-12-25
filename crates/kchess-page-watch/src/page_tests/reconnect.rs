use kchess_contracts::calls;
use kchess_ui_app::core::{AppCore, ClientEvent};

use super::super::Tab;
use super::open_with;

#[gpui_kit::test]
fn a_reconnect_watches_the_same_game_again_once(cx: &mut gpui_kit::TestAppContext) {
    let mut watch = open_with(cx, &[], |_| {});
    watch.show();
    watch.settle();
    let before = watch.script.count::<calls::Watch>();
    assert!(before > 0, "the page watched a channel when it opened");
    watch.in_window(|_, cx| {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| cx.emit(ClientEvent::Reconnected));
    });
    watch.settle();
    assert_eq!(watch.script.count::<calls::Watch>(), before + 1);
}

#[gpui_kit::test]
fn a_reconnect_behind_another_page_opens_no_streams(cx: &mut gpui_kit::TestAppContext) {
    let mut watch = open_with(cx, &["dave"], |script| {
        script
            .fail::<calls::Presence>("not asked about")
            .answer::<calls::WatchPlayersGames>(7)
            .answer::<calls::WatchGames>(8);
    });
    watch.show();
    watch.tab(Tab::Friends);
    watch.on_page(|page, _, cx| page.add_board("daveerin".into(), cx));
    let opened = |watch: &super::Watch| {
        (
            watch.script.count::<calls::WatchPlayersGames>(),
            watch.script.count::<calls::WatchGames>(),
        )
    };
    for (tab, streams) in [(Tab::Friends, (1, 0)), (Tab::Boards, (0, 1))] {
        watch.tab(tab);
        let shown = opened(&watch);
        watch.on_page(|page, _, cx| page.hidden(cx));
        watch.reconnect();
        assert_eq!(opened(&watch), shown);

        watch.show();
        watch.settle();
        let back = (shown.0 + streams.0, shown.1 + streams.1);
        assert_eq!(opened(&watch), back);
        watch.reconnect();
        assert_eq!(opened(&watch), (back.0 + streams.0, back.1 + streams.1));
    }
}
