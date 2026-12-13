use super::*;
use crate::prefs::ViewPreference;
use crate::theme::font;
use crate::theme::icon_size;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use kchess_ui::space;
use kchess_ui::text::{self, Message};

pub(super) fn nav_item(label: impl Into<SharedString>, glyph: Icon) -> SidebarMenuItem {
    SidebarMenuItem::new(label)
        .icon(glyph.size(NAV_ICON))
        .min_h(px(32.))
        .py(space::S_NUDGE)
        .px(NAV_INSET)
        .gap_x(space::S)
}

pub(crate) fn nav_groups() -> Vec<(NavGroup, Vec<Page>)> {
    let mut groups: Vec<(NavGroup, Vec<Page>)> = Vec::new();
    for (page, group) in Page::in_sidebar().filter_map(|page| Some((page, page.info().group?))) {
        match groups.last_mut() {
            Some((last, pages)) if *last == group => pages.push(page),
            _ => groups.push((group, vec![page])),
        }
    }
    groups
}

#[derive(Clone)]
pub(super) enum NavBlock {
    Menu(Option<Message>, Box<SidebarMenu>, Option<(usize, GameMark)>),
    Group(&'static str, Box<SidebarMenu>),
}

impl Collapsible for NavBlock {
    fn is_collapsed(&self) -> bool {
        match self {
            NavBlock::Menu(_, menu, _) | NavBlock::Group(_, menu) => menu.is_collapsed(),
        }
    }

    fn collapsed(self, collapsed: bool) -> Self {
        match self {
            NavBlock::Menu(heading, menu, mark) => {
                NavBlock::Menu(heading, Box::new(menu.collapsed(collapsed)), mark)
            }
            NavBlock::Group(heading, menu) => {
                NavBlock::Group(heading, Box::new(menu.collapsed(collapsed)))
            }
        }
    }
}

impl SidebarItem for NavBlock {
    fn render(
        self,
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        let palette = cx.global::<Palette>();
        let (heading_color, border) = (
            if palette.dark {
                palette.text_muted
            } else {
                palette.dimmed
            },
            palette.border,
        );
        match self {
            NavBlock::Menu(None, menu, _) => menu.render(id, window, cx).into_any_element(),
            NavBlock::Menu(Some(heading), menu, mark) => {
                let collapsed = menu.is_collapsed();
                v_flex()
                    .when(collapsed, |group| {
                        group.child(
                            div()
                                .h(px(1.))
                                .w(px(16.))
                                .mx_auto()
                                .mb(space::XS)
                                .bg(border),
                        )
                    })
                    .when(!collapsed, |group| {
                        group.child(
                            div()
                                .px(space::S_NUDGE)
                                .text_size(font::SMALL)
                                .line_height(px(20.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(heading_color)
                                .child(heading),
                        )
                    })
                    .child(menu.render(id, window, cx))
                    .when_some(mark.filter(|_| collapsed), |group, (row, mark)| {
                        group.relative().child(
                            div()
                                .id("sidebar-game-mark")
                                .test_support()
                                .absolute()
                                .top(px(5. + 32. * row as f32 + 3.))
                                .inset_start(px(18.))
                                .size(px(12.))
                                .rounded_full()
                                .border_2()
                                .border_color(cx.theme().tokens.sidebar)
                                .bg(game_color(mark, cx)),
                        )
                    })
                    .into_any_element()
            }
            NavBlock::Group(heading, menu) => v_flex()
                .id(SharedString::from(format!("group-{heading}")))
                .test_support()
                .role(Role::Group)
                .aria_label(heading)
                .child(if menu.is_collapsed() {
                    div()
                        .h(px(1.))
                        .w(px(16.))
                        .mx_auto()
                        .my(space::XS)
                        .bg(border)
                } else {
                    div()
                        .px(space::S_NUDGE)
                        .text_size(font::SMALL)
                        .line_height(px(24.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(heading_color)
                        .child(heading)
                })
                .child(menu.render(id, window, cx))
                .into_any_element(),
        }
    }
}

#[derive(PartialEq)]
pub(super) struct SidebarInputs {
    hints: bool,
    open: bool,
    width_from: Pixels,
    current: Page,
    section: Option<Section>,
    back: Page,
    game_mark: Option<GameMark>,
    account: crate::account_menu::MenuInputs,
}

impl SidebarInputs {
    pub(super) fn of(workspace: &Workspace, cx: &App) -> SidebarInputs {
        SidebarInputs {
            hints: workspace.palette.read(cx).hints,
            open: workspace.shown(),
            width_from: workspace.sidebar_width_from,
            current: workspace.pages.current(),
            section: workspace
                .pages
                .get::<crate::pages::settings::SettingsPage>()
                .map(|page| page.read(cx).section()),
            back: workspace.back,
            game_mark: game_mark(cx),
            account: crate::account_menu::MenuInputs::of(cx),
        }
    }
}

impl Workspace {
    fn nav_blocks(
        &self,
        open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let current = self.shown_page();
        let workspace = cx.entity().downgrade();
        let sidebar_shown = self.shown();
        let hints = self.palette.read(cx).hints;
        let shortcuts: Vec<_> = hints
            .then(crate::menu::numbered_pages)
            .into_iter()
            .flatten()
            .enumerate()
            .collect();
        nav_groups()
            .into_iter()
            .enumerate()
            .map(|(ix, (group, pages))| {
                let mut badges = Vec::new();
                let mark = pages
                    .iter()
                    .position(|page| *page == Page::Online)
                    .and_then(|row| Some((row, game_mark(cx)?)));
                let block = NavBlock::Menu(
                    group.heading(),
                    Box::new(SidebarMenu::new().gap_0().children(
                        pages.into_iter().enumerate().map(|(row, page)| {
                            let info = page.info();
                            let label = info.label;
                            let marked = (page == Page::Online).then(|| game_mark(cx)).flatten();
                            let shown = if open { info.short } else { label };
                            let shortcut = shortcuts
                                .iter()
                                .find(|(_, (target, _))| *target == page)
                                .and_then(|(index, (_, action))| {
                                    if !open {
                                        badges.push(rail_badge(group, row, index + 1, cx));
                                        return None;
                                    }
                                    Some((index + 1, crate::menu::keys(action.as_ref(), cx)?))
                                });
                            nav_item(shown, icon(info.icon))
                                .when_some(shortcut, |item, (number, keys)| {
                                    item.suffix(move |_, cx| {
                                        div()
                                            .id(("page-shortcut", number))
                                            .test_support()
                                            .aria_label(keys.clone())
                                            .child(crate::palette::kbd(
                                                &keys,
                                                cx.global::<Palette>(),
                                            ))
                                    })
                                })
                                .accessibility_label(label)
                                .active(current == page)
                                .when_some(marked, |item, mark| {
                                    item.accessibility_label(match mark {
                                        GameMark::Turn => text::page_your_move(label),
                                        GameMark::Live => text::page_game_in_progress(label),
                                    })
                                    .suffix(move |_, cx| game_dot(mark, cx))
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.choose(page, window, cx)
                                }))
                                .context_menu({
                                    let workspace = workspace.clone();
                                    move |menu, _, _| {
                                        nav_item_menu(menu, page, sidebar_shown, workspace.clone())
                                    }
                                })
                        }),
                    )),
                    mark,
                );
                let menu = block
                    .collapsed(!open)
                    .render(ix, window, cx)
                    .into_any_element();
                if badges.is_empty() {
                    menu
                } else {
                    div()
                        .relative()
                        .child(menu)
                        .children(badges)
                        .into_any_element()
                }
            })
            .collect()
    }

    pub(super) fn shown(&self) -> bool {
        if self.narrow {
            self.narrow_open
        } else {
            self.sidebar_open
        }
    }

    pub(super) fn toggle_sidebar(&mut self, ease: bool, cx: &mut Context<Self>) {
        self.sidebar_width_from = sidebar_width(self.shown());
        if self.narrow {
            self.narrow_open = !self.narrow_open;
        } else {
            self.sidebar_open = !self.sidebar_open;
            crate::prefs::set(cx, ViewPreference::SidebarOpen(Some(self.sidebar_open)));
        }
        if ease {
            self.sidebar_toggled = Some(std::time::Instant::now());
        } else {
            self.sidebar_width_from = sidebar_width(self.shown());
        }
        cx.notify();
    }

    pub(super) fn fit_window(&mut self, window: &Window, cx: &mut Context<Self>) {
        let narrow = window.viewport_size().width < NARROW_WINDOW;
        if narrow != self.narrow {
            self.narrow = narrow;
            self.narrow_open = false;
            self.sidebar_width_from = sidebar_width(self.shown());
            cx.notify();
        }
    }

    pub(super) fn render_sidebar(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = self.shown();
        let in_settings = self.pages.current() == Page::Settings;
        let width = sidebar_width(open);
        let border = cx.theme().sidebar_border;
        let mac = cfg!(target_os = "macos");
        let blocks = self.nav_blocks(open, window, cx);
        let sidebar = v_flex()
            .w(width)
            .h_full()
            .bg(cx.theme().tokens.sidebar)
            .text_color(if cx.global::<Palette>().dark {
                cx.global::<Palette>().text
            } else {
                cx.theme().sidebar_foreground
            })
            .border_color(border)
            .when(!mac, |sidebar| sidebar.border_end(SIDEBAR_BORDER))
            .child(
                title_bar("sidebar-header")
                    .h(TOPBAR_HEIGHT)
                    .flex_none()
                    .border_b_1()
                    .border_color(border),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .border_color(border)
                    .when(mac, |rest| rest.border_end(SIDEBAR_BORDER))
                    .child(
                        v_flex()
                            .id("sidebar-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.sidebar_scroll)
                            .pad_start(SIDEBAR_INSET)
                            .pad_end(SIDEBAR_INSET - SIDEBAR_BORDER)
                            .py_2()
                            .gap_1()
                            .child(div().track_focus(&self.sidebar_pane))
                            .children(blocks),
                    )
                    .child(
                        v_flex()
                            .flex_none()
                            .pad_start(SIDEBAR_INSET)
                            .pad_end(SIDEBAR_INSET - SIDEBAR_BORDER)
                            .py_2()
                            .border_t_1()
                            .border_color(border)
                            .children(dev_build_badge(open, cx))
                            .child(self.footer_row(open, in_settings, cx)),
                    ),
            );
        let frame = div()
            .id("sidebar")
            .h_full()
            .flex_none()
            .overflow_hidden()
            .child(sidebar)
            .test_support();
        let from = self.sidebar_width_from;
        if from == width || self.sidebar_settled() {
            return frame.w(width).into_any_element();
        }
        EffectTransition::new(SIDEBAR_EASE)
            .ease(kchess_ui::motion::standard)
            .width(from, width)
            .apply(
                frame,
                SharedString::from(format!("sidebar-{}-{}", f32::from(from), f32::from(width))),
            )
            .into_any_element()
    }

    fn footer_row(&self, open: bool, in_settings: bool, cx: &mut Context<Self>) -> AnyElement {
        let settings = footer_button(
            "settings",
            icon("settings-2"),
            text::SETTINGS.text(),
            false,
            cx,
        )
        .tooltip_with_action(text::SETTINGS, &crate::menu::OpenSettings, None)
        .when(in_settings, |button| {
            button.custom(open_sidebar(cx)).selected(true).toggled(true)
        })
        .when(open, |button| button.w(px(32.)).flex_none())
        .on_click(cx.listener(move |this, _, window, cx| {
            let page = if in_settings {
                this.back
            } else {
                Page::Settings
            };
            this.choose(page, window, cx)
        }));
        if open {
            h_flex()
                .gap(space::XS)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(crate::account_menu::menu_button(true, cx)),
                )
                .child(settings)
                .into_any_element()
        } else {
            v_flex()
                .child(settings)
                .child(crate::account_menu::menu_button(false, cx))
                .into_any_element()
        }
    }

    fn sidebar_settled(&self) -> bool {
        self.sidebar_toggled
            .is_none_or(|toggled| toggled.elapsed() > SIDEBAR_EASE + Duration::from_millis(50))
    }

    pub(super) fn sidebar_element(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.sidebar_settled() {
            return self.render_sidebar(window, cx).into_any_element();
        }
        let mut style = StyleRefinement::default();
        style.size.width = Some(sidebar_width(self.shown()).into());
        style.size.height = Some(relative(1.).into());
        style.flex_shrink = Some(0.);
        self.sidebar.clone().cached(style).into_any_element()
    }

    pub(super) fn render_sidebar_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if self.shown() {
            text::HIDE_SIDEBAR
        } else {
            text::SHOW_SIDEBAR
        };
        let name = cx.global::<Palette>().highlighted;
        h_flex()
            .id("sidebar-toggle-wrap")
            .size_full()
            .child(over_title_bar(
                Button::new("sidebar-toggle")
                    .custom(ghost_neutral(cx))
                    .icon(icon("panel-left"))
                    .size(TOGGLE_SIDE)
                    .tooltip_with_action(label, &crate::menu::ToggleSidebar, None)
                    .accessibility_label(label)
                    .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                        this.toggle_sidebar(!event.is_keyboard(), cx)
                    })),
            ))
            .when(self.shown(), |wrap| {
                wrap.child(
                    drag_area("sidebar-name")
                        .flex()
                        .items_center()
                        .flex_1()
                        .h_full()
                        .pad_start(rems(0.5))
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(name)
                        .child(crate::profile::APP_NAME),
                )
            })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum GameMark {
    Turn,
    Live,
}

fn rail_badge(group: NavGroup, row: usize, number: usize, cx: &App) -> AnyElement {
    let offset = if group.heading().is_some() { 5. } else { 0. };
    div()
        .absolute()
        .id(("page-shortcut", number))
        .test_support()
        .top(px(offset + 32. * row as f32))
        .inset_end(px(-4.))
        .rounded_full()
        .size(px(16.))
        .line_height(px(16.))
        .text_center()
        .text_size(font::CAPTION)
        .bg(cx.theme().primary)
        .text_color(cx.theme().primary_foreground)
        .child(number.to_string())
        .into_any_element()
}

fn game_color(mark: GameMark, cx: &App) -> Hsla {
    let theme = cx.theme();
    if mark == GameMark::Turn {
        theme.primary
    } else {
        theme.muted_foreground
    }
}

fn game_dot(mark: GameMark, cx: &App) -> Div {
    let color = game_color(mark, cx);
    div()
        .size(px(14.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .when(mark == GameMark::Turn, |halo| {
            halo.bg(kchess_ui::theme::tint(color, kchess_ui::theme::Tint::Soft))
        })
        .child(div().size(px(8.)).rounded_full().bg(color))
}

fn game_mark(cx: &App) -> Option<GameMark> {
    let online = crate::online::handle(cx).read(cx);
    let live = online.phase() == crate::online::Phase::Playing;
    let my_turn = live && {
        let moves = online.moves();
        let setup = online.setup();
        crate::game::view::turn(crate::game::view::position_at(setup, &moves, moves.len()).as_ref())
            == online.color()
    };
    let correspondence_turn = online
        .ongoing
        .iter()
        .any(|game| game.correspondence() && game.is_my_turn);
    if my_turn || correspondence_turn {
        Some(GameMark::Turn)
    } else if live {
        Some(GameMark::Live)
    } else {
        None
    }
}

fn ghost_neutral(cx: &App) -> ButtonCustomVariant {
    let palette = cx.global::<Palette>();
    ButtonCustomVariant::new(cx)
        .foreground(palette.text)
        .hover(palette.accented)
        .active(palette.accented)
}

pub(crate) fn ghost_sidebar(cx: &App) -> ButtonCustomVariant {
    let palette = cx.global::<Palette>();
    ButtonCustomVariant::new(cx)
        .foreground(palette.text_muted)
        .hover(palette.elevated)
        .active(palette.elevated)
}

fn open_sidebar(cx: &App) -> ButtonCustomVariant {
    let theme = cx.theme();
    ButtonCustomVariant::new(cx)
        .color(theme.sidebar_accent)
        .foreground(theme.sidebar_foreground)
        .hover(theme.sidebar_accent)
        .active(theme.sidebar_accent)
}

fn footer_button(
    id: &'static str,
    glyph: Icon,
    label: SharedString,
    open: bool,
    cx: &App,
) -> Button {
    Button::new(id)
        .custom(ghost_sidebar(cx))
        .accessibility_label(label.clone())
        .w_full()
        .px(space::S_NUDGE)
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .gap(space::S)
                .when(!open, |row| row.justify_center())
                .child(glyph.size(icon_size::NAV).flex_none())
                .when(open, |row| row.child(label.clone())),
        )
        .when(!open, |button| button.tooltip(label))
}

#[cfg(debug_assertions)]
fn dev_build_badge(open: bool, cx: &App) -> Option<AnyElement> {
    const LABEL: Message = text::DEVELOPMENT_BUILD;
    let warning = cx.global::<Palette>().warning;
    Some(
        h_flex()
            .id("kchess-dev-build-badge")
            .h(px(32.))
            .px(space::S_NUDGE)
            .gap(space::S)
            .text_sm()
            .when(!open, |badge| {
                badge.justify_center().tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(LABEL.text()).build(window, cx)
                })
            })
            .child(
                icon("terminal")
                    .size(icon_size::NAV)
                    .flex_none()
                    .text_color(warning),
            )
            .when(open, |badge| badge.child(LABEL))
            .into_any_element(),
    )
}

#[cfg(not(debug_assertions))]
fn dev_build_badge(_open: bool, _cx: &App) -> Option<AnyElement> {
    None
}

fn nav_item_menu(
    menu: PopupMenu,
    page: Page,
    shown: bool,
    workspace: WeakEntity<Workspace>,
) -> PopupMenu {
    let label = page.info().label;
    let opening = workspace.clone();
    let menu = menu.item(
        PopupMenuItem::new(text::app::open_2(label))
            .icon(icon(page.info().icon))
            .on_click(move |_, window, cx| {
                opening
                    .update(cx, |this, cx| this.choose(page, window, cx))
                    .ok();
            }),
    );
    let menu = match crate::help::article_for(page) {
        Some(article) => menu.item(
            PopupMenuItem::new(text::app::help_2(article.title()))
                .icon(icon("circle-help"))
                .on_click(move |_, window, cx| crate::help::open(Some(article.key), window, cx)),
        ),
        None => menu,
    };
    menu.separator().item(
        PopupMenuItem::new(if shown {
            text::HIDE_SIDEBAR
        } else {
            text::SHOW_SIDEBAR
        })
        .icon(icon("panel-left"))
        .action(Box::new(crate::menu::ToggleSidebar))
        .on_click(move |_, _, cx| {
            workspace
                .update(cx, |this, cx| this.toggle_sidebar(false, cx))
                .ok();
        }),
    )
}
