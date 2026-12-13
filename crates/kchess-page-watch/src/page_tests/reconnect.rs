use kchess_contracts::calls;
use kchess_ui_app::core::{AppCore, ClientEvent};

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
