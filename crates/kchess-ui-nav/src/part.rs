use gpui_kit::*;

type RenderPart<V> = fn(&mut V, &mut Window, &mut Context<V>) -> AnyElement;

pub struct Part<V: 'static> {
    owner: WeakEntity<V>,
    render: RenderPart<V>,
    fill: bool,
    _owner_changed: Subscription,
}

impl<V: 'static> Part<V> {
    pub fn new(render: RenderPart<V>, cx: &mut Context<V>) -> Entity<Self> {
        let owner = cx.entity();
        cx.new(|cx| Part {
            owner: owner.downgrade(),
            render,
            fill: false,
            _owner_changed: cx.observe(&owner, |_, _, cx| cx.notify()),
        })
    }

    pub fn panel(render: RenderPart<V>, cx: &mut Context<V>) -> Entity<Self> {
        let part = Self::new(render, cx);
        part.update(cx, |part, _| part.fill = true);
        part
    }

    pub fn keyed<K: PartialEq + 'static>(
        render: RenderPart<V>,
        inputs: fn(&V, &App) -> K,
        cx: &mut Context<V>,
    ) -> Entity<Self> {
        let owner = cx.entity();
        cx.new(|cx| {
            let mut shown: Option<K> = None;
            Part {
                owner: owner.downgrade(),
                render,
                fill: false,
                _owner_changed: cx.observe(&owner, move |_, owner, cx| {
                    let now = inputs(owner.read(cx), cx);
                    if shown.as_ref() != Some(&now) {
                        shown = Some(now);
                        cx.notify();
                    }
                }),
            }
        })
    }
}

impl<V: 'static> Render for Part<V> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let render = self.render;
        let element = self
            .owner
            // gpui-lints: allow(update_in_render) lends the owner's context to its own drawing
            .update(cx, |owner, cx| render(owner, window, cx))
            .unwrap_or_else(|_| Empty.into_any_element());
        if self.fill {
            div().size_full().child(element).into_any_element()
        } else {
            element
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Part;
    use crate::play_layout::PANEL_MAX;
    use crate::play_layout::PANEL_MIN;
    use crate::play_layout::panel_style;
    use gpui_kit::AnyElement;
    use gpui_kit::AppContext as _;
    use gpui_kit::Context;
    use gpui_kit::Entity;
    use gpui_kit::InteractiveElement as _;
    use gpui_kit::IntoElement;
    use gpui_kit::ParentElement as _;
    use gpui_kit::Render;
    use gpui_kit::Styled as _;
    use gpui_kit::TestAppContext;
    use gpui_kit::Window;
    use gpui_kit::component::h_flex;
    use gpui_kit::component::v_flex;
    use gpui_kit::div;
    use gpui_kit::px;
    use gpui_kit::size;
    use gpui_kit::test::TestSupportExt as _;
    use gpui_kit::test::TestWindowExt as _;

    struct Row {
        panel: Option<Entity<Part<Row>>>,
    }

    impl Row {
        fn render_panel(&mut self, _: &mut Window, _: &mut Context<Self>) -> AnyElement {
            v_flex()
                .id("panel")
                .test_support()
                .h(px(200.))
                .flex_1()
                .min_w(PANEL_MIN)
                .max_w(PANEL_MAX)
                .child(div().flex_none().w(px(540.)).h(px(20.)))
                .into_any_element()
        }
    }

    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let panel = self.panel.clone().expect("the panel");
            h_flex()
                .size_full()
                .items_start()
                .child(div().flex_none().w(px(600.)).h(px(200.)))
                .child(panel.cached(panel_style(px(200.), PANEL_MAX)))
        }
    }

    #[gpui_kit::test]
    fn a_cached_panel_fills_its_slot_however_wide_its_content(cx: &mut TestAppContext) {
        let window = cx.add_window(|_, cx| {
            let mut row = Row { panel: None };
            row.panel = Some(Part::panel(
                |this, window, cx| this.render_panel(window, cx),
                cx,
            ));
            row
        });
        cx.simulate_window_resize(window.into(), size(px(1000.), px(400.)));
        cx.run_until_parked();
        let width = cx
            .update_window(window.into(), |_, window, cx| {
                window.render_frame(cx);
                window.find("panel").bounds().size.width
            })
            .unwrap();
        assert_eq!(width, px(400.), "the room beside the board");
    }
}
