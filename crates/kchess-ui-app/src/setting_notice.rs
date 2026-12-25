use gpui_kit::{App, SharedString, Window};
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;

struct SettingNotice;

#[doc(hidden)]
pub const UNDO: &str = "undo-setting";

pub fn offer(
    title: impl Into<SharedString>,
    undo: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let note = Notice::new().title(title).id::<SettingNotice>();
    let note =
        kchess_ui::widgets::action_notification(note, UNDO, text::services::UNDO.as_str(), undo)
            .autohide(true);
    window.push_notice(note, cx);
}

pub fn switched(name: &str, on: bool) -> String {
    if on {
        text::app::switched_on(name)
    } else {
        text::app::switched_off(name)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_switched_setting_says_so_in_the_chosen_language() {
        use kchess_ui::text::{Language, use_language_on_this_thread};
        let said = |language| {
            use_language_on_this_thread(Some(language));
            [
                super::switched("Engine", true),
                super::switched("Engine", false),
            ]
        };
        let (english, german) = (said(Language::English), said(Language::German));
        use_language_on_this_thread(None);
        assert_eq!(english, ["Engine on", "Engine off"]);
        assert_eq!(german, ["Engine: ein", "Engine: aus"]);
    }
}
