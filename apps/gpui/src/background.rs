use crate::prefs::ViewPreference;
use kchess_ui::text;
use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt as _;
use gpui_kit::*;
use kchess_background::{autostart, tray};
use kchess_contracts::Level;
use kchess_contracts::types::ChallengeDirection;
use kchess_ui_nav::page::PageTab as _;

use crate::log::ResultExt as _;
use crate::pages::Page;

pub(crate) const QUIET: &str = "--background";

const LISTED: usize = 5;

#[derive(Clone, Debug, PartialEq)]
enum Choice {
    Open,
    Notifications,
    Page(Page),
    DailyPuzzle,
    Game { account: String, id: String },
    Accept(String),
    Decline(String),
    DoNotDisturb,
    Quit,
}

enum Shown {
    #[cfg(not(test))]
    Real(tray::Tray),
    #[cfg(test)]
    Recorded,
}

pub(crate) struct Background {
    shown: Option<Shown>,
    unavailable: Option<String>,
    menu: Vec<tray::Item>,
    choices: HashMap<u32, Choice>,
    login: Option<bool>,
    events: futures::channel::mpsc::UnboundedSender<tray::Event>,
    _clicks: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Global for Background {}

pub(crate) fn init(cx: &mut App) {
    let (events, mut clicks) = futures::channel::mpsc::unbounded();
    let task = cx.spawn(async move |cx| {
        while let Some(event) = clicks.next().await {
            cx.update(|cx| clicked(event, cx));
        }
    });
    let settings = cx.global::<crate::settings::SettingsHandle>().0.clone();
    let centre = kchess_ui_app::notifications::handle(cx);
    let subscriptions = vec![
        cx.observe(&settings, |_, cx| refresh(cx)),
        cx.observe(&crate::online::handle(cx), |_, cx| refresh(cx)),
        cx.observe(&crate::accounts::handle(cx), |_, cx| refresh(cx)),
        cx.observe(&centre, |_, cx| refresh(cx)),
    ];
    cx.set_global(Background {
        shown: None,
        unavailable: None,
        menu: Vec::new(),
        choices: HashMap::new(),
        login: None,
        events,
        _clicks: task,
        _subscriptions: subscriptions,
    });
    refresh(cx);
}

pub(crate) use kchess_ui_app::background::{keeps_running_with, opens_at_login_here};

pub(crate) fn tray_shown(cx: &App) -> bool {
    cx.try_global::<Background>()
        .is_some_and(|background| background.shown.is_some())
}

pub(crate) fn tray_unavailable(cx: &App) -> Option<String> {
    cx.try_global::<Background>()
        .and_then(|background| background.unavailable.clone())
}

pub(crate) fn keeps_running(cx: &App) -> bool {
    let action = crate::settings::frontend(cx).close_action;
    keeps_running_with(action, tray_shown(cx))
}

pub(crate) fn starts_hidden(cx: &App) -> bool {
    started_at_login() && keeps_running(cx)
}

pub(crate) fn started_at_login() -> bool {
    !cfg!(test) && std::env::args_os().skip(1).any(|arg| arg == QUIET)
}

fn refresh(cx: &mut App) {
    let frontend = crate::settings::frontend(cx).clone();
    let wanted = frontend.show_tray_icon && tray::SUPPORTED;
    let login = frontend.open_at_login && opens_at_login_here();
    let (menu, choices) = menu(cx);
    let current = cx.global::<Background>();
    let ask = wanted && current.shown.is_none() && current.unavailable.is_none();
    let hide = !wanted && (current.shown.is_some() || current.unavailable.is_some());
    let relabel = current.menu != menu || current.choices != choices;
    let relogin = current.login != Some(login);
    if !(ask || hide || relabel || relogin) {
        return;
    }
    let events = current.events.clone();
    let background = cx.global_mut::<Background>();
    if hide {
        background.shown = None;
        background.unavailable = None;
    }
    if ask {
        match show(menu.clone(), events) {
            Ok(shown) => background.shown = Some(shown),
            Err(why) => {
                crate::log::write(Level::Warn, "background", &why);
                background.unavailable = Some(why);
            }
        }
    } else if relabel {
        #[cfg(not(test))]
        if let Some(Shown::Real(tray)) = background.shown.as_mut() {
            tray.set_menu(menu.clone());
        }
    }
    background.menu = menu;
    background.choices = choices;
    if relogin {
        background.login = Some(login);
        write_login(login, cx);
    }
}

#[cfg(not(test))]
fn show(
    menu: Vec<tray::Item>,
    events: futures::channel::mpsc::UnboundedSender<tray::Event>,
) -> Result<Shown, String> {
    let icon = tray::Icon {
        template_png: include_bytes!("../build/tray-template.png"),
        color_png: include_bytes!("../build/tray.png"),
    };
    let forward: tray::Events = Arc::new(move |event| {
        events.unbounded_send(event).ok();
    });
    tray::Tray::new(crate::profile::APP_NAME, &icon, menu, forward).map(Shown::Real)
}

#[cfg(test)]
fn show(
    _: Vec<tray::Item>,
    events: futures::channel::mpsc::UnboundedSender<tray::Event>,
) -> Result<Shown, String> {
    let _: tray::Events = Arc::new(move |event| {
        events.unbounded_send(event).ok();
    });
    Ok(Shown::Recorded)
}

fn menu(cx: &App) -> (Vec<tray::Item>, HashMap<u32, Choice>) {
    let mut built = Menu::default();
    built.action(text::app::OPEN_KCHESS.as_str(), Choice::Open);
    let unread = kchess_ui_app::notifications::unread(cx);
    built.action(
        &match unread {
            0 => text::app::NOTIFICATIONS.to_string(),
            n => text::app::notifications_2(n),
        },
        Choice::Notifications,
    );
    built.separator();
    if !crate::accounts::handle(cx).read(cx).connected().is_empty() {
        built.action(text::PAGE_ONLINE.as_str(), Choice::Page(Page::Online));
    }
    built.action(text::PAGE_COMPUTER.as_str(), Choice::Page(Page::Computer));
    built.action(text::app::DAILY_PUZZLE.as_str(), Choice::DailyPuzzle);
    built.action(text::PAGE_PUZZLES.as_str(), Choice::Page(Page::Puzzles));
    let online = crate::online::handle(cx).read(cx);
    let waiting: Vec<_> = online
        .ongoing
        .iter()
        .filter(|game| game.is_my_turn)
        .take(LISTED)
        .collect();
    if !waiting.is_empty() {
        built.separator();
        for game in waiting {
            built.action(
                &text::app::your_move_against(&game.opponent.name),
                Choice::Game {
                    account: game.account.clone(),
                    id: game.game_id.clone(),
                },
            );
        }
    }
    let challenges: Vec<_> = online
        .challenges
        .iter()
        .filter(|challenge| challenge.direction == ChallengeDirection::In)
        .take(LISTED)
        .collect();
    if !challenges.is_empty() {
        built.separator();
        for challenge in challenges {
            let (title, terms) = crate::online::challenge_alert(challenge);
            let items = vec![
                tray::Item::note(terms),
                built.item(
                    text::app::ACCEPT.as_str(),
                    Choice::Accept(challenge.id.clone()),
                ),
                built.item(
                    text::app::DECLINE.as_str(),
                    Choice::Decline(challenge.id.clone()),
                ),
            ];
            built.items.push(tray::Item::Submenu {
                label: title,
                items,
            });
        }
    }
    built.separator();
    let quiet = !crate::settings::frontend(cx).notifications_enabled;
    let id = built.choose(Choice::DoNotDisturb);
    built
        .items
        .push(tray::Item::check(id, text::app::DO_NOT_DISTURB, quiet));
    built.action(
        if cfg!(target_os = "macos") {
            text::app::SETTINGS.as_str()
        } else {
            text::PAGE_SETTINGS.as_str()
        },
        Choice::Page(Page::Settings),
    );
    built.separator();
    built.action(text::app::QUIT_KCHESS.as_str(), Choice::Quit);
    (built.items, built.choices)
}

#[derive(Default)]
struct Menu {
    items: Vec<tray::Item>,
    choices: HashMap<u32, Choice>,
}

impl Menu {
    fn choose(&mut self, choice: Choice) -> u32 {
        let id = self.choices.len() as u32 + 1;
        self.choices.insert(id, choice);
        id
    }

    fn item(&mut self, label: &str, choice: Choice) -> tray::Item {
        tray::Item::action(self.choose(choice), label)
    }

    fn action(&mut self, label: &str, choice: Choice) {
        let item = self.item(label, choice);
        self.items.push(item);
    }

    fn separator(&mut self) {
        self.items.push(tray::Item::Separator);
    }
}

fn clicked(event: tray::Event, cx: &mut App) {
    let choice = match event {
        tray::Event::Open => Some(Choice::Open),
        tray::Event::Chose(id) => cx.global::<Background>().choices.get(&id).cloned(),
    };
    if let Some(choice) = choice {
        act(choice, cx);
    }
}

fn act(choice: Choice, cx: &mut App) {
    match choice {
        Choice::Open => show_window(None, cx),
        Choice::Notifications => {
            show_window(None, cx);
            crate::notifications::centre::open_panel(cx);
        }
        Choice::Page(page) => show_window(Some(page), cx),
        Choice::DailyPuzzle => {
            crate::pages::puzzles::Tab::Daily.store(cx);
            show_window(Some(Page::Puzzles), cx);
        }
        Choice::Game { account, id } => {
            crate::notifications::open_game(&format!("{account}/{id}"), cx);
        }
        Choice::Accept(id) => crate::notifications::answer_challenge(&id, Some("accept"), cx),
        Choice::Decline(id) => crate::notifications::answer_challenge(&id, Some("decline"), cx),
        Choice::DoNotDisturb => crate::settings::change(cx, |settings| {
            let frontend = &mut settings.frontend;
            frontend.notifications_enabled = !frontend.notifications_enabled;
        }),
        Choice::Quit => cx.dispatch_action(&crate::menu::Quit),
    }
}

pub(crate) fn show_window(page: Option<Page>, cx: &mut App) {
    in_window(cx, move |window, cx| {
        if let Some(page) = page {
            crate::shell::open(page, window, cx);
        }
    });
}

pub(crate) fn in_window(cx: &mut App, work: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.activate(true);
    let run = |handle: AnyWindowHandle, cx: &mut App| {
        handle
            .update(cx, |_, window, cx| {
                window.activate_window();
                work(window, cx);
            })
            .ok();
    };
    if let Some(window) = kchess_ui_app::main_window::get(cx) {
        run(window, cx);
    } else if cx.has_global::<crate::startup::Started>() {
        crate::open_main_window_then(cx, run);
    }
}

pub(crate) fn window_closed(cx: &mut App) {
    kchess_ui_app::main_window::close_the_rest(cx);
    if !cx.windows().is_empty() {
        return;
    }
    if !cx.has_global::<Background>() {
        if !cfg!(target_os = "macos") {
            cx.quit();
        }
        return;
    }
    if keeps_running(cx) {
        went_to_background(cx);
    } else {
        cx.quit();
    }
}

pub(crate) fn went_to_background(cx: &mut App) {
    let bridge = cx.global::<crate::core::AppCore>().bridge.clone();
    bridge.focus(false);
    bridge.suspend();
    if crate::prefs::get(cx).background_told.unwrap_or(false) {
        return;
    }
    let body = if tray_shown(cx) && cfg!(target_os = "macos") {
        text::app::OPEN_OR_QUIT_IT_FROM_THE
    } else if cfg!(target_os = "macos") {
        text::app::OPEN_IT_AGAIN_FROM_THE_DOCK
    } else {
        text::app::OPEN_OR_QUIT_IT_FROM_THE_2
    };
    if crate::notifications::still_running(
        text::app::KCHESS_IS_STILL_RUNNING.as_str(),
        body.as_str(),
        cx,
    ) {
        crate::prefs::set(cx, ViewPreference::BackgroundTold(Some(true)));
    }
}

fn write_login(on: bool, cx: &mut App) {
    let Some(folder) = login_folder() else {
        return;
    };
    let entry = login_entry();
    cx.background_spawn(async move {
        let done = match entry {
            Some(entry) if on => autostart::install(&folder, &entry),
            Some(entry) => autostart::remove(&folder, &entry.name),
            None => Ok(()),
        };
        done.map_err(|cause| text::app::the_login_entry_could_not_be(&cause))
            .warn_on_err();
    })
    .detach();
}

fn login_folder() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return crate::profile::data_dir()
            .ok()
            .map(|dir| dir.join("autostart"));
    }
    autostart::folder()
}

fn entry_name() -> &'static str {
    let development = kchess_host::dev_overrides();
    if cfg!(target_os = "macos") {
        if development {
            "com.kchess.app.dev"
        } else {
            "com.kchess.app"
        }
    } else if cfg!(windows) {
        if development {
            text::app::KCHESS_DEVELOPMENT.as_str()
        } else {
            text::app::KCHESS.as_str()
        }
    } else if development {
        "kchess-dev"
    } else {
        "kchess"
    }
}

pub(crate) fn login_entry() -> Option<autostart::Entry> {
    let var = |name: &str| kchess_host::env::var(name).filter(|value| !value.is_empty());
    let program = if cfg!(target_os = "linux") && var("SNAP").is_some() {
        std::path::PathBuf::from("/snap/bin/kchess")
    } else if let Some(image) = var("APPIMAGE").filter(|_| cfg!(target_os = "linux")) {
        image.into()
    } else {
        std::env::current_exe().ok()?
    };
    let env = var("KCHESS_USER_DATA_DIR")
        .filter(|_| !cfg!(windows))
        .map(|dir| vec![("KCHESS_USER_DATA_DIR".to_string(), dir)])
        .unwrap_or_default();
    Some(autostart::Entry {
        name: entry_name().into(),
        title: crate::profile::APP_NAME.into(),
        program,
        args: vec![QUIET.into()],
        env,
        bundle_id: bundle_id(),
    })
}

#[cfg(target_os = "macos")]
fn bundle_id() -> Option<String> {
    objc2_foundation::NSBundle::mainBundle()
        .bundleIdentifier()
        .map(|id| id.to_string())
}

#[cfg(not(target_os = "macos"))]
fn bundle_id() -> Option<String> {
    None
}
