use crate::{ActiveTheme, StyledExt, spinner::MAX_FPS};
use gpui::{
    AbsoluteLength, Corners, Easing, IntoElement, ParentElement as _, Pixels, RenderOnce,
    StyleRefinement, Styled, TimedTransformation, Transformation, canvas, div, fill,
};
use std::time::Duration;

const PULSE: Duration = Duration::from_secs(2);

/// A skeleton loading placeholder element.
#[derive(IntoElement)]
pub struct Skeleton {
    style: StyleRefinement,
    secondary: bool,
}

impl Skeleton {
    /// Create a new Skeleton element.
    pub fn new() -> Self {
        Self {
            style: StyleRefinement::default(),
            secondary: false,
        }
    }

    /// Set use secondary color.
    pub fn secondary(mut self) -> Self {
        self.secondary = true;
        self
    }
}

impl Styled for Skeleton {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Skeleton {
    fn render(self, _: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let color = cx.theme().skeleton;
        let mut style = self.style;
        let background = match style.background.take() {
            Some(fill) => fill.color().unwrap_or_default(),
            None if self.secondary => color.opacity(0.5).into(),
            None => color.into(),
        };
        let radii = style.corner_radii.clone();
        // KChess patch: faded by the window as it presents, where an animation drew the view
        // around the placeholder again for every frame.
        let pulse = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let rem_size = window.rem_size();
                let radius = |radius: Option<AbsoluteLength>| {
                    radius.map_or(Pixels::ZERO, |radius| radius.to_pixels(rem_size))
                };
                let radii = Corners {
                    top_left: radius(radii.top_left),
                    top_right: radius(radii.top_right),
                    bottom_right: radius(radii.bottom_right),
                    bottom_left: radius(radii.bottom_left),
                };
                window.paint_fading_quad(
                    fill(bounds, background)
                        .corner_radii(radii.clamp_radii_for_quad_size(bounds.size)),
                    TimedTransformation::new(PULSE)
                        .to(Transformation::alpha(0.5))
                        .with_easing(Easing::EaseInOut)
                        .alternate()
                        .with_max_fps(MAX_FPS),
                    cx,
                );
            },
        );
        div()
            .relative()
            .w_full()
            .h_4()
            .refine_style(&style)
            .child(pulse.absolute().top_0().left_0().size_full())
    }
}

#[cfg(all(test, feature = "test-support", not(feature = "gpui-fast")))]
mod tests {
    #[cfg(all(feature = "test-support", not(feature = "gpui-fast")))]
    use super::*;

    /// The pulse owns the animation, not the element's whole opacity: a caller
    /// that dims a placeholder with `Styled::opacity` keeps that factor, the way
    /// nested element opacity composes.
    #[gpui::test]
    fn a_callers_opacity_is_kept_under_the_pulse(cx: &mut gpui::TestAppContext) {
        use gpui::{Context, ParentElement as _, Render, Styled as _, Window, px};

        struct Harness;

        impl Render for Harness {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .w(px(200.))
                    .v_flex()
                    .child(Skeleton::new().w(px(100.)).h(px(10.)))
                    .child(Skeleton::new().w(px(100.)).h(px(10.)).opacity(0.5))
            }
        }

        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(|_, _| Harness);
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
        });

        let skeleton_alpha = cx.update(|_, cx| cx.theme().skeleton.a);
        let alphas: Vec<f32> = cx.update(|window, _| {
            window
                .painted_quads()
                .iter()
                .filter_map(|quad| quad.background.as_solid().map(|color| color.a))
                .collect()
        });

        assert_eq!(alphas.len(), 2, "only the two skeleton placeholders paint");
        // The first frame of the pulse is its fully opaque end, so each quad
        // shows exactly the opacity its caller asked for.
        assert!((alphas[0] - skeleton_alpha).abs() < 0.001);
        assert!(
            (alphas[1] - skeleton_alpha * 0.5).abs() < 0.001,
            "opacity(0.5) must survive the pulse, got {}",
            alphas[1]
        );
    }
}
