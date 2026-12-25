use super::*;

#[derive(PartialEq)]
pub(super) struct TopbarInputs {
    pub(super) sidebar_open: bool,
    pub(super) whereabouts: Whereabouts,
    pub(super) full_screen: bool,
    pub(super) online: bool,
    pub(super) activity: activity::Shown,
    pub(super) update: crate::updates::view::ButtonInputs,
    pub(super) search_lean: Pixels,
}

impl TopbarInputs {
    pub(super) fn of(workspace: &Workspace, cx: &App) -> TopbarInputs {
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

pub(super) fn toggle_style(open: bool, window: &Window) -> StyleRefinement {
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

pub(super) fn search_lean(
    bar: Bounds<Pixels>,
    window_width: Pixels,
    right_to_left: bool,
) -> Pixels {
    let before = bar.left();
    let after = window_width - bar.right();
    let lean = if right_to_left {
        after - before
    } else {
        before - after
    };
    px(f32::from(lean).round())
}

pub(super) fn top_bar_side(lean: Pixels) -> Div {
    let mut side = h_flex()
        .flex_1()
        .flex_basis(lean.max(px(0.)))
        .min_w(TOP_BAR_SIDE_MIN);
    side.style().flex_shrink = Some(TOP_BAR_SIDE_GIVES_WAY);
    side
}

pub(super) fn topbar_style() -> StyleRefinement {
    let mut style = StyleRefinement::default();
    style.size.width = Some(relative(1.).into());
    style.size.height = Some(TOPBAR_HEIGHT.into());
    style.flex_shrink = Some(0.);
    style
}

impl Workspace {
    pub(super) fn render_location(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

    pub(super) fn render_topbar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        kchess_ui_nav::shell::title_bar(cx)
            .pad_start(px(0.))
            .on_close_window(|_, window, cx| crate::menu::close_window(window.window_handle(), cx))
            .child(self.render_topbar_content(window, cx))
    }

    pub(super) fn render_topbar_content(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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

    pub(super) fn render_topbar_right(
        &self,
        lean: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
}
