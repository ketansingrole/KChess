use kchess_contracts::calls;
use kchess_ui_app::core::{AppCore, ClientEvent};

use super::open;

#[gpui_kit::test]
fn a_reconnect_restarts_the_search_once(cx: &mut gpui_kit::TestAppContext) {
    let mut board = open(cx);
    board.settle();
    let before = board.script.count::<calls::StartAnalysis>();
    assert!(before > 0, "the page searched when it opened");
    board.app.with_window(|_, cx| {
        let events = cx.global::<AppCore>().events.clone();
        events.update(cx, |_, cx| cx.emit(ClientEvent::Reconnected));
    });
    board.settle();
    assert_eq!(board.script.count::<calls::StartAnalysis>(), before + 1);
}
