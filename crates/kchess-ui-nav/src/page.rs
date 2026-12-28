use kchess_ui_app::log::ResultExt as _;
pub use kchess_ui_app::prefs::{ViewPreference, ViewPreferences};
use std::collections::HashMap;
use std::rc::Rc;

use kchess_domain::named::WireKey;

use gpui_kit::component::input::InputState;
use gpui_kit::*;

use kchess_ui::text::{self, Message};

use crate::swipe::Direction;

pub use kchess_contracts::types::Page;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavGroup {
    Home,
    Play,
    Train,
    Review,
    Lichess,
}

impl NavGroup {
    pub fn heading(self) -> Option<Message> {
        match self {
            NavGroup::Home => None,
            NavGroup::Play => Some(text::NAV_PLAY),
            NavGroup::Train => Some(text::NAV_TRAIN),
            NavGroup::Review => Some(text::NAV_REVIEW),
            NavGroup::Lichess => Some(text::NAV_LICHESS),
        }
    }
}

pub struct PageInfo {
    pub label: Message,
    pub short: Message,
    pub icon: &'static str,
    pub group: Option<NavGroup>,
    pub keywords: &'static str,
}

pub trait PageExt: Sized {
    fn info(self) -> &'static PageInfo;

    fn all() -> impl Iterator<Item = Page>;

    fn in_sidebar() -> impl Iterator<Item = Page>;

    fn remembered() -> Option<Page>;

    fn remember(self);
}

impl PageExt for Page {
    fn info(self) -> &'static PageInfo {
        &PAGE_INFO[self as usize].1
    }

    fn all() -> impl Iterator<Item = Page> {
        Page::ALL.iter().copied()
    }

    fn in_sidebar() -> impl Iterator<Item = Page> {
        Page::all().filter(|page| page.info().group.is_some())
    }

    fn remembered() -> Option<Page> {
        let file = kchess_host::env::var_os("KCHESS_PAGE_FILE")?;
        Page::from_key(std::fs::read_to_string(file).ok()?.trim())
    }

    fn remember(self) {
        if let Some(file) = kchess_host::env::var_os("KCHESS_PAGE_FILE") {
            std::fs::write(file, self.as_str()).warn_on_err();
        }
    }
}

const PAGE_INFO: [(Page, PageInfo); 20] = [
    (
        Page::Dashboard,
        PageInfo {
            label: text::PAGE_HOME,
            short: text::PAGE_HOME,
            icon: "house",
            group: Some(NavGroup::Home),
            keywords: "start overview",
        },
    ),
    (
        Page::Computer,
        PageInfo {
            label: text::PAGE_COMPUTER,
            short: text::PAGE_COMPUTER_SHORT,
            icon: "bot",
            group: Some(NavGroup::Play),
            keywords: "stockfish bot ai engine vs",
        },
    ),
    (
        Page::Local,
        PageInfo {
            label: text::PAGE_LOCAL,
            short: text::PAGE_LOCAL,
            icon: "swords",
            group: Some(NavGroup::Play),
            keywords: "otb friend two players pass and play clock",
        },
    ),
    (
        Page::Puzzles,
        PageInfo {
            label: text::PAGE_PUZZLES,
            short: text::PAGE_PUZZLES,
            icon: "puzzle",
            group: Some(NavGroup::Train),
            keywords: "",
        },
    ),
    (
        Page::Practice,
        PageInfo {
            label: text::PAGE_PRACTICE,
            short: text::PAGE_PRACTICE,
            icon: "graduation-cap",
            group: Some(NavGroup::Train),
            keywords: "",
        },
    ),
    (
        Page::Openings,
        PageInfo {
            label: text::PAGE_OPENINGS,
            short: text::PAGE_OPENINGS,
            icon: "book-database",
            group: Some(NavGroup::Train),
            keywords: "eco gambit defense variation explorer repertoire",
        },
    ),
    (
        Page::Books,
        PageInfo {
            label: text::PAGE_BOOKS,
            short: text::PAGE_BOOKS,
            icon: "book-open",
            group: Some(NavGroup::Train),
            keywords: "pdf book diagram read study exercises",
        },
    ),
    (
        Page::Analysis,
        PageInfo {
            label: text::PAGE_ANALYSIS,
            short: text::PAGE_ANALYSIS,
            icon: "microscope",
            group: Some(NavGroup::Review),
            keywords: "engine evaluate position fen pgn",
        },
    ),
    (
        Page::History,
        PageInfo {
            label: text::PAGE_HISTORY,
            short: text::PAGE_HISTORY,
            icon: "history",
            group: Some(NavGroup::Review),
            keywords: "game history past games archive",
        },
    ),
    (
        Page::Studies,
        PageInfo {
            label: text::PAGE_STUDIES,
            short: text::PAGE_STUDIES,
            icon: "library-big",
            group: Some(NavGroup::Review),
            keywords: "pgn chapters notes",
        },
    ),
    (
        Page::Database,
        PageInfo {
            label: text::PAGE_DATABASE,
            short: text::PAGE_DATABASE_SHORT,
            icon: "database",
            group: Some(NavGroup::Review),
            keywords: "games search pgn import masters chessbase",
        },
    ),
    (
        Page::Editor,
        PageInfo {
            label: text::PAGE_EDITOR,
            short: text::PAGE_EDITOR,
            icon: "pencil-ruler",
            group: Some(NavGroup::Review),
            keywords: "setup position fen",
        },
    ),
    (
        Page::Online,
        PageInfo {
            label: text::PAGE_ONLINE,
            short: text::PAGE_ONLINE_SHORT,
            icon: "globe",
            group: Some(NavGroup::Lichess),
            keywords: "lichess seek pairing",
        },
    ),
    (
        Page::Tournaments,
        PageInfo {
            label: text::PAGE_TOURNAMENTS,
            short: text::PAGE_TOURNAMENTS,
            icon: "trophy",
            group: Some(NavGroup::Lichess),
            keywords: "",
        },
    ),
    (
        Page::Watch,
        PageInfo {
            label: text::PAGE_WATCH,
            short: text::PAGE_WATCH,
            icon: "tv",
            group: Some(NavGroup::Lichess),
            keywords: "tv broadcast",
        },
    ),
    (
        Page::Insights,
        PageInfo {
            label: text::PAGE_INSIGHTS,
            short: text::PAGE_INSIGHTS,
            icon: "chart-pie",
            group: Some(NavGroup::Lichess),
            keywords: "stats openings performance",
        },
    ),
    (
        Page::Friends,
        PageInfo {
            label: text::PAGE_FRIENDS,
            short: text::PAGE_FRIENDS,
            icon: "users",
            group: Some(NavGroup::Lichess),
            keywords: "following players",
        },
    ),
    (
        Page::Players,
        PageInfo {
            label: text::PAGE_PLAYERS,
            short: text::PAGE_PLAYERS,
            icon: "user-search",
            group: Some(NavGroup::Lichess),
            keywords: "lookup profile user",
        },
    ),
    (
        Page::Teams,
        PageInfo {
            label: text::PAGE_TEAMS,
            short: text::PAGE_TEAMS,
            icon: "people-team",
            group: Some(NavGroup::Lichess),
            keywords: "team club members join",
        },
    ),
    (
        Page::Settings,
        PageInfo {
            label: text::PAGE_SETTINGS,
            short: text::PAGE_SETTINGS,
            icon: "settings-2",
            group: None,
            keywords: "preferences options",
        },
    ),
];

const _: () = {
    let mut index = 0;
    while index < Page::ALL.len() {
        assert!(
            Page::ALL[index] as usize == index,
            "a page out of its place"
        );
        assert!(
            PAGE_INFO[index].0 as usize == index,
            "a page's name out of its place"
        );
        index += 1;
    }
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionRole {
    Copy,
    New,
    Flip,
}

#[derive(Clone)]
pub struct ActionInfo {
    pub id: SharedString,
    pub label: SharedString,
    pub icon: &'static str,
    pub keywords: &'static str,
    pub role: Option<ActionRole>,
}

impl ActionInfo {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        icon: &'static str,
        keywords: &'static str,
    ) -> ActionInfo {
        ActionInfo {
            id: id.into(),
            label: label.into(),
            icon,
            keywords,
            role: None,
        }
    }

    pub fn flip(id: &'static str) -> ActionInfo {
        ActionInfo::new(
            id,
            text::FLIP_BOARD,
            "arrow-up-down",
            "turn rotate orientation",
        )
        .role(ActionRole::Flip)
    }

    pub fn role(mut self, role: ActionRole) -> ActionInfo {
        self.role = Some(role);
        self
    }
}

pub trait PageAction: Clone + 'static {
    fn info(&self) -> ActionInfo;
}

impl PageAction for std::convert::Infallible {
    fn info(&self) -> ActionInfo {
        match *self {}
    }
}

pub type Run = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
pub struct PageCommand {
    pub info: ActionInfo,
    pub detail: Option<SharedString>,
    pub run: Run,
}

pub type LoadAgain<V> = fn(&mut V, &mut Window, &mut Context<V>);

pub trait PageView: Render + Focusable + Sized {
    const PAGE: Page;

    type Action: PageAction;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self;

    fn shown(_this: &Entity<Self>, _again: bool, _window: &mut Window, _cx: &mut App) {}

    fn hidden(_this: &Entity<Self>, _window: &mut Window, _cx: &mut App) {}

    fn unanswered(&self, _cx: &App) -> Vec<LoadAgain<Self>> {
        Vec::new()
    }

    fn follow(&mut self, _link: crate::link::Link, _window: &mut Window, _cx: &mut Context<Self>) {}

    fn can_step(&self, _direction: Direction, _cx: &App) -> bool {
        false
    }

    fn step(&mut self, _direction: Direction, _window: &mut Window, _cx: &mut Context<Self>) {}

    fn location(&self, _cx: &App) -> Option<SharedString> {
        None
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        Vec::new()
    }

    fn zen(&self, _cx: &App) -> bool {
        false
    }

    fn zen_key(&self, cx: &App) -> bool {
        self.zen(cx)
    }

    fn actions(&self, _cx: &App) -> Vec<Self::Action> {
        Vec::new()
    }

    fn act(_this: &Entity<Self>, _action: Self::Action, _window: &mut Window, _cx: &mut App) {}

    fn new_here(this: &Entity<Self>, window: &mut Window, cx: &mut App) {
        run_role(this, ActionRole::New, window, cx);
    }

    fn places(_cx: &App) -> Vec<PageCommand> {
        Vec::new()
    }

    fn opened_by() -> Option<Box<dyn gpui_kit::Action>> {
        None
    }
}

fn run_role<V: PageView>(this: &Entity<V>, role: ActionRole, window: &mut Window, cx: &mut App) {
    let action = this
        .read(cx)
        .actions(cx)
        .into_iter()
        .find(|action| action.info().role == Some(role));
    if let Some(action) = action {
        V::act(this, action, window, cx);
    }
}

pub trait PageTab<V>: WireKey + PartialEq {
    const ALL: &'static [Self];
    const KEPT: fn(&ViewPreferences) -> Option<Self>;
    const KEEP: fn(Option<Self>) -> ViewPreference;

    fn info(self) -> TabInfo;

    fn stored(cx: &App) -> Self {
        (Self::KEPT)(kchess_ui_app::prefs::get(cx)).unwrap_or(Self::ALL[0])
    }

    fn location(cx: &App) -> Option<SharedString> {
        Some(Self::stored(cx).info().label.into())
    }

    fn store(self, cx: &mut App) {
        kchess_ui_app::prefs::set(cx, (Self::KEEP)(Some(self)));
    }

    fn pills() -> Vec<kchess_ui::widgets::Pill> {
        Self::ALL
            .iter()
            .map(|tab| {
                let info = tab.info();
                kchess_ui::widgets::Pill {
                    icon: Some(kchess_ui::icon(info.icon)),
                    label: info.label.into(),
                    badge: None,
                    disabled: false,
                }
            })
            .collect()
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|tab| *tab == self).unwrap_or(0)
    }
}

pub struct TabInfo {
    pub label: &'static str,
    pub title: kchess_ui::text::Message,
    pub icon: &'static str,
    pub keywords: &'static str,
}

pub fn tab_places<V: PageView, T: PageTab<V>>(
    prefix: &'static str,
    show: fn(&mut V, T, &mut Window, &mut Context<V>),
) -> Vec<PageCommand> {
    T::ALL
        .iter()
        .map(|&tab| {
            let info = tab.info();
            PageCommand {
                info: ActionInfo::new(
                    format!("{prefix}:{}", tab.as_str()),
                    info.title,
                    info.icon,
                    info.keywords,
                ),
                detail: Some(V::PAGE.info().label.into()),
                run: Rc::new(move |window, cx| {
                    tab.store(cx);
                    crate::shell::show::<V>(window, cx, move |page, window, cx| {
                        show(page, tab, window, cx)
                    })
                }),
            }
        })
        .collect()
}

pub(crate) trait AnyPage {
    fn view(&self) -> AnyView;
    fn focus(&self, cx: &App) -> FocusHandle;
    fn shown(&self, again: bool, window: &mut Window, cx: &mut App);
    fn hidden(&self, window: &mut Window, cx: &mut App);
    fn unanswered(&self, cx: &App) -> bool;
    fn load_unanswered(&self, window: &mut Window, cx: &mut App);
    fn can_step(&self, direction: Direction, cx: &App) -> bool;
    fn step(&self, direction: Direction, window: &mut Window, cx: &mut App);
    fn location(&self, cx: &App) -> Option<SharedString>;
    fn observe(&self, on_change: Box<dyn FnMut(&mut App)>, cx: &mut App) -> Subscription;
    fn search_fields(&self, cx: &App) -> Vec<Entity<InputState>>;
    fn zen(&self, cx: &App) -> bool;
    fn zen_key(&self, cx: &App) -> bool;
    fn commands(&self, cx: &App) -> Vec<PageCommand>;
    fn run_role(&self, role: ActionRole, window: &mut Window, cx: &mut App);
    fn has_role(&self, role: ActionRole, cx: &App) -> bool;
    fn new_here(&self, window: &mut Window, cx: &mut App);
}

impl<V: PageView> AnyPage for Entity<V> {
    fn view(&self) -> AnyView {
        self.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.read(cx).focus_handle(cx)
    }

    fn shown(&self, again: bool, window: &mut Window, cx: &mut App) {
        V::shown(self, again, window, cx);
    }

    fn hidden(&self, window: &mut Window, cx: &mut App) {
        V::hidden(self, window, cx);
    }

    fn unanswered(&self, cx: &App) -> bool {
        !self.read(cx).unanswered(cx).is_empty()
    }

    fn load_unanswered(&self, window: &mut Window, cx: &mut App) {
        self.update(cx, |page, cx| {
            for load_again in page.unanswered(cx) {
                load_again(page, window, cx);
            }
        });
    }

    fn can_step(&self, direction: Direction, cx: &App) -> bool {
        self.read(cx).can_step(direction, cx)
    }

    fn step(&self, direction: Direction, window: &mut Window, cx: &mut App) {
        self.update(cx, |page, cx| page.step(direction, window, cx));
    }

    fn location(&self, cx: &App) -> Option<SharedString> {
        self.read(cx).location(cx)
    }

    fn observe(&self, mut on_change: Box<dyn FnMut(&mut App)>, cx: &mut App) -> Subscription {
        cx.observe(self, move |_, cx| on_change(cx))
    }

    fn search_fields(&self, cx: &App) -> Vec<Entity<InputState>> {
        self.read(cx).search_fields()
    }

    fn zen(&self, cx: &App) -> bool {
        self.read(cx).zen(cx)
    }

    fn zen_key(&self, cx: &App) -> bool {
        self.read(cx).zen_key(cx)
    }

    fn commands(&self, cx: &App) -> Vec<PageCommand> {
        let page = self.downgrade();
        self.read(cx)
            .actions(cx)
            .into_iter()
            .map(|action| {
                let page = page.clone();
                PageCommand {
                    info: action.info(),
                    detail: None,
                    run: Rc::new(move |window, cx| {
                        if let Some(page) = page.upgrade() {
                            V::act(&page, action.clone(), window, cx);
                        }
                    }),
                }
            })
            .collect()
    }

    fn run_role(&self, role: ActionRole, window: &mut Window, cx: &mut App) {
        run_role(self, role, window, cx);
    }

    fn has_role(&self, role: ActionRole, cx: &App) -> bool {
        self.read(cx)
            .actions(cx)
            .iter()
            .any(|action| action.info().role == Some(role))
    }

    fn new_here(&self, window: &mut Window, cx: &mut App) {
        V::new_here(self, window, cx);
    }
}

pub struct Registered {
    page: Page,
    create: fn(&mut Window, &mut App) -> Rc<dyn AnyPage>,
    places: fn(&App) -> Vec<PageCommand>,
    opened_by: fn() -> Option<Box<dyn gpui_kit::Action>>,
    follow: fn(AnyView, crate::link::Link, &mut Window, &mut App),
}

impl Registered {
    pub const fn page(&self) -> Page {
        self.page
    }
}

pub const fn register<V: PageView>() -> Registered {
    Registered {
        page: V::PAGE,
        create: create::<V>,
        follow: follow_on::<V>,
        places: V::places,
        opened_by: V::opened_by,
    }
}

pub(crate) fn follow_on<V: PageView>(
    view: AnyView,
    link: crate::link::Link,
    window: &mut Window,
    cx: &mut App,
) {
    if let Ok(page) = view.downcast::<V>() {
        page.update(cx, |page, cx| page.follow(link, window, cx));
    }
}

pub(crate) fn follow(
    page: Page,
    view: AnyView,
    link: crate::link::Link,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(registered) = registry(cx).get(page as usize) {
        (registered.follow)(view, link, window, cx);
    }
}

fn create<V: PageView>(window: &mut Window, cx: &mut App) -> Rc<dyn AnyPage> {
    Rc::new(cx.new(|cx| V::create(window, cx)))
}

struct Registry(&'static [Registered]);

impl Global for Registry {}

pub fn set_registry(registry: &'static [Registered], cx: &mut App) {
    cx.set_global(Registry(registry));
}

fn registry(cx: &App) -> &'static [Registered] {
    match cx.try_global::<Registry>() {
        Some(registry) => registry.0,
        None => panic!("the app registers its pages as it starts (`page::set_registry`)"),
    }
}

pub fn places(cx: &App) -> Vec<PageCommand> {
    registry(cx)
        .iter()
        .flat_map(|registered| (registered.places)(cx))
        .collect()
}

pub fn opened_by(page: Page, cx: &App) -> Option<Box<dyn gpui_kit::Action>> {
    (registry(cx)[page as usize].opened_by)()
}

pub struct Pages {
    current: Page,
    shown: Rc<dyn AnyPage>,
    views: HashMap<Page, Rc<dyn AnyPage>>,
    returns: Entity<crate::returns::Returns>,
}

impl Pages {
    pub fn new(window: &mut Window, cx: &mut App) -> Pages {
        let home = (registry(cx)[Page::Dashboard as usize].create)(window, cx);
        window.focus(&home.focus(cx), cx);
        Pages {
            current: Page::Dashboard,
            returns: crate::returns::Returns::of(home.clone(), window, cx),
            shown: home.clone(),
            views: HashMap::from([(Page::Dashboard, home)]),
        }
    }

    pub fn current(&self) -> Page {
        self.current
    }

    fn made(&mut self, page: Page, window: &mut Window, cx: &mut App) -> Rc<dyn AnyPage> {
        self.views
            .entry(page)
            .or_insert_with(|| (registry(cx)[page as usize].create)(window, cx))
            .clone()
    }

    fn show(&mut self, page: Page, window: &mut Window, cx: &mut App) {
        self.current = page;
        self.shown = self.made(page, window, cx);
        window.focus(&self.shown.focus(cx), cx);
    }

    pub fn choose(&mut self, page: Page, window: &mut Window, cx: &mut App) {
        let current = self.current;
        if page != current {
            self.shown.hidden(window, cx);
        }
        self.show(page, window, cx);
        self.shown.shown(page == current, window, cx);
        let shown = self.shown.clone();
        self.returns
            .update(cx, |returns, cx| returns.follow(shown, cx));
    }

    pub fn holds_focus(&self, window: &Window, cx: &App) -> bool {
        self.shown.focus(cx).contains_focused(window, cx)
    }

    pub fn focus_shown(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.shown.focus(cx), cx);
    }

    pub fn prepare(&mut self, page: Page, window: &mut Window, cx: &mut App) {
        self.made(page, window, cx);
    }

    pub fn page_focused(&self, window: &Window, cx: &App) -> bool {
        kchess_ui::keys::page_has_keys(&self.shown.focus(cx), window, cx)
    }

    pub fn get<V: PageView>(&self) -> Option<Entity<V>> {
        self.views.get(&V::PAGE)?.view().downcast().ok()
    }

    pub fn made_view(&mut self, page: Page, window: &mut Window, cx: &mut App) -> AnyView {
        self.made(page, window, cx).view()
    }

    pub fn view_for(&self, page: Page) -> Option<AnyView> {
        self.views.get(&page).map(|shown| shown.view())
    }

    pub fn view(&self) -> AnyView {
        self.shown.view()
    }

    pub fn can_step(&self, direction: Direction, cx: &App) -> bool {
        self.shown.can_step(direction, cx)
    }

    pub fn step(&self, direction: Direction, window: &mut Window, cx: &mut App) {
        self.shown.step(direction, window, cx);
    }

    pub fn location(&self, cx: &App) -> Option<SharedString> {
        self.shown.location(cx)
    }

    pub fn observe_current(
        &self,
        on_change: impl FnMut(&mut App) + 'static,
        cx: &mut App,
    ) -> Subscription {
        self.shown.observe(Box::new(on_change), cx)
    }

    pub fn search_fields(&self, cx: &App) -> (FocusHandle, Vec<Entity<InputState>>) {
        (self.shown.focus(cx), self.shown.search_fields(cx))
    }

    pub fn zen(&self, cx: &App) -> bool {
        self.shown.zen(cx)
    }

    pub fn zen_key(&self, cx: &App) -> bool {
        self.shown.zen_key(cx)
    }

    pub fn commands(&self, cx: &App) -> Vec<PageCommand> {
        self.shown.commands(cx)
    }

    pub fn current_handle(&self) -> PageHandle {
        PageHandle(self.shown.clone())
    }
}

pub struct PageHandle(Rc<dyn AnyPage>);

impl PageHandle {
    pub fn run_role(&self, role: ActionRole, window: &mut Window, cx: &mut App) {
        self.0.run_role(role, window, cx);
    }

    pub fn has_role(&self, role: ActionRole, cx: &App) -> bool {
        self.0.has_role(role, cx)
    }

    pub fn new_here(&self, window: &mut Window, cx: &mut App) {
        self.0.new_here(window, cx);
    }
}

pub struct PageKey<A> {
    pub action: A,
    pub keys: &'static [&'static str],
    pub shown: kchess_ui::text::Message,
    pub does: kchess_ui::text::Message,
}

pub fn page_key<A: Copy>(keys: &[PageKey<A>], key: &str) -> Option<A> {
    keys.iter()
        .find(|entry| entry.keys.contains(&key))
        .map(|entry| entry.action)
}

pub use actions::*;

#[expect(
    clippy::disallowed_types,
    reason = "GPUI builds an action from its JSON in a keymap (Action::build)"
)]
mod actions {
    gpui_kit::actions!(kchess, [New, OpenSettings, ReportProblem]);
}
