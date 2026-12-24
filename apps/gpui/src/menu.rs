use crate::pages::PageExt as _;
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::*;
use kchess_ui::text;

pub(crate) use actions::*;

#[expect(
    clippy::disallowed_types,
    reason = "GPUI builds an action from its JSON in a keymap (Action::build)"
)]
mod actions {
    gpui_kit::actions!(
        kchess,
        [
            Quit,
            Hide,
            HideOthers,
            ShowAll,
            CloseWindow,
            Minimize,
            Zoom,
            ToggleFullScreen,
            Search,
            Commands,
            ActualSize,
            GoBack,
            GoForward,
            ShowShortcuts,
            ShowWhatsNew,
            ShowAbout,
            ShowMenu,
            FocusPane,
            ToggleSidebar,
            ShowNotifications,
            Find,
            GoToPage1,
            GoToPage2,
            GoToPage3,
            GoToPage4,
            GoToPage5,
            GoToPage6,
            GoToPage7,
            GoToPage8,
            GoToPage9,
            OpenFileMenu,
            OpenEditMenu,
            OpenViewMenu,
            OpenGoMenu,
            OpenWindowMenu,
            OpenHelpMenu
        ]
    );
}

pub(crate) use kchess_ui_nav::interface_zoom::{ZoomIn, ZoomOut};
pub(crate) use kchess_ui_nav::page::{New, OpenSettings};

pub(crate) use kchess_ui::keys::{all_keys, keys};
pub(crate) use kchess_ui_board::{FlipBoard, ToggleSound, ToggleZen};

fn on_window(cx: &mut App, change: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            window.update(cx, |_, window, cx| change(window, cx)).ok();
        }
    });
}

fn on_main_window(cx: &mut App, change: impl FnOnce(&mut Window, &mut App) + 'static) {
    on_window(cx, |window, cx| {
        kchess_ui_app::main_window::in_main(window, cx, change)
    });
}

pub(crate) fn numbered_pages() -> impl Iterator<Item = (crate::pages::Page, Box<dyn Action>)> {
    use crate::pages::Page;
    let destinations: [(Page, Box<dyn Action>); 9] = [
        (Page::Dashboard, Box::new(GoToPage1)),
        (Page::Computer, Box::new(GoToPage2)),
        (Page::Local, Box::new(GoToPage3)),
        (Page::Puzzles, Box::new(GoToPage4)),
        (Page::Practice, Box::new(GoToPage5)),
        (Page::Openings, Box::new(GoToPage6)),
        (Page::Analysis, Box::new(GoToPage7)),
        (Page::History, Box::new(GoToPage8)),
        (Page::Studies, Box::new(GoToPage9)),
    ];
    destinations.into_iter()
}

fn go_to_page(index: usize, cx: &mut App) {
    if let Some((page, _)) = numbered_pages().nth(index) {
        on_main_window(cx, move |window, cx| crate::shell::open(page, window, cx));
    }
}

fn open_menu(name: text::Message, cx: &mut App) {
    on_main_window(cx, move |window, cx| {
        crate::primary_menu::show_named(name.as_str(), window, cx)
    });
}

fn zoom(direction: i8, cx: &mut App) {
    on_window(cx, move |window, cx| {
        crate::interface_zoom::step_window(direction, window, cx)
    });
}

fn go(direction: crate::swipe::Direction, cx: &mut App) {
    on_main_window(cx, move |window, cx| {
        crate::shell::go(direction, window, cx)
    });
}

fn show_palette(prefix: &'static str, cx: &mut App) {
    let Some(palette) = cx
        .try_global::<crate::palette::PaletteHandle>()
        .map(|handle| handle.0.clone())
    else {
        return;
    };
    on_main_window(cx, move |window, cx| {
        palette.update(cx, |palette, cx| palette.show(prefix, window, cx))
    });
}

pub(crate) fn close_window(window: AnyWindowHandle, cx: &mut App) {
    unless_leaving_a_game(text::app::CLOSE.as_str(), cx, move |cx| {
        crate::quit::prepare_quit(
            cx,
            text::app::CLOSE_WITHOUT_SAVING.as_str(),
            move |cx| {
                window
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
            },
            |_| {},
        );
    });
}

fn unless_leaving_a_game(leave: &'static str, cx: &mut App, then: impl FnOnce(&mut App) + 'static) {
    let on = cx
        .try_global::<crate::online::OnlineHandle>()
        .is_some_and(|_| crate::online::live_game_on(cx));
    if !on {
        return then(cx);
    }
    cx.defer(move |cx| {
        let window = kchess_ui_app::main_window::active_or_main(cx);
        let answer = window.and_then(|window| {
            window
                .update(cx, |_, window, cx| {
                    window.prompt(
                        PromptLevel::Warning,
                        text::app::YOUR_LICHESS_GAME_IS_STILL_ON.as_str(),
                        Some(text::app::ITS_CLOCK_KEEPS_RUNNING_ON_LICHESS.as_str()),
                        &[leave, text::CANCEL.as_str()],
                        cx,
                    )
                })
                .ok()
        });
        let Some(answer) = answer else {
            return then(cx);
        };
        cx.spawn(async move |cx| {
            if answer.await == Ok(0) {
                cx.update(then);
            }
        })
        .detach();
    });
}

fn bind(keystrokes: &str, action: impl Action, cx: &App) -> KeyBinding {
    KeyBinding::load(keystrokes, Box::new(action), None, false, None, cx)
        .unwrap_or_else(|error| panic!("menu binding {keystrokes:?}: {error:?}"))
}

pub(crate) fn init(cx: &mut App) {
    bind_keys(cx);
    handle_actions(cx);
    set_menus(&MenuState::default(), cx);
}

fn bind_keys(cx: &mut App) {
    if !cfg!(target_os = "macos") {
        cx.bind_keys([bind("ctrl-y", Redo, cx)]);
    }
    if cfg!(target_os = "macos") {
        cx.bind_keys([
            bind("cmd-h", Hide, cx),
            bind("alt-cmd-h", HideOthers, cx),
            bind("cmd-m", Minimize, cx),
            bind("ctrl-cmd-f", ToggleFullScreen, cx),
        ]);
    } else {
        cx.bind_keys([
            bind("f11", ToggleFullScreen, cx),
            bind("f10", ShowMenu, cx),
            bind("menu", gpui_kit::component::menu::ShowContextMenu, cx),
            bind("alt-f", OpenFileMenu, cx),
            bind("alt-e", OpenEditMenu, cx),
            bind("alt-v", OpenViewMenu, cx),
            bind("alt-g", OpenGoMenu, cx),
            bind("alt-w", OpenWindowMenu, cx),
            bind("alt-h", OpenHelpMenu, cx),
        ]);
    }
    let bindings = [
        bind("secondary-q", Quit, cx),
        bind("secondary-w", CloseWindow, cx),
        bind("secondary-k", Search, cx),
        bind("secondary-f", Find, cx),
        bind("secondary-n", New, cx),
        bind("shift-secondary-p", Commands, cx),
        bind("shift-secondary-n", ShowNotifications, cx),
        bind("secondary-,", OpenSettings, cx),
        bind("secondary-+", ZoomIn, cx),
        bind("secondary-=", ZoomIn, cx),
        bind("secondary-shift-=", ZoomIn, cx),
        bind("secondary--", ZoomOut, cx),
        bind("secondary-shift--", ZoomOut, cx),
        bind("secondary-0", ActualSize, cx),
        bind("secondary-/", ShowShortcuts, cx),
        bind("f6", FocusPane, cx),
        bind("shift-f6", FocusPane, cx),
        bind("secondary-z", Undo, cx),
        bind("shift-secondary-z", Redo, cx),
        bind("secondary-v", Paste, cx),
        bind("secondary-c", Copy, cx),
    ];
    cx.bind_keys(bindings);
    for (number, (_, action)) in (1..).zip(numbered_pages()) {
        cx.bind_keys([KeyBinding::load(
            &format!("secondary-{number}"),
            action,
            None,
            false,
            None,
            cx,
        )
        .unwrap_or_else(|error| panic!("page {number}: {error:?}"))]);
    }
    cx.bind_keys(if cfg!(target_os = "macos") {
        [bind("cmd-[", GoBack, cx), bind("cmd-]", GoForward, cx)]
    } else {
        [
            bind("alt-left", GoBack, cx),
            bind("alt-right", GoForward, cx),
        ]
    });
    cx.bind_keys([if cfg!(target_os = "macos") {
        bind("ctrl-cmd-s", ToggleSidebar, cx)
    } else {
        bind("ctrl-b", ToggleSidebar, cx)
    }]);
    cx.bind_keys(if cfg!(target_os = "macos") {
        [bind("cmd-?", crate::help::ShowHelp, cx)].to_vec()
    } else {
        [
            bind("f1", crate::help::ShowHelp, cx),
            bind("ctrl-?", ShowShortcuts, cx),
        ]
        .to_vec()
    });
    cx.bind_keys([
        KeyBinding::new("?", ShowShortcuts, Some("!Input")),
        KeyBinding::new("z", ToggleZen, Some("!Input")),
        KeyBinding::new("f", FlipBoard, Some("!Input")),
        KeyBinding::new("m", ToggleSound, Some("!Input")),
    ]);
}

fn handle_actions(cx: &mut App) {
    cx.on_action(|_: &ShowShortcuts, cx| on_main_window(cx, crate::shortcuts::open));
    cx.on_action(|_: &ShowWhatsNew, cx| on_main_window(cx, crate::whats_new::open));
    cx.on_action(|_: &ShowAbout, cx| {
        on_main_window(cx, |window, cx| {
            crate::shell::open_settings(crate::pages::settings::Section::Updates, window, cx)
        })
    });
    cx.on_action(|_: &ShowMenu, cx| on_main_window(cx, crate::primary_menu::toggle));
    cx.on_action(|go: &GoTo, cx| {
        let page = go.0;
        on_main_window(cx, move |window, cx| crate::shell::open(page, window, cx));
    });
    cx.on_action(|_: &OpenFileMenu, cx| open_menu(text::app::FILE, cx));
    cx.on_action(|_: &OpenEditMenu, cx| open_menu(text::app::EDIT, cx));
    cx.on_action(|_: &OpenViewMenu, cx| open_menu(text::app::VIEW, cx));
    cx.on_action(|_: &OpenGoMenu, cx| open_menu(text::app::GO, cx));
    cx.on_action(|_: &OpenWindowMenu, cx| open_menu(text::app::WINDOW, cx));
    cx.on_action(|_: &OpenHelpMenu, cx| open_menu(text::app::HELP, cx));
    cx.on_action(|_: &FocusPane, cx| on_main_window(cx, crate::shell::focus_other_pane));
    cx.on_action(|_: &ToggleSound, cx| {
        crate::settings::change(cx, |settings| {
            settings.frontend.sound_enabled = !settings.frontend.sound_enabled
        })
    });
    cx.on_action(|_: &Copy, cx| on_window(cx, crate::shell::copy_on_page));
    cx.on_action(|_: &Paste, cx| on_window(cx, crate::links::open_pasted));
    cx.on_action(|_: &New, cx| on_window(cx, crate::shell::new_on_page));
    cx.on_action(|_: &ToggleSidebar, cx| on_main_window(cx, crate::shell::toggle_sidebar));
    cx.on_action(|_: &ShowNotifications, cx| {
        on_main_window(cx, crate::notifications::centre::toggle_panel)
    });
    cx.on_action(|_: &GoToPage1, cx| go_to_page(0, cx));
    cx.on_action(|_: &GoToPage2, cx| go_to_page(1, cx));
    cx.on_action(|_: &GoToPage3, cx| go_to_page(2, cx));
    cx.on_action(|_: &GoToPage4, cx| go_to_page(3, cx));
    cx.on_action(|_: &GoToPage5, cx| go_to_page(4, cx));
    cx.on_action(|_: &GoToPage6, cx| go_to_page(5, cx));
    cx.on_action(|_: &GoToPage7, cx| go_to_page(6, cx));
    cx.on_action(|_: &GoToPage8, cx| go_to_page(7, cx));
    cx.on_action(|_: &GoToPage9, cx| go_to_page(8, cx));
    cx.on_action(|_: &GoBack, cx| go(-1, cx));
    cx.on_action(|_: &GoForward, cx| go(1, cx));
    cx.on_action(|_: &ZoomIn, cx| zoom(1, cx));
    cx.on_action(|_: &ZoomOut, cx| zoom(-1, cx));
    cx.on_action(|_: &ActualSize, cx| zoom(0, cx));
    cx.on_action(|_: &Search, cx| show_palette("", cx));
    cx.on_action(|_: &Find, cx| {
        cx.defer(|cx| {
            let found = cx.active_window().is_some_and(|window| {
                window
                    .update(cx, |_, window, cx| crate::shell::find_on_page(window, cx))
                    .unwrap_or(false)
            });
            if !found {
                show_palette("", cx);
            }
        })
    });
    cx.on_action(|_: &Commands, cx| show_palette(">", cx));
    cx.on_action(|_: &OpenSettings, cx| {
        on_main_window(cx, |window, cx| {
            crate::shell::open(crate::pages::Page::Settings, window, cx)
        })
    });
    cx.on_action(|_: &Quit, cx| {
        unless_leaving_a_game(text::app::QUIT.as_str(), cx, |cx| {
            crate::quit::prepare_quit(
                cx,
                text::app::QUIT_WITHOUT_SAVING.as_str(),
                crate::quit::quit_saved,
                |_| {},
            );
        });
    });
    if cfg!(target_os = "macos") {
        cx.on_action(|_: &Hide, cx| cx.hide());
        cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
        cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    }
    cx.on_action(|_: &CloseWindow, cx| {
        cx.defer(|cx| {
            let Some(window) = cx.active_window() else {
                return;
            };
            if kchess_ui_app::main_window::beside_main(window, cx) {
                window
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
                return;
            }
            let closed_settings = window
                .update(cx, |_, window, cx| crate::shell::close_settings(window, cx))
                .unwrap_or(false);
            if !closed_settings {
                close_window(window, cx);
            }
        })
    });
    cx.on_action(|_: &Minimize, cx| on_window(cx, |window, _| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| on_window(cx, |window, _| window.zoom_window()));
    cx.on_action(|_: &ToggleFullScreen, cx| on_window(cx, |window, _| window.toggle_fullscreen()));
    cx.set_quit_mode(QuitMode::Explicit);
    cx.on_window_closed(|cx, _| crate::background::window_closed(cx))
        .detach();
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct MenuState {
    pub(crate) sidebar_shown: bool,
    pub(crate) full_screen: bool,
    pub(crate) zen: bool,
    pub(crate) zen_applies: bool,
    pub(crate) sound: bool,
    pub(crate) can_flip: bool,
    pub(crate) can_go_back: bool,
    pub(crate) can_go_forward: bool,
    pub(crate) page: Option<crate::pages::Page>,
}

impl Default for MenuState {
    fn default() -> MenuState {
        MenuState {
            sidebar_shown: true,
            full_screen: false,
            zen: false,
            zen_applies: false,
            sound: true,
            can_flip: false,
            can_go_back: false,
            can_go_forward: false,
            page: None,
        }
    }
}

struct MenusShown(MenuState);

impl Global for MenusShown {}

pub(crate) fn menu_state(cx: &App) -> MenuState {
    cx.try_global::<MenusShown>()
        .map_or_else(MenuState::default, |shown| shown.0)
}

pub(crate) fn follow(state: MenuState, cx: &mut App) {
    if cx.try_global::<MenusShown>().map(|shown| shown.0) != Some(state) {
        set_menus(&state, cx);
    }
}

pub(crate) fn relabel(cx: &mut App) {
    set_menus(&menu_state(cx), cx);
}

fn set_menus(state: &MenuState, cx: &mut App) {
    cx.set_global(MenusShown(*state));
    cx.set_menus(menus(state));
}

fn toggled(name: &str, action: impl Action, checked: bool) -> MenuItem {
    MenuItem::action(name.to_string(), action).checked(checked)
}

pub(crate) fn menus(state: &MenuState) -> Vec<Menu> {
    let mac = cfg!(target_os = "macos");
    let file = Menu::new(text::app::FILE).items(
        [
            MenuItem::action(text::app::NEW, New),
            MenuItem::separator(),
            MenuItem::action(text::app::CLOSE_WINDOW, CloseWindow),
        ]
        .into_iter()
        .chain(
            (!mac)
                .then(|| {
                    [
                        MenuItem::separator(),
                        MenuItem::action(text::app::SETTINGS, OpenSettings),
                        MenuItem::separator(),
                        quit_item(),
                    ]
                })
                .into_iter()
                .flatten(),
        ),
    );
    let edit = Menu::new(text::app::EDIT).items([
        MenuItem::os_action(text::app::UNDO, Undo, OsAction::Undo),
        MenuItem::os_action(text::app::REDO, Redo, OsAction::Redo),
        MenuItem::separator(),
        MenuItem::os_action(text::app::CUT, Cut, OsAction::Cut),
        MenuItem::os_action(text::app::COPY, Copy, OsAction::Copy),
        MenuItem::os_action(text::app::PASTE, Paste, OsAction::Paste),
        MenuItem::os_action(text::app::SELECT_ALL, SelectAll, OsAction::SelectAll),
        MenuItem::separator(),
        MenuItem::action(text::app::FIND, Find),
    ]);
    let window = Menu::new(text::app::WINDOW).items([
        MenuItem::action(text::app::MINIMIZE, Minimize),
        MenuItem::action(
            if mac {
                text::app::ZOOM
            } else {
                text::app::MAXIMIZE
            },
            Zoom,
        ),
    ]);
    let help = Menu::new(text::app::HELP).items(
        (!mac)
            .then(|| [about_item(), MenuItem::separator()])
            .into_iter()
            .flatten()
            .chain([
                MenuItem::action(text::app::KCHESS_HELP, crate::help::ShowHelp),
                MenuItem::action(text::app::KEYBOARD_SHORTCUTS, ShowShortcuts),
                MenuItem::action(text::app::WHATS_NEW_2, ShowWhatsNew),
                MenuItem::separator(),
                MenuItem::action(text::app::REPORT_A_PROBLEM_3, crate::report::ReportProblem),
            ]),
    );
    mac.then(app_menu)
        .into_iter()
        .chain([file, edit, view_menu(state), go_menu(state), window, help])
        .collect()
}

fn about_item() -> MenuItem {
    MenuItem::action(text::app::about(crate::profile::APP_NAME), ShowAbout)
}

fn quit_item() -> MenuItem {
    MenuItem::action(
        if cfg!(target_os = "windows") {
            text::app::EXIT.to_string()
        } else {
            text::app::quit_2(crate::profile::APP_NAME)
        },
        Quit,
    )
}

fn app_menu() -> Menu {
    Menu::new(crate::profile::APP_NAME).items([
        about_item(),
        MenuItem::separator(),
        MenuItem::action(text::app::SETTINGS, OpenSettings),
        MenuItem::separator(),
        MenuItem::os_submenu(text::app::SERVICES, SystemMenuType::Services),
        MenuItem::separator(),
        MenuItem::action(text::app::HIDE_KCHESS, Hide),
        MenuItem::action(text::app::HIDE_OTHERS, HideOthers),
        MenuItem::action(text::app::SHOW_ALL, ShowAll),
        MenuItem::separator(),
        quit_item(),
    ])
}

fn view_menu(state: &MenuState) -> Menu {
    Menu::new(text::app::VIEW).items([
        MenuItem::action(text::app::SEARCH, Search),
        MenuItem::action(text::app::RUN_A_COMMAND, Commands),
        MenuItem::separator(),
        MenuItem::action(
            if state.sidebar_shown {
                text::app::HIDE_SIDEBAR
            } else {
                text::app::SHOW_SIDEBAR
            },
            ToggleSidebar,
        ),
        MenuItem::action(text::app::NOTIFICATIONS, ShowNotifications),
        MenuItem::separator(),
        MenuItem::action(text::app::ACTUAL_SIZE, ActualSize),
        MenuItem::action(text::app::ZOOM_IN, ZoomIn),
        MenuItem::action(text::app::ZOOM_OUT, ZoomOut),
        MenuItem::separator(),
        MenuItem::action(
            if state.full_screen {
                text::app::EXIT_FULL_SCREEN
            } else {
                text::app::ENTER_FULL_SCREEN
            },
            ToggleFullScreen,
        ),
        MenuItem::separator(),
        MenuItem::action(text::app::FLIP_BOARD, FlipBoard).disabled(!state.can_flip),
        toggled(text::app::ZEN_MODE.as_str(), ToggleZen, state.zen).disabled(!state.zen_applies),
        toggled(text::app::GAME_SOUNDS.as_str(), ToggleSound, state.sound),
    ])
}

fn go_menu(state: &MenuState) -> Menu {
    let mut numbered: std::collections::HashMap<_, _> = numbered_pages().collect();
    Menu::new(text::app::GO).items(
        [
            MenuItem::action(text::GO_BACK, GoBack).disabled(!state.can_go_back),
            MenuItem::action(text::GO_FORWARD, GoForward).disabled(!state.can_go_forward),
            MenuItem::separator(),
        ]
        .into_iter()
        .chain(crate::pages::Page::in_sidebar().map(|page| {
            let action = numbered
                .remove(&page)
                .unwrap_or_else(|| Box::new(GoTo(page)));
            MenuItem::Action {
                name: page.info().label.into(),
                action,
                os_action: None,
                checked: state.page == Some(page),
                disabled: false,
            }
        })),
    )
}

#[expect(
    clippy::disallowed_types,
    reason = "GPUI's Action derive writes every action's JSON form, even one built with no_json"
)]
mod go_to {
    #[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
    #[action(namespace = kchess, no_json)]
    pub(crate) struct GoTo(pub(crate) crate::pages::Page);
}

pub(crate) use go_to::GoTo;

#[cfg(test)]
mod tests {
    use super::{MenuState, menus};
    use crate::pages::PageExt as _;
    use gpui_kit::{Menu, MenuItem};

    fn item<'a>(menus: &'a [Menu], menu: &str, name: &str) -> Option<&'a MenuItem> {
        menus
            .iter()
            .find(|each| each.name == menu)?
            .items
            .iter()
            .find(|item| matches!(item, MenuItem::Action { name: each, .. } if each == name))
    }

    fn checked(menus: &[Menu], menu: &str, name: &str) -> Option<bool> {
        match item(menus, menu, name)? {
            MenuItem::Action { checked, .. } => Some(*checked),
            _ => None,
        }
    }

    fn disabled(menus: &[Menu], menu: &str, name: &str) -> Option<bool> {
        match item(menus, menu, name)? {
            MenuItem::Action { disabled, .. } => Some(*disabled),
            _ => None,
        }
    }

    #[test]
    fn the_menus_follow_the_window() {
        let shown = MenuState::default();
        let menus_shown = menus(&shown);
        assert!(item(&menus_shown, "View", "Hide Sidebar").is_some());
        assert!(item(&menus_shown, "View", "Enter Full Screen").is_some());
        assert_eq!(checked(&menus_shown, "View", "Game Sounds"), Some(true));
        assert_eq!(checked(&menus_shown, "View", "Zen Mode"), Some(false));
        assert_eq!(disabled(&menus_shown, "Go", "Back"), Some(true));
        let changed = MenuState {
            sidebar_shown: false,
            full_screen: true,
            zen: true,
            zen_applies: true,
            sound: false,
            can_go_back: true,
            page: Some(crate::pages::Page::Puzzles),
            ..shown
        };
        let menus_changed = menus(&changed);
        assert!(item(&menus_changed, "View", "Show Sidebar").is_some());
        assert!(item(&menus_changed, "View", "Exit Full Screen").is_some());
        assert_eq!(checked(&menus_changed, "View", "Game Sounds"), Some(false));
        assert_eq!(checked(&menus_changed, "View", "Zen Mode"), Some(true));
        assert_eq!(disabled(&menus_changed, "Go", "Back"), Some(false));
        let puzzles = crate::pages::Page::Puzzles.info().label.text();
        assert_eq!(checked(&menus_changed, "Go", &puzzles), Some(true));
    }

    #[gpui_kit::test]
    fn help_is_on_the_platforms_help_key(cx: &mut gpui_kit::TestAppContext) {
        use kchess_ui::keys::keystroke;
        cx.update(|cx| {
            super::bind_keys(cx);
            let help = super::keys(&crate::help::ShowHelp, cx);
            let shortcuts = super::all_keys(&super::ShowShortcuts, cx);
            if cfg!(target_os = "macos") {
                assert_eq!(help, Some(keystroke("cmd-?")));
            } else {
                assert_eq!(help, Some(keystroke("f1")));
                assert!(shortcuts.contains(&keystroke("ctrl-?")), "{shortcuts:?}");
                assert!(!shortcuts.contains(&keystroke("f1")), "{shortcuts:?}");
            }
        });
    }

    #[test]
    fn the_standard_items_are_where_the_platform_looks() {
        let menus = menus(&MenuState::default());
        let about = format!("About {}", crate::profile::APP_NAME);
        assert!(item(&menus, "Edit", "Find…").is_some());
        if cfg!(target_os = "macos") {
            assert!(item(&menus, crate::profile::APP_NAME, &about).is_some());
            assert!(item(&menus, crate::profile::APP_NAME, "Settings…").is_some());
        } else {
            assert!(item(&menus, "Help", &about).is_some());
            assert!(item(&menus, "File", "Settings…").is_some());
            let quit = if cfg!(target_os = "windows") {
                "Exit".to_string()
            } else {
                format!("Quit {}", crate::profile::APP_NAME)
            };
            assert!(item(&menus, "File", &quit).is_some());
            assert!(
                menus
                    .iter()
                    .all(|menu| menu.name != crate::profile::APP_NAME)
            );
        }
    }
}
