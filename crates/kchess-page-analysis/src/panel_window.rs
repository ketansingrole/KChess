use crate::prefs::ViewPreference;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Redo, TextareaState, Undo};
use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::text;
use kchess_ui::text::Message;
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_app::main_window;
use kchess_ui_explorer::PositionExplorer;
use kchess_ui_nav::interface_zoom;
use kchess_ui_nav::page::{Page, PageExt as _};
use kchess_ui_nav::part::Part;
use kchess_ui_nav::window_state::{self, Sizes};

use super::engine::prefs_lines;
use super::{AnalysisPage, LinesChoice, lines_select};
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::theme::Palette;
use crate::widgets;

const SIZES: Sizes = Sizes {
    first: (460., 820.),
    smallest: (340., 420.),
};

pub(super) fn label(out: bool) -> Message {
    if out {
        text::analysis::SHOW_THE_PANEL_BESIDE_THE_BOARD
    } else {
        text::analysis::OPEN_THE_PANEL_IN_ITS_OWN
    }
}

pub(super) fn glyph(out: bool) -> &'static str {
    if out { "panel-right" } else { "external-link" }
}

pub(super) struct Place {
    beside: AnyWindowHandle,
    out: Option<Out>,
}

enum Out {
    Opening,
    Open(AnyWindowHandle),
}

impl Place {
    pub(super) fn new(window: &Window) -> Place {
        Place {
            beside: window.window_handle(),
            out: None,
        }
    }

    pub(super) fn is_out(&self) -> bool {
        matches!(self.out, Some(Out::Open(_)))
    }

    #[cfg(test)]
    pub(super) fn window(&self) -> Option<AnyWindowHandle> {
        match self.out {
            Some(Out::Open(window)) => Some(window),
            _ => None,
        }
    }
}

pub(super) struct Fields {
    pub explorer: Entity<PositionExplorer>,
    pub notes: Entity<TextareaState>,
    pub lines: Entity<LinesChoice>,
}

impl Fields {
    pub(super) fn new(window: &mut Window, cx: &mut Context<AnalysisPage>) -> Fields {
        let lines = prefs_lines(cx);
        Fields {
            explorer: cx
                .new(|cx| PositionExplorer::new(kchess_ui_explorer::Layout::List, window, cx)),
            notes: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(2)
                    .placeholder_in_language(text::analysis::WHATS_THE_IDEA_HERE, window, cx)
            }),
            lines: cx.new(|cx| lines_select(lines, window, cx)),
        }
    }
}

impl AnalysisPage {
    pub(super) fn close_panel_window_on_release(cx: &mut Context<Self>) {
        cx.on_release(|page, cx| {
            if let Some(Out::Open(window)) = page.panel_place.out {
                cx.defer(move |cx| close(window, cx));
            }
        })
        .detach();
    }

    pub(super) fn move_panel(&mut self, cx: &mut Context<Self>) {
        match self.panel_place.out {
            None => self.take_panel_out(cx),
            Some(Out::Opening) => {}
            Some(Out::Open(window)) => {
                cx.defer(move |cx| close(window, cx));
            }
        }
    }

    fn take_panel_out(&mut self, cx: &mut Context<Self>) {
        self.panel_place.out = Some(Out::Opening);
        let page = cx.entity();
        cx.defer(move |cx| {
            let options = options(cx);
            let shown = page.downgrade();
            let opening = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| PanelWindow::new(page, window, cx))
            });
            cx.spawn(async move |cx| {
                if opening.await.warn_on_err().is_none() {
                    shown
                        .update(cx, |page, cx| {
                            page.panel_place.out = None;
                            cx.notify();
                        })
                        .ok();
                }
            })
            .detach();
        });
    }

    fn settle_panel_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fields = Fields::new(window, cx);
        self.panel_state = Self::subscribe_fields(&fields, window, cx);
        self.explorer = fields.explorer;
        self.explorer_open = false;
        self.lines_choice = fields.lines;
        self.notes.field = fields.notes;
        self.notes.filled_for = None;
        self.sync_notes(window, cx);
        cx.notify();
    }
}

fn put_back(page: &WeakEntity<AnalysisPage>, cx: &mut App) {
    let Some(page) = page.upgrade() else {
        return;
    };
    let beside = page.update(cx, |page, cx| {
        page.panel_place.out = None;
        cx.notify();
        page.panel_place.beside
    });
    beside
        .update(cx, |_, window, cx| {
            page.update(cx, |page, cx| page.settle_panel_in(window, cx))
        })
        .ok();
}

fn close(window: AnyWindowHandle, cx: &mut App) {
    window
        .update(cx, |_, window, _| window.remove_window())
        .ok();
}

fn options(cx: &App) -> WindowOptions {
    let saved = crate::prefs::get(cx)
        .analysis_panel_window
        .and_then(window_state::usable);
    WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_bounds: window_state::bounds_for(SIZES, saved, cx).0,
        window_min_size: Some(size(px(SIZES.smallest.0), px(SIZES.smallest.1))),
        app_id: Some("com.kchess.app".into()),
        app_owns_titlebar_drag: true,
        ..WindowOptions::default()
    }
}

fn title() -> SharedString {
    Page::Analysis.info().label.text()
}

pub(super) struct PanelWindow {
    page: WeakEntity<AnalysisPage>,
    panel: Entity<Part<AnalysisPage>>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl PanelWindow {
    fn new(page: Entity<AnalysisPage>, window: &mut Window, cx: &mut Context<Self>) -> PanelWindow {
        let handle = window.window_handle();
        interface_zoom::apply_over(SIZES.smallest, window, cx);
        window.set_window_title(&title());
        let settings = cx.global::<SettingsHandle>().0.clone();
        let subscriptions = vec![
            cx.observe(&page, |_, _, cx| cx.notify()),
            cx.subscribe_in(&settings, window, |_, _, _: &SettingsChanged, window, _| {
                window.refresh()
            }),
            cx.observe_global_in::<Palette>(window, |_, window, _| window.refresh()),
            cx.observe_global_in::<crate::prefs::Preferences>(window, |_, window, cx| {
                interface_zoom::keep_up(SIZES.smallest, window, cx)
            }),
            cx.observe_window_activation(window, |_, window, cx| {
                main_window::tell_core_of_focus(window, cx)
            }),
            cx.observe_window_bounds(window, |_, window, cx| {
                interface_zoom::keep_up(SIZES.smallest, window, cx)
            }),
            window_state::track(window, cx, |state, cx| {
                crate::prefs::set(cx, ViewPreference::AnalysisPanelWindow(Some(state)))
            }),
            cx.on_release(|this, cx| {
                let page = this.page.clone();
                cx.defer(move |cx| put_back(&page, cx));
            }),
        ];
        let (panel, focus) = page.update(cx, |page, cx| {
            page.panel_place.out = Some(Out::Open(handle));
            page.settle_panel_in(window, cx);
            (
                Part::panel(|page, window, cx| page.render_panel(window, cx), cx),
                page.focus.clone(),
            )
        });
        window.focus(&focus, cx);
        PanelWindow {
            page: page.downgrade(),
            panel,
            focus,
            _subscriptions: subscriptions,
        }
    }

    fn on_page<E: 'static>(
        &self,
        act: fn(&mut AnalysisPage, &E, &mut Window, &mut Context<AnalysisPage>),
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static + use<E> {
        let page = self.page.clone();
        move |event, window, cx| {
            page.update(cx, |page, cx| act(page, event, window, cx))
                .ok();
        }
    }
}

impl Render for PanelWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let shown = self
            .page
            .upgrade()
            .is_some_and(|page| page.read(cx).attached);
        let body = if shown {
            self.panel.clone().into_any_element()
        } else {
            v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .gap(kchess_ui::space::M)
                .child(widgets::empty_state(
                    kchess_ui::icon("external-link"),
                    text::analysis::THE_BOARD_IS_NOT_SHOWN,
                    text::analysis::THE_PANEL_FOLLOWS_THE_BOARD,
                    &palette,
                ))
                .child(
                    Button::new("panel-show-board")
                        .label(text::analysis::SHOW_THE_BOARD)
                        .on_click(|_, window, cx| {
                            kchess_ui_nav::shell::open(Page::Analysis, window, cx)
                        }),
                )
                .into_any_element()
        };
        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                kchess_ui_nav::shell::title_bar(cx)
                    .child(div().text_size(kchess_ui::theme::font::BODY).child(title())),
            )
            .child(
                div()
                    .id("analysis-panel-window")
                    .flex_1()
                    .min_h_0()
                    .track_focus(&self.focus)
                    .on_key_down(self.on_page(AnalysisPage::key))
                    .on_action(self.on_page(|page, _: &Undo, window, cx| page.undo(window, cx)))
                    .on_action(self.on_page(|page, _: &Redo, window, cx| page.redo(window, cx)))
                    .on_action(
                        self.on_page(|page, _: &kchess_ui_board::FlipBoard, _, cx| page.flip(cx)),
                    )
                    .child(body),
            )
    }
}
