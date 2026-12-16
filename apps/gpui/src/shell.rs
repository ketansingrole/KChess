use crate::theme::font;
use crate::theme::icon_size;
use gpui_kit::component::animation::EffectTransition;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::sidebar::{SidebarItem, SidebarMenu, SidebarMenuItem};
use gpui_kit::component::{
    ActiveTheme as _, Collapsible, Disableable as _, Icon, Selectable as _, Sizable as _, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text::{self, Message};
use std::time::Duration;

use crate::assets::icon;
use crate::pages::PageExt as _;
use crate::pages::settings::Section;
use crate::pages::{ActionRole, NavGroup, Page, PageCommand, Pages};
use crate::part::Part;
use crate::prefs::ViewPreference;
use crate::settings::{SettingsChanged, SettingsEdited, SettingsHandle};
use crate::theme::Palette;

mod activity;
mod settings_dialog;
mod sidebar;

use crate::theme::font::TextRole as _;
use kchess_ui::theme::elevation::{Elevate as _, Elevation};
pub(crate) use sidebar::ghost_sidebar;
#[cfg(test)]
pub(crate) use sidebar::nav_groups;
use sidebar::*;

pub(crate) const SIDEBAR_WIDTH: Pixels = px(256.);
const SIDEBAR_EASE: Duration = kchess_ui::motion::MEDIUM;
const SIDEBAR_RAIL: Pixels = px(64.);
const TOP_BAR_ROOMY_FROM: Pixels = px(720.);
const TOP_BAR_SIDE_MIN: Pixels = px(64.);
const TOP_BAR_SIDE_GIVES_WAY: f32 = 100.;

pub(crate) fn top_bar_roomy(window: &Window) -> bool {
    window.viewport_size().width >= TOP_BAR_ROOMY_FROM
}
const SIDEBAR_INSET: Pixels = px(16.);
const SIDEBAR_BORDER: Pixels = px(1.);
pub(crate) const NAV_ICON: Pixels = px(18.);
pub(crate) const NAV_INSET: Pixels = px(7.);
const TOGGLE_SIDE: Pixels = px(28.);
const NARROW_WINDOW: Pixels = px(800.);

fn sidebar_width(open: bool) -> Pixels {
    if open { SIDEBAR_WIDTH } else { SIDEBAR_RAIL }
}

fn toggle_left(window: &Window) -> Pixels {
    if cfg!(target_os = "macos") && !window.is_fullscreen() {
        px(84. / window.zoom())
    } else {
        SIDEBAR_INSET + NAV_INSET + NAV_ICON / 2. - TOGGLE_SIDE / 2.
    }
}

pub(crate) fn over_title_bar(control: impl IntoElement) -> Div {
    div().occlude().child(control)
}

fn drag_area(id: &'static str) -> Stateful<Div> {
    div().id(id).window_control_area(WindowControlArea::Drag)
}

pub(crate) fn title_bar(id: &'static str) -> Stateful<Div> {
    drag_area(id).on_mouse_down(MouseButton::Left, |event, window, _| {
        if event.click_count == 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    })
}

fn page_style() -> StyleRefinement {
    let mut style = StyleRefinement::default();
    style.size.width = Some(relative(1.).into());
    style.size.height = Some(relative(1.).into());
    style
}

#[derive(PartialEq)]
struct TopbarInputs {
    sidebar_open: bool,
    whereabouts: Whereabouts,
    full_screen: bool,
    online: bool,
    activity: activity::Shown,
    update: crate::updates::view::ButtonInputs,
    search_lean: Pixels,
}

impl TopbarInputs {
    fn of(workspace: &Workspace, cx: &App) -> TopbarInputs {
        TopbarInputs {
            sidebar_open: workspace.shown(),
            whereabouts: workspace.whereabouts.clone(),
            full_screen: workspace.full_screen,
            online: crate::network::online(cx),
            activity: activity::shown(&activity::running(cx)),
            update: crate::updates::view::ButtonInputs::of(cx),
            search_lean: workspace.search_lean,
        }
    }
}

fn toggle_style(open: bool, window: &Window) -> StyleRefinement {
    let mut style = StyleRefinement {
        position: Some(Position::Absolute),
        ..Default::default()
    };
    style.inset.top = Some(px(0.).into());
    let edge = Some(toggle_left(window).into());
    if kchess_ui::direction::is_right_to_left() {
        style.inset.right = edge;
    } else {
        style.inset.left = edge;
    }
    style.size.width = Some(if open { px(100.) } else { TOGGLE_SIDE }.into());
    style.size.height = Some(TOPBAR_HEIGHT.into());
    style
}

fn search_lean(bar: Bounds<Pixels>, window_width: Pixels, right_to_left: bool) -> Pixels {
    let before = bar.left();
    let after = window_width - bar.right();
    let lean = if right_to_left {
        after - before
    } else {
        before - after
    };
    px(f32::from(lean).round())
}

fn top_bar_side(lean: Pixels) -> Div {
    let mut side = h_flex()
        .flex_1()
        .flex_basis(lean.max(px(0.)))
        .min_w(TOP_BAR_SIDE_MIN);
    side.style().flex_shrink = Some(TOP_BAR_SIDE_GIVES_WAY);
    side
}

fn topbar_style() -> StyleRefinement {
    let mut style = StyleRefinement::default();
    style.size.width = Some(relative(1.).into());
    style.size.height = Some(TOPBAR_HEIGHT.into());
    style.flex_shrink = Some(0.);
    style
}

struct Navigator(WeakEntity<Workspace>);

impl Global for Navigator {}

pub(crate) use kchess_ui_nav::shell::{
    TOPBAR_HEIGHT, current_page, go, open, open_settings, open_settings_at, view,
};

struct WorkspaceShell;

impl kchess_ui_nav::shell::Shell for WorkspaceShell {
    fn open(&self, page: Page, window: &mut Window, cx: &mut App) {
        if let Some(workspace) = workspace(cx) {
            workspace.update(cx, |workspace, cx| workspace.choose(page, window, cx));
        }
    }

    fn current(&self, cx: &App) -> Option<Page> {
        Some(workspace(cx)?.read(cx).pages.current())
    }

    fn view(&self, page: Page, cx: &App) -> Option<AnyView> {
        workspace(cx)?.read(cx).pages.view_for(page)
    }

    fn made(&self, page: Page, window: &mut Window, cx: &mut App) -> Option<AnyView> {
        workspace(cx)?.update(cx, |workspace, cx| {
            Some(workspace.pages.made_view(page, window, cx))
        })
    }

    fn go(&self, direction: crate::swipe::Direction, window: &mut Window, cx: &mut App) {
        if let Some(workspace) = workspace(cx) {
            workspace.update(cx, |workspace, cx| workspace.go(direction, window, cx));
        }
    }

    fn choose_section(&self, section: Section, row: Option<&'static str>, cx: &mut App) {
        if let Some(workspace) = workspace(cx) {
            workspace.update(cx, |workspace, cx| match row {
                Some(row) => workspace.reveal_row(section, row, cx),
                None => workspace.choose_section(section, cx),
            });
        }
    }
}

fn workspace(cx: &App) -> Option<Entity<Workspace>> {
    cx.try_global::<Navigator>()?.0.upgrade()
}

pub(crate) fn sidebar_open(cx: &App) -> bool {
    workspace(cx).is_none_or(|workspace| workspace.read(cx).shown())
}

pub(crate) fn toggle_sidebar(_: &mut Window, cx: &mut App) {
    if let Some(workspace) = workspace(cx) {
        workspace.update(cx, |workspace, cx| workspace.toggle_sidebar(false, cx));
    }
}

pub(crate) fn close_settings(window: &mut Window, cx: &mut App) -> bool {
    let Some(workspace) = workspace(cx) else {
        return false;
    };
    workspace.update(cx, |workspace, cx| {
        if workspace.pages.current() != Page::Settings {
            return false;
        }
        workspace.choose(workspace.back, window, cx);
        true
    })
}

#[cfg(test)]
pub(crate) fn page_holds_focus(window: &Window, cx: &App) -> bool {
    workspace(cx).is_some_and(|workspace| workspace.read(cx).pages.holds_focus(window, cx))
}

pub(crate) fn focus_other_pane(window: &mut Window, cx: &mut App) {
    let Some(workspace) = workspace(cx) else {
        return;
    };
    workspace.update(cx, |workspace, cx| {
        let zen = crate::settings::frontend(cx).zen_mode && workspace.pages.zen(cx);
        if zen || !workspace.pages.holds_focus(window, cx) {
            workspace.pages.focus_shown(window, cx);
        } else {
            window.focus(&workspace.sidebar_pane, cx);
            window.focus_next(cx);
        }
    });
}

pub(crate) fn restart_pages(window: &mut Window, cx: &mut App) {
    if let Some(workspace) = workspace(cx) {
        workspace.update(cx, |workspace, cx| {
            workspace.pages = Pages::new(window, cx);
            workspace.choose(Page::Dashboard, window, cx);
        });
    }
}

#[cfg(any(test, feature = "bench"))]
pub(crate) fn notify_shell(cx: &mut App) {
    if let Some(workspace) = workspace(cx) {
        workspace.update(cx, |_, cx| cx.notify());
    }
}

pub(crate) fn page_commands(cx: &App) -> Vec<PageCommand> {
    workspace(cx).map_or_else(Vec::new, |workspace| workspace.read(cx).pages.commands(cx))
}

pub(crate) fn zen_page(cx: &App) -> bool {
    workspace(cx).is_some_and(|workspace| workspace.read(cx).pages.zen(cx))
}

fn current_handle(cx: &App) -> Option<crate::pages::PageHandle> {
    workspace(cx)?.read(cx).pages.current_handle()
}

pub(crate) fn observe_shell(
    mut on_change: impl FnMut(&mut App) + 'static,
    cx: &mut App,
) -> Option<Subscription> {
    let workspace = workspace(cx)?;
    Some(cx.observe(&workspace, move |_, cx| on_change(cx)))
}

pub(crate) fn copy_on_page(window: &mut Window, cx: &mut App) {
    use gpui_kit::component::WindowExt as _;
    if window.has_active_dialog(cx) {
        return;
    }
    if let Some(page) = current_handle(cx) {
        page.run_role(ActionRole::Copy, window, cx);
    }
}

pub(crate) fn new_on_page(window: &mut Window, cx: &mut App) {
    use gpui_kit::component::WindowExt as _;
    if window.has_active_dialog(cx) {
        return;
    }
    if let Some(page) = current_handle(cx) {
        page.new_here(window, cx);
    }
}

pub(crate) fn find_on_page(window: &mut Window, cx: &mut App) -> bool {
    let Some((page, fields)) = workspace(cx).and_then(|w| w.read(cx).pages.search_fields(cx))
    else {
        return false;
    };
    let Some(field) = fields
        .into_iter()
        .find(|field| page.contains(&field.read(cx).focus_handle(cx), window))
    else {
        return false;
    };
    field.update(cx, |field, cx| field.focus(window, cx));
    window.dispatch_action(Box::new(gpui_kit::component::input::SelectAll), cx);
    true
}

#[cfg(test)]
pub(crate) fn prepare(page: Page, window: &mut Window, cx: &mut App) {
    if let Some(workspace) = workspace(cx) {
        workspace.update(cx, |workspace, cx| {
            workspace.pages.prepare(page, window, cx)
        });
    }
}

#[cfg(test)]
pub(crate) fn prewarm(window: &mut Window, cx: &mut App) {
    if let Some(workspace) = workspace(cx) {
        workspace.update(cx, |workspace, cx| workspace.prewarm(window, cx));
    }
}

fn drop_zone(palette: &Palette) -> impl IntoElement {
    div()
        .id("drop-zone")
        .test_support()
        .absolute()
        .inset_0()
        .p(space::S)
        .flex()
        .bg(palette.bg)
        .child(
            v_flex()
                .flex_1()
                .rounded(crate::theme::radii::BOX)
                .border_2()
                .border_dashed()
                .border_color(palette.primary)
                .bg(crate::theme::tint(
                    palette.primary,
                    kchess_ui::theme::Tint::Wash,
                ))
                .items_center()
                .justify_center()
                .gap(space::S)
                .text_color(palette.primary)
                .child(icon("download").size(icon_size::HUGE))
                .child(div().text_title().child(text::DROP_TO_OPEN)),
        )
        .invisible()
        .drag_over::<ExternalPaths>(|style, _, _, _| style.visible())
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Whereabouts {
    pub(crate) page: Page,
    pub(crate) location: Option<SharedString>,
    pub(crate) back: bool,
    pub(crate) forward: bool,
}

impl Whereabouts {
    pub(crate) fn title(&self) -> String {
        let label = self.page.info().label.text();
        match &self.location {
            Some(location) => format!("{label} › {location}"),
            None => label.to_string(),
        }
    }
}

#[derive(Clone, Copy)]
struct SwipeFeedback {
    direction: crate::swipe::Direction,
    progress: f32,
    ready: bool,
    blocked: bool,
}

pub(crate) struct Workspace {
    sidebar_open: bool,
    narrow: bool,
    narrow_open: bool,
    sidebar_width_from: Pixels,
    sidebar_toggled: Option<std::time::Instant>,
    sidebar: Entity<Part<Workspace>>,
    sidebar_scroll: ScrollHandle,
    sidebar_pane: FocusHandle,
    sections: settings_dialog::Sections,
    topbar: Entity<Part<Workspace>>,
    search_lean: Pixels,
    bell: Entity<crate::notifications::centre::Bell>,
    primary_menu: Option<Entity<crate::primary_menu::PrimaryMenu>>,
    toggle: Entity<Part<Workspace>>,
    history: crate::swipe::History<Page>,
    swipe: crate::swipe::Swipe,
    swipe_feedback: Option<SwipeFeedback>,
    swipe_shift: f32,
    shortcut_hold: kchess_ui_app::timer::Debounce,
    alt_alone: crate::primary_menu::AltAlone,
    navigating: bool,
    palette: Entity<crate::palette::CommandPalette>,
    pages: Pages,
    back: Page,
    title: String,
    whereabouts: Whereabouts,
    page_watch: Option<Subscription>,
    full_screen: bool,
    _subscriptions: Vec<Subscription>,
}

fn window_title(page: Page) -> String {
    match page {
        Page::Dashboard => crate::profile::APP_NAME.to_string(),
        page => format!("{} — {}", page.info().label, crate::profile::APP_NAME),
    }
}

fn left_on(cx: &App) -> Option<Page> {
    crate::prefs::get(cx)
        .last_page
        .filter(|page| !matches!(page, Page::Dashboard | Page::Settings))
}

const PREWARMED: [Page; 2] = [Page::Local, Page::Analysis];

#[cfg(not(test))]
const PREWARM_AFTER: std::time::Duration = std::time::Duration::from_millis(1500);

impl Workspace {
    fn follow_shared(cx: &mut Context<Self>) -> Vec<Subscription> {
        let downloads = kchess_ui_data::downloads::handle(cx);
        let game = cx
            .try_global::<kchess_ui_app::online_game::OnlineGameHandle>()
            .map(|game| game.0.clone());
        let mut followed = vec![
            cx.observe(
                &cx.global::<crate::updates::UpdatesHandle>().0.clone(),
                |this, _, cx| this.shared_changed(cx),
            ),
            cx.observe(&crate::online::handle(cx), |this, _, cx| {
                this.shared_changed(cx)
            }),
            cx.observe(&crate::accounts::handle(cx), |this, _, cx| {
                this.shared_changed(cx)
            }),
            cx.observe(
                &cx.global::<crate::network::NetworkHandle>().0.clone(),
                |this, _, cx| this.shared_changed(cx),
            ),
            cx.observe(
                &cx.global::<crate::studies::StudyHandle>().0.clone(),
                |this, _, cx| this.shared_changed(cx),
            ),
            cx.observe(
                &cx.global::<crate::played::PlayedHandle>().0.clone(),
                |this, _, cx| this.shared_changed(cx),
            ),
            cx.observe(
                &cx.global::<crate::reviews::ReviewHandle>().0.clone(),
                |this, _, cx| this.shared_changed(cx),
            ),
            cx.observe(
                &cx.global::<crate::puzzle_db::PuzzleDbHandle>().0.clone(),
                |this, _, cx| this.shared_changed(cx),
            ),
            cx.observe(&downloads, |this, _, cx| this.shared_changed(cx)),
            cx.observe(&crate::voice::handle(cx), |this, _, cx| {
                this.shared_changed(cx)
            }),
            cx.observe(
                &cx.global::<kchess_ui_data::game_db::GameDbHandle>()
                    .0
                    .clone(),
                |_, _, cx| cx.notify(),
            ),
        ];
        if let Some(game) = game {
            followed.push(cx.observe(&game, |this, _, cx| this.shared_changed(cx)));
        }
        followed
    }

    fn follow_window(
        settings: &Entity<kchess_ui_app::settings::AppSettings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.observe_window_appearance(window, |_, window, cx| {
                crate::theme::apply(window, cx);
                crate::dock_icon::apply(cx);
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                cx.global::<crate::core::AppCore>()
                    .bridge
                    .focus(window.is_window_active());
                if window.is_window_active() {
                    crate::motion::refresh(cx);
                    kchess_ui::locale::refresh();
                    kchess_ui::contrast::refresh(cx);
                    kchess_ui::text_scale::refresh(cx);
                    this.follow_in_menus(window, cx);
                } else {
                    this.hide_hints(cx);
                }
            }),
            cx.observe_global_in::<kchess_ui::contrast::SystemContrast>(window, |_, window, cx| {
                crate::theme::apply(window, cx);
            }),
            cx.observe_global_in::<kchess_ui::text_scale::SystemTextScale>(
                window,
                |this, window, cx| {
                    crate::interface_zoom::apply(window, cx);
                    this.fit_window(window, cx);
                },
            ),
            cx.subscribe_in(settings, window, |_, _, _: &SettingsChanged, window, cx| {
                crate::theme::apply(window, cx);
                crate::motion::choose(crate::settings::frontend(cx).reduce_motion, cx);
                window.refresh();
            }),
            cx.subscribe_in(
                settings,
                window,
                |_, _, edited: &SettingsEdited, window, cx| {
                    if window.is_window_active() {
                        crate::setting_notice::edited(&edited.0, window, cx);
                    }
                },
            ),
            crate::window_state::track(window, cx),
            cx.observe_window_bounds(window, |this, window, cx| {
                let wanted = f32::from(crate::interface_zoom::percent(window, cx)) / 100.;
                if (wanted - window.zoom()).abs() > f32::EPSILON {
                    crate::interface_zoom::apply(window, cx);
                }
                this.fit_window(window, cx);
                if this.full_screen != window.is_fullscreen() {
                    this.full_screen = window.is_fullscreen();
                    cx.notify();
                }
                this.follow_in_menus(window, cx);
            }),
            cx.observe_global_in::<crate::prefs::Preferences>(window, |this, window, cx| {
                this.fit_window(window, cx);
            }),
        ]
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Workspace {
        crate::theme::apply(window, cx);
        crate::interface_zoom::apply(window, cx);
        crate::motion::choose(crate::settings::frontend(cx).reduce_motion, cx);
        cx.set_global(Navigator(cx.entity().downgrade()));
        cx.set_global(kchess_ui_nav::shell::Navigator(std::rc::Rc::new(
            WorkspaceShell,
        )));
        let settings = cx.global::<SettingsHandle>().0.clone();
        let mut subscriptions = Self::follow_shared(cx);
        subscriptions.extend(Self::follow_window(&settings, window, cx));
        let sidebar_open = crate::prefs::get(cx).sidebar_open.unwrap_or(true);
        let mut workspace = Workspace {
            sidebar_open,
            narrow: false,
            narrow_open: false,
            sidebar_width_from: sidebar_width(sidebar_open),
            sidebar_toggled: None,
            sidebar: Part::keyed(
                |this, window, cx| this.render_sidebar(window, cx).into_any_element(),
                SidebarInputs::of,
                cx,
            ),
            sidebar_scroll: ScrollHandle::new(),
            sidebar_pane: cx.focus_handle(),
            sections: settings_dialog::Sections::default(),
            topbar: Part::keyed(
                |this, window, cx| this.render_topbar(window, cx).into_any_element(),
                TopbarInputs::of,
                cx,
            ),
            search_lean: px(0.),
            bell: cx.new(crate::notifications::centre::Bell::new),
            primary_menu: crate::primary_menu::SHOWN
                .then(|| cx.new(crate::primary_menu::PrimaryMenu::new)),
            toggle: Part::keyed(
                |this, _, cx| this.render_sidebar_toggle(cx).into_any_element(),
                |this, _| this.shown(),
                cx,
            ),
            history: crate::swipe::History::default(),
            swipe: crate::swipe::Swipe::default(),
            swipe_feedback: None,
            swipe_shift: 0.,
            shortcut_hold: Default::default(),
            alt_alone: crate::primary_menu::AltAlone::default(),
            navigating: false,
            palette: crate::palette::init(window, cx),
            pages: Pages::new(window, cx),
            back: Page::Dashboard,
            title: crate::profile::APP_NAME.to_string(),
            whereabouts: Whereabouts {
                page: Page::Dashboard,
                location: None,
                back: false,
                forward: false,
            },
            page_watch: None,
            full_screen: window.is_fullscreen(),
            _subscriptions: subscriptions,
        };
        workspace.fit_window(window, cx);
        workspace.watch_page(cx);
        if let Some(page) = Page::remembered().or_else(|| left_on(cx)) {
            workspace.choose(page, window, cx);
        }
        cx.defer_in(window, |_, window, cx| {
            crate::whats_new::on_start(window, cx)
        });
        #[cfg(not(test))]
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(PREWARM_AFTER).await;
            this.update_in(cx, |workspace, window, cx| workspace.prewarm(window, cx))
                .ok();
        })
        .detach();
        workspace
    }

    pub(crate) fn prewarm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for page in PREWARMED {
            self.pages.prepare(page, window, cx);
        }
    }

    fn shared_changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let page = self.pages.view().entity_id();
        App::notify(cx, page);
    }

    fn talk_key(keystroke: &Keystroke, held: bool, cx: &mut Context<Self>) {
        if keystroke.key != "space" || keystroke.modifiers.modified() {
            return;
        }
        let voice = crate::voice::handle(cx);
        if voice.read(cx).can_talk() {
            voice.update(cx, |voice, cx| voice.talk(held, cx));
            cx.stop_propagation();
        }
    }

    fn choose(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        page.remember();
        if page != Page::Settings {
            crate::prefs::set(cx, ViewPreference::LastPage(Some(page)));
        }
        let current = self.pages.current();
        if !self.navigating {
            self.history.visit(current, page);
        }
        if page != current {
            crate::voice::handle(cx).update(cx, |voice, cx| voice.release(cx));
        }
        if page == Page::Settings && current != Page::Settings {
            self.back = current;
            self.sections.open_at_list();
        }
        self.pages.choose(page, window, cx);
        self.watch_page(cx);
        let title = window_title(page);
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        if page == Page::Settings
            && let Some(settings) = self.pages.get::<crate::pages::settings::SettingsPage>()
        {
            self.sections.scroll_to(settings.read(cx).section());
        }
        cx.notify();
    }

    fn watch_page(&mut self, cx: &mut Context<Self>) {
        let workspace = cx.entity().downgrade();
        self.page_watch = self.pages.observe_current(
            move |cx| {
                workspace
                    .update(cx, |workspace, cx| workspace.page_moved(cx))
                    .ok();
            },
            cx,
        );
        self.whereabouts = self.locate(cx);
    }

    fn page_moved(&mut self, cx: &mut Context<Self>) {
        let now = self.locate(cx);
        if now != self.whereabouts {
            self.whereabouts = now;
            cx.notify();
        }
    }

    fn locate(&self, cx: &App) -> Whereabouts {
        let can_go = |direction| self.can_step(direction, cx) || self.history.can_go(direction);
        Whereabouts {
            page: self.pages.current(),
            location: self.pages.location(cx),
            back: can_go(-1),
            forward: can_go(1),
        }
    }

    fn can_step(&self, direction: crate::swipe::Direction, cx: &App) -> bool {
        self.pages.can_step(direction, cx)
    }

    fn go(
        &mut self,
        direction: crate::swipe::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.can_step(direction, cx) {
            self.pages.step(direction, window, cx);
            return;
        }
        let current = self.pages.current();
        if let Some(page) = self.history.go(direction, current) {
            self.navigating = true;
            self.choose(page, window, cx);
            self.navigating = false;
        }
    }

    fn render_location(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let whereabouts = &self.whereabouts;
        let arrow = |id: &'static str,
                     glyph: &'static str,
                     label: Message,
                     action: &dyn Action,
                     enabled: bool,
                     direction: crate::swipe::Direction,
                     cx: &mut Context<Self>| {
            over_title_bar(
                Button::new(id)
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon(glyph))
                    .disabled(!enabled)
                    .accessibility_label(label)
                    .tooltip_with_action(label, action, None)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.go(direction, window, cx)),
                    ),
            )
        };
        let title = whereabouts.title();
        h_flex()
            .id("topbar-location")
            .min_w_0()
            .gap(space::XXS)
            .child(arrow(
                "go-back",
                "chevron-left",
                text::GO_BACK,
                &crate::menu::GoBack,
                whereabouts.back,
                -1,
                cx,
            ))
            .child(arrow(
                "go-forward",
                "chevron-right",
                text::GO_FORWARD,
                &crate::menu::GoForward,
                whereabouts.forward,
                1,
                cx,
            ))
            .when(top_bar_roomy(window), |row| {
                row.child(
                    div()
                        .id("page-title")
                        .test_support()
                        .role(Role::Heading)
                        .aria_level(1)
                        .aria_label(title.clone())
                        .margin_start(space::S_NUDGE)
                        .min_w_0()
                        .truncate()
                        .text_label()
                        .text_color(cx.theme().foreground)
                        .child(title),
                )
            })
    }

    fn scrolled(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let settings = &crate::settings::frontend(cx);
        let (enabled, feedback) = (settings.swipe_navigation, settings.swipe_indicator);
        if !enabled || !event.delta.precise() {
            return;
        }
        let delta = event.delta.pixel_delta(px(16.));
        let can_go: Vec<bool> = [-1, 1]
            .into_iter()
            .map(|direction| self.can_step(direction, cx) || self.history.can_go(direction))
            .collect();
        let outcome = self.swipe.event(
            event.touch_phase,
            delta.x.as_f32(),
            delta.y.as_f32(),
            |direction| can_go[usize::from(direction > 0)],
        );
        match outcome {
            crate::swipe::Outcome::Nothing => return,
            crate::swipe::Outcome::Feedback {
                direction,
                progress,
                ready,
                blocked,
                shift,
            } => {
                if feedback {
                    self.swipe_feedback = Some(SwipeFeedback {
                        direction,
                        progress,
                        ready,
                        blocked,
                    });
                    self.swipe_shift = shift;
                }
            }
            crate::swipe::Outcome::Clear => {
                self.swipe_feedback = None;
                self.swipe_shift = 0.;
            }
            crate::swipe::Outcome::Go(direction) => {
                self.swipe_feedback = None;
                self.swipe_shift = 0.;
                self.go(direction, window, cx);
            }
        }
        cx.notify();
    }

    fn swipe_edge(&self, cx: &App) -> Option<AnyElement> {
        let feedback = self.swipe_feedback?;
        let theme = cx.theme();
        let palette = *cx.global::<Palette>();
        let back = feedback.direction < 0;
        let size = 44.;
        let offset = -size + (size + 16.) * feedback.progress;
        Some(
            div()
                .absolute()
                .top(relative(0.5))
                .mt(px(-size / 2.))
                .when(back, |edge| edge.inset_start(px(offset)))
                .when(!back, |edge| edge.inset_end(px(offset)))
                .size(px(size))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(if feedback.ready {
                    theme.primary
                } else {
                    theme.secondary
                })
                .text_color(if feedback.ready {
                    theme.primary_foreground
                } else {
                    theme.muted_foreground
                })
                .opacity(if feedback.blocked {
                    kchess_ui::theme::fade::DISABLED
                } else {
                    1.
                })
                .elevate(Elevation::Raised, &palette)
                .child(
                    if back {
                        icon("chevron-left")
                    } else {
                        icon("chevron-right")
                    }
                    .size(px(24.)),
                )
                .into_any_element(),
        )
    }

    fn shown_page(&self) -> Page {
        match self.pages.current() {
            Page::Settings => self.back,
            page => page,
        }
    }

    fn render_topbar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::launch::title_bar(cx)
            .pad_start(px(0.))
            .on_close_window(|_, window, cx| crate::menu::close_window(window.window_handle(), cx))
            .child(self.render_topbar_content(window, cx))
    }

    fn render_topbar_content(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacer =
            (toggle_left(window) + TOGGLE_SIDE + px(8.) - SIDEBAR_RAIL - px(20.)).max(px(0.));
        let lean = self.search_lean;
        let workspace = cx.weak_entity();
        let measure = canvas(
            move |bar, window, _| {
                let now = search_lean(
                    bar,
                    window.viewport_size().width,
                    kchess_ui::direction::is_right_to_left(),
                );
                if now != lean {
                    window.on_next_frame(move |_, cx| {
                        workspace
                            .update(cx, |workspace, cx| {
                                workspace.search_lean = now;
                                cx.notify();
                            })
                            .ok();
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .inset_start_0()
        .size_full();
        div()
            .id("topbar")
            .relative()
            .child(measure)
            .flex_reading_row()
            .flex_1()
            .min_w_0()
            .items_center()
            .h_full()
            .px(if top_bar_roomy(window) {
                space::XL
            } else {
                space::M
            })
            .gap(space::S)
            .child(
                top_bar_side(-lean)
                    .when(
                        cfg!(target_os = "macos") && !self.shown() && !self.full_screen,
                        |left| left.child(div().flex_none().w(spacer)),
                    )
                    .child(self.render_location(window, cx)),
            )
            .child(
                over_title_bar(self.palette.clone())
                    .id("topbar-search")
                    .test_support()
                    .flex_basis(px(420.))
                    .flex_shrink_1()
                    .min_w_0(),
            )
            .child(self.render_topbar_right(lean, cx))
    }

    fn render_topbar_right(&self, lean: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        top_bar_side(lean)
            .justify_row_end()
            .gap(space::S)
            .when(!crate::network::online(cx), |bar| {
                bar.child(
                    h_flex()
                        .id("offline")
                        .gap(space::XS)
                        .text_size(font::LARGE)
                        .text_color(cx.theme().muted_foreground)
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(text::OFFLINE_DETAIL.text())
                                .build(window, cx)
                        })
                        .child(icon("wifi-off").size(icon_size::MEDIUM))
                        .child(text::OFFLINE),
                )
            })
            .children(crate::updates::view::title_bar_button(cx))
            .children({
                let running = activity::running(cx);
                (!running.is_empty())
                    .then(|| over_title_bar(activity::item(running, cx.global::<Palette>())))
            })
            .child(self.bell.clone())
            .children(self.primary_menu.clone())
    }

    fn menu_state(&self, window: &Window, cx: &App) -> crate::menu::MenuState {
        let page = self.pages.current_handle();
        let can_go = |direction| self.can_step(direction, cx) || self.history.can_go(direction);
        crate::menu::MenuState {
            sidebar_shown: self.shown(),
            full_screen: window.is_fullscreen(),
            zen: crate::settings::frontend(cx).zen_mode,
            zen_applies: self.pages.zen_key(cx),
            sound: crate::settings::frontend(cx).sound_enabled,
            can_flip: page.is_some_and(|page| page.has_role(ActionRole::Flip, cx)),
            can_go_back: can_go(-1),
            can_go_forward: can_go(1),
            page: Some(self.pages.current()),
        }
    }

    fn follow_in_menus(&self, window: &Window, cx: &mut Context<Self>) {
        if !window.is_window_active() && cx.active_window().is_some() {
            return;
        }
        let state = self.menu_state(window, cx);
        if crate::menu::menu_state(cx) != state {
            cx.defer(move |cx| crate::menu::follow(state, cx));
        }
    }
}

impl Workspace {
    fn toggle_zen(
        &mut self,
        _: &crate::menu::ToggleZen,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pages.zen_key(cx) && self.pages.page_focused(window, cx) {
            crate::settings::change(cx, |settings| {
                settings.frontend.zen_mode = !settings.frontend.zen_mode
            });
        } else {
            cx.propagate();
        }
    }

    fn flip_board(
        &mut self,
        _: &crate::menu::FlipBoard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.pages.current_handle() {
            Some(page)
                if self.pages.page_focused(window, cx) && page.has_role(ActionRole::Flip, cx) =>
            {
                cx.defer_in(window, move |_, window, cx| {
                    page.run_role(ActionRole::Flip, window, cx)
                });
            }
            _ => cx.propagate(),
        }
    }
}

impl Workspace {
    fn set_hints(&self, visible: bool, cx: &mut Context<Self>) {
        if self.palette.read(cx).hints != visible {
            self.palette.update(cx, |palette, cx| {
                palette.hints = visible;
                cx.notify();
            });
            cx.notify();
        }
    }

    fn hide_hints(&mut self, cx: &mut Context<Self>) {
        if self.shortcut_hold.is_pending() {
            self.shortcut_hold.cancel();
            self.set_hints(false, cx);
        }
    }

    fn shortcut_modifier(
        &mut self,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gpui_kit::component::WindowExt as _;
        if modifiers != Modifiers::secondary_key(cx) || window.has_active_dialog(cx) {
            self.hide_hints(cx);
        } else if !self.shortcut_hold.is_pending() {
            self.shortcut_hold
                .restart(std::time::Duration::from_millis(300), cx, |this, cx| {
                    this.set_hints(true, cx);
                });
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow_in_menus(window, cx);
        let zen = crate::settings::frontend(cx).zen_mode && self.pages.zen(cx);
        h_flex()
            .size_full()
            .relative()
            .capture_key_down(cx.listener(|this, _: &KeyDownEvent, _, cx| {
                this.alt_alone.key();
                this.hide_hints(cx);
            }))
            .on_modifiers_changed(
                cx.listener(|this, event: &ModifiersChangedEvent, window, cx| {
                    this.shortcut_modifier(event.modifiers, window, cx);
                    if this.alt_alone.modifiers(event.modifiers)
                        && crate::primary_menu::ALT_OPENS_MENU
                    {
                        crate::primary_menu::toggle(window, cx);
                    }
                }),
            )
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .when(!zen, |shell| shell.child(self.sidebar_element(window, cx)))
            .child(kchess_ui::widgets::live_region(
                "notice-live",
                kchess_ui::notice::spoken(cx),
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.topbar.clone().cached(topbar_style()))
                    .child(
                        div()
                            .id("page-area")
                            .flex_1()
                            .min_h_0()
                            .relative()
                            .overflow_hidden()
                            .child(kchess_ui_nav::play_layout::page_area_probe())
                            .when(!top_bar_roomy(window), |area| {
                                area.child(kchess_ui::widgets::unseen_heading(
                                    "page-heading",
                                    self.shown_page().info().label,
                                    1,
                                ))
                            })
                            .on_scroll(cx.listener(Self::scrolled))
                            .on_drop(|paths: &ExternalPaths, window, cx| {
                                crate::links::open_dropped(paths, window, cx)
                            })
                            .on_action(cx.listener(Self::toggle_zen))
                            .on_action(cx.listener(Self::flip_board))
                            .on_mouse_down(
                                MouseButton::Navigate(NavigationDirection::Back),
                                cx.listener(|this, _, window, cx| this.go(-1, window, cx)),
                            )
                            .on_mouse_down(
                                MouseButton::Navigate(NavigationDirection::Forward),
                                cx.listener(|this, _, window, cx| this.go(1, window, cx)),
                            )
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                if !event.is_held && this.pages.page_focused(window, cx) {
                                    Self::talk_key(&event.keystroke, true, cx);
                                }
                            }))
                            .on_key_up(cx.listener(|_, event: &KeyUpEvent, _, cx| {
                                Self::talk_key(&event.keystroke, false, cx);
                            }))
                            .child(
                                div()
                                    .size_full()
                                    .relative()
                                    .inset_start(px(self.swipe_shift))
                                    .child(
                                        self.pages
                                            .view_for(self.shown_page())
                                            .unwrap_or_else(|| self.pages.view())
                                            .cached(page_style()),
                                    ),
                            )
                            .children(self.swipe_edge(cx))
                            .child(drop_zone(cx.global::<Palette>())),
                    ),
            )
            .when(!zen, |shell| {
                shell.child(
                    self.toggle
                        .clone()
                        .cached(toggle_style(self.shown(), window)),
                )
            })
            .when(self.pages.current() == Page::Settings, |shell| {
                shell.child(self.settings_dialog(window, cx))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::search_lean;
    use gpui_kit::{Bounds, point, px};

    #[test]
    fn the_search_leans_away_from_what_stands_beside_the_top_bar() {
        let bar = |left: f32, right: f32| {
            Bounds::from_corners(point(px(left), px(0.)), point(px(right), px(40.)))
        };
        for (bar, right_to_left, lean) in [
            (bar(256., 1280.), false, 256.),
            (bar(64., 1178.), false, -38.),
            (bar(0., 1024.), true, 256.),
            (bar(0., 1280.), false, 0.),
        ] {
            assert_eq!(search_lean(bar, px(1280.), right_to_left), px(lean));
        }
    }
}
