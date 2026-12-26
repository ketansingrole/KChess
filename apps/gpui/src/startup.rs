use crate::theme::font;
use gpui_kit::component::{ActiveTheme as _, v_flex};
use gpui_kit::*;
use kchess_contracts::types::{CustomThemeReport, Library, Settings};
use kchess_ui::space;
use kchess_ui::text;

use crate::core::AppCore;
use crate::theme::font::TextRole as _;
use kchess_contracts::{CoreError, calls};

pub(crate) fn init(cx: &mut App) {
    gpui_kit::init(cx);
    kchess_ui::direction::follow_language(cx);
    crate::pages::register_pages(cx);
    crate::menu::init(cx);
    crate::help::init(cx);
    crate::notifications::init(cx);
}

pub(crate) struct Started;

impl Global for Started {}

pub(crate) struct Profile {
    pub settings: Settings,
    pub library: Library,
    pub themes: Result<CustomThemeReport, CoreError>,
    pub view_preferences: Result<kchess_contracts::types::ViewPreferences, CoreError>,
}

fn check_later(cx: &App) -> impl Future<Output = Result<Profile, String>> + 'static + use<> {
    let bridge = cx.global::<AppCore>().bridge.clone();
    async move {
        let settings = bridge
            .request(calls::DesktopSettings {})
            .await
            .map_err(|cause| cause.message)?;
        let (library, themes, view_preferences) = futures::join!(
            bridge.request(calls::Library {}),
            bridge.request(calls::CustomThemes {}),
            bridge.request(calls::ViewPreferences {}),
        );
        Ok(Profile {
            settings,
            library: library.map_err(|cause| cause.message)?,
            themes,
            view_preferences,
        })
    }
}

pub(crate) fn start(cx: &mut App) {
    crate::launch::checking(true, cx);
    let checked = check_later(cx);
    cx.spawn(async move |cx| {
        let checked = checked.await;
        cx.update(|cx| {
            crate::launch::checking(false, cx);
            match checked {
                Ok(profile) => crate::start_models(profile, cx),
                Err(message) => show(message, cx),
            }
        });
    })
    .detach();
}

fn show(message: String, cx: &mut App) {
    crate::log::write(
        kchess_contracts::Level::Error,
        "app",
        &format!("Loading the library failed: {message}"),
    );
    crate::launch::present(
        cx,
        crate::launch::options,
        move |_, cx| {
            cx.new(|_| StartupScreen {
                error: message.into(),
                checking: None,
            })
        },
        |_, _| {},
    );
}

struct StartupScreen {
    error: SharedString,
    checking: Option<Task<()>>,
}

impl StartupScreen {
    fn retry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking.is_some() {
            return;
        }
        let checked = check_later(cx);
        self.checking = Some(cx.spawn_in(window, async move |this, cx| {
            let checked = checked.await;
            this.update_in(cx, |this, _, cx| {
                this.checking = None;
                match checked {
                    Ok(profile) => {
                        cx.defer(move |cx| crate::start_models(profile, cx));
                    }
                    Err(message) => {
                        this.error = message.into();
                        cx.notify();
                    }
                }
            })
            .ok();
        }));
        cx.notify();
    }
}

impl Render for StartupScreen {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let content = v_flex()
            .flex_1()
            .w_full()
            .items_center()
            .justify_center()
            .gap(space::M)
            .p(space::XXL)
            .child(img("icon-splash.png").size(px(72.)))
            .child(
                div()
                    .text_heading()
                    .child(text::app::KCHESS_COULD_NOT_START),
            )
            .child(
                div()
                    .max_w(px(420.))
                    .text_center()
                    .text_size(font::LARGE)
                    .text_color(theme.muted_foreground)
                    .child(self.error.clone()),
            )
            .child(
                crate::widgets::try_again("startup-retry")
                    .loading(self.checking.is_some())
                    .on_click(cx.listener(|this, _, window, cx| this.retry(window, cx))),
            );
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(kchess_ui_nav::shell::title_bar(cx))
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::{check_later, init};
    use kchess_contracts::calls;
    use kchess_contracts::types::Library;

    #[gpui_kit::test]
    async fn an_unreadable_profile_is_reported_and_never_replaced_by_defaults(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            kchess_ui_app::scripted::start(cx)
        });
        script.fail::<calls::DesktopSettings>("The settings file is locked");
        let settings = cx.update(|cx| check_later(cx)).await;
        assert_eq!(
            settings.err().as_deref(),
            Some("The settings file is locked")
        );
        assert_eq!(script.count::<calls::Library>(), 0);

        script.answer::<calls::DesktopSettings>(kchess_contracts::defaults::default_settings());
        script.fail::<calls::Library>("The library is locked");
        script.fail::<calls::CustomThemes>("No themes");
        script.fail::<calls::ViewPreferences>("No preferences");
        let library = cx.update(|cx| check_later(cx)).await;
        assert_eq!(library.err().as_deref(), Some("The library is locked"));

        script.answer::<calls::Library>(Library::default());
        let profile = cx.update(|cx| check_later(cx)).await;
        assert!(
            profile.is_ok_and(|profile| {
                profile.themes.is_err() && profile.view_preferences.is_err()
            })
        );
    }

    #[gpui_kit::test]
    fn a_new_app_builds_its_menus_and_quick_pick_with_no_other_test_before_it(
        cx: &mut gpui_kit::TestAppContext,
    ) {
        cx.update(|cx| {
            init(cx);
            assert!(!crate::pages::places(cx).is_empty());
            assert!(crate::pages::opened_by(crate::pages::Page::Settings, cx).is_some());
            assert!(!crate::shortcuts::groups(cx).is_empty());
        });
    }
}
