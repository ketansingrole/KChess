use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::text;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui_kit::component::{ActiveTheme as _, TitleBar, WindowControlLabels, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::Appearance;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::theme::{DEFAULT_THEME, Palette, ThemeChoice};
use kchess_ui_nav::shell::TOPBAR_HEIGHT;

use crate::window_state::WindowState;

const LOOK_FILE: &str = "launch-look.json";
const LOOK_FILE_WRITING: &str = "launch-look.json.writing";

static BEGAN: OnceLock<Instant> = OnceLock::new();

pub(crate) fn mark_start() {
    BEGAN.get_or_init(Instant::now);
}

fn began() -> Instant {
    *BEGAN.get_or_init(Instant::now)
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Look {
    window: Option<WindowState>,
    appearance: Appearance,
    light: String,
    dark: String,
    sidebar: bool,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            window: None,
            appearance: Appearance::System,
            light: DEFAULT_THEME.into(),
            dark: DEFAULT_THEME.into(),
            sidebar: true,
        }
    }
}

impl Look {
    fn choice(&self) -> ThemeChoice {
        ThemeChoice {
            appearance: self.appearance,
            light: self.light.clone(),
            dark: self.dark.clone(),
            custom: Vec::new(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Launch {
    look: Look,
    window: Option<(AnyWindowHandle, WeakEntity<Content>)>,
    shown: Option<Duration>,
    ready: Option<Duration>,
    checking: bool,
}

impl Global for Launch {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Times {
    pub window: Option<Duration>,
    pub ready: Option<Duration>,
}

pub(crate) fn times(cx: &App) -> Times {
    let launch = cx.try_global::<Launch>();
    Times {
        window: launch.and_then(|launch| launch.shown),
        ready: launch.and_then(|launch| launch.ready),
    }
}

pub(crate) fn read_look(profile: &Path) -> Look {
    let read = std::fs::read_to_string(profile.join(LOOK_FILE)).ok();
    let mut look: Look = read
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    look.window = look.window.and_then(crate::window_state::usable);
    look
}

fn write_look(profile: &Path, look: &Look) -> std::io::Result<()> {
    let text = serde_json::to_string(look).map_err(std::io::Error::other)?;
    let writing = profile.join(LOOK_FILE_WRITING);
    std::fs::write(&writing, text)?;
    std::fs::rename(writing, profile.join(LOOK_FILE))
}

pub(crate) fn begin(data_dir: PathBuf, cx: &mut App) {
    let look = read_look(&data_dir);
    let opening = {
        let (layout, dir) = (crate::core::layout(cx), data_dir.clone());
        cx.background_spawn(async move { crate::core::open_profile(&layout, dir) })
    };
    begin_with(look, opening, cx, move |cx| {
        crate::core_ready(&data_dir, cx)
    });
}

pub(crate) fn begin_with(
    look: Look,
    opening: Task<Result<crate::core::Opened, String>>,
    cx: &mut App,
    ready: impl FnOnce(&mut App) + 'static,
) {
    cx.set_global(Launch {
        look,
        ..Launch::default()
    });
    if !crate::background::started_at_login() {
        show(cx);
    }
    cx.spawn(async move |cx| {
        let opened = opening.await;
        cx.update(|cx| match opened {
            Ok(opened) => {
                crate::core::install(opened, cx);
                ready(cx);
            }
            Err(message) => {
                crate::log::write(Level::Error, "app", &message);
                crate::explain_and_quit(message, cx);
            }
        });
    })
    .detach();
}

fn show(cx: &mut App) {
    present(
        cx,
        options,
        |window, cx| {
            let choice = cx.default_global::<Launch>().look.choice();
            kchess_ui::theme::apply(window, cx, &choice);
            cx.new(|_| Skeleton)
        },
        |window, cx| {
            cx.activate(true);
            after_next_frame(window, cx, |launch, at| launch.shown = Some(at));
        },
    );
}

pub(crate) fn reopen(cx: &mut App) {
    show(cx);
    let checking = cx
        .try_global::<Launch>()
        .is_some_and(|launch| launch.checking);
    if cx.has_global::<crate::core::AppCore>() && !checking {
        crate::startup::start(cx);
    }
}

pub(crate) fn checking(checking: bool, cx: &mut App) {
    cx.default_global::<Launch>().checking = checking;
}

pub(crate) fn options(cx: &mut App) -> WindowOptions {
    let saved = cx
        .try_global::<Launch>()
        .and_then(|launch| launch.look.window);
    let (bounds, _) = crate::window_state::bounds_for(saved, cx);
    crate::main_window_options_at(bounds)
}

struct Content(AnyView);

impl Render for Content {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

fn launching(cx: &App) -> Option<(AnyWindowHandle, Entity<Content>)> {
    let (window, content) = cx.try_global::<Launch>()?.window.as_ref()?;
    cx.windows()
        .contains(window)
        .then_some((*window, content.upgrade()?))
}

pub(crate) fn current(cx: &App) -> Option<AnyWindowHandle> {
    launching(cx).map(|(window, _)| window)
}

pub(crate) fn present<V: Render>(
    cx: &mut App,
    options: impl FnOnce(&mut App) -> WindowOptions,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static,
    then: impl FnOnce(AnyWindowHandle, &mut App) + 'static,
) {
    if let Some((handle, content)) = launching(cx) {
        let placed = handle.update(cx, |_, window, cx| {
            let view = build(window, cx);
            content.update(cx, |content, cx| {
                content.0 = view.into();
                cx.notify();
            });
        });
        match placed {
            Ok(()) => then(handle, cx),
            Err(cause) => crate::log::write(
                Level::Error,
                "app",
                &format!("The window could not show KChess: {cause}"),
            ),
        }
        return;
    }
    let options = options(cx);
    let opening = gpui_kit::open_window(options, cx, move |window, cx| {
        window.on_window_should_close(cx, should_close);
        let view = build(window, cx);
        cx.new(|_| Content(view.into()))
    });
    crate::when_open(opening, cx, move |opened, cx| match opened {
        Ok((window, content)) => {
            cx.default_global::<Launch>().window = Some((window, content.downgrade()));
            then(window, cx);
        }
        Err(cause) => {
            crate::log::write(
                Level::Error,
                "app",
                &format!("The window could not open: {cause}"),
            );
            cx.quit();
        }
    });
}

fn should_close(window: &mut Window, cx: &mut App) -> bool {
    if !cx.has_global::<crate::startup::Started>() || current(cx).is_some() {
        return true;
    }
    let handle = window.window_handle();
    cx.defer(move |cx| crate::menu::close_window(handle, cx));
    false
}

pub(crate) fn finish(window: AnyWindowHandle, cx: &mut App) {
    cx.default_global::<Launch>().window = None;
    after_next_frame(window, cx, |launch, at| {
        launch.ready.get_or_insert(at);
    });
}

fn after_next_frame(
    window: AnyWindowHandle,
    cx: &mut App,
    mark: impl FnOnce(&mut Launch, Duration) + 'static,
) {
    window
        .update(cx, |_, window, _| {
            window.on_next_frame(move |_, cx| {
                mark(cx.default_global::<Launch>(), began().elapsed());
                log_times(cx);
            });
        })
        .ok();
}

fn log_times(cx: &App) {
    let Times {
        window: Some(window),
        ready: Some(ready),
    } = times(cx)
    else {
        return;
    };
    crate::log::write(
        Level::Info,
        "diagnostics",
        &format!(
            "Launch: window drawn after {} ms, ready after {} ms",
            window.as_millis(),
            ready.as_millis()
        ),
    );
}

pub(crate) fn remember(window: Option<WindowState>, cx: &mut App) {
    cx.defer(move |cx| keep(window, cx));
}

fn keep(window: Option<WindowState>, cx: &mut App) {
    if !cx.has_global::<crate::settings::SettingsHandle>() {
        return;
    }
    let frontend = crate::settings::frontend(cx);
    let look = Look {
        window: window.or_else(|| crate::window_state::read(cx)),
        appearance: frontend.appearance,
        light: frontend.light_theme.clone(),
        dark: frontend.dark_theme.clone(),
        sidebar: crate::shell::sidebar_open(cx),
    };
    let launch = cx.default_global::<Launch>();
    if launch.look == look {
        return;
    }
    launch.look = look.clone();
    let Ok(profile) = crate::profile::data_dir() else {
        return;
    };
    cx.background_spawn(async move {
        if let Err(cause) = write_look(&profile, &look) {
            crate::log::write(
                Level::Warn,
                "app",
                &format!("Could not keep the window's look for the next launch: {cause}"),
            );
        }
    })
    .detach();
}

pub(crate) fn title_bar(cx: &App) -> TitleBar {
    TitleBar::new()
        .h(TOPBAR_HEIGHT)
        .bg(cx.theme().background)
        .border_color(cx.theme().border)
        .window_control_labels(WindowControlLabels {
            minimize: text::app::MINIMIZE.text(),
            maximize: text::app::MAXIMIZE.text(),
            restore: text::app::RESTORE.text(),
            close: text::app::CLOSE.text(),
        })
}

struct Skeleton;

impl Render for Skeleton {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let sidebar = cx
            .try_global::<Launch>()
            .is_none_or(|launch| launch.look.sidebar);
        let theme = cx.theme();
        h_flex()
            .id("launch")
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .when(sidebar, |shell| {
                shell.child(
                    v_flex()
                        .w(crate::shell::SIDEBAR_WIDTH)
                        .flex_none()
                        .h_full()
                        .bg(theme.sidebar)
                        .border_end_1()
                        .border_color(theme.border)
                        .child(crate::shell::title_bar("launch-sidebar-header").h(TOPBAR_HEIGHT)),
                )
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(title_bar(cx))
                    .child(
                        div()
                            .flex_1()
                            .p(space::XXL)
                            .child(crate::widgets::loading_rows(
                                "launch-loading",
                                text::app::STARTING_KCHESS,
                                6,
                                &palette,
                            )),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{LOOK_FILE, Look, read_look, write_look};
    use kchess_contracts::types::Appearance;

    #[test]
    fn the_look_kept_is_the_look_read() {
        let profile = tempfile::tempdir().unwrap();
        assert_eq!(read_look(profile.path()), Look::default());
        let look = Look {
            window: Some(crate::window_state::WindowState {
                x: 40.,
                y: 60.,
                width: 1000.,
                height: 700.,
                maximized: false,
                full_screen: false,
            }),
            appearance: Appearance::Dark,
            light: "nord".into(),
            dark: "monokai".into(),
            sidebar: false,
        };
        write_look(profile.path(), &look).unwrap();
        assert_eq!(read_look(profile.path()), look);
    }

    #[test]
    fn a_damaged_look_reads_as_the_default() {
        let profile = tempfile::tempdir().unwrap();
        std::fs::write(profile.path().join(LOOK_FILE), "{ damaged").unwrap();
        assert_eq!(read_look(profile.path()), Look::default());
        std::fs::write(
            profile.path().join(LOOK_FILE),
            r#"{"window":{"x":0,"y":0,"width":0,"height":0},"appearance":"light"}"#,
        )
        .unwrap();
        let look = read_look(profile.path());
        assert_eq!(look.window, None);
        assert_eq!(look.appearance, Appearance::Light);
    }
}
