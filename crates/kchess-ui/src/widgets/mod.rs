use crate::direction::h_flex;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::icon;
use crate::text;
use crate::theme::{Palette, radii, tint};

pub const PLAYER_LINE: Pixels = px(36.);
pub const STACK_GAP: Pixels = px(8.);

pub const ICON_TARGET: Pixels = px(28.);

pub type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
pub(crate) type OpenHandler = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

pub trait KeyboardFocus: InteractiveElement {
    fn keyboard_focus(self, ring: Hsla) -> Self {
        self.tab_index(0)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .focus_visible(move |style| style.shadow(crate::theme::elevation::ring(ring, px(2.))))
    }
}

impl<E: InteractiveElement> KeyboardFocus for E {}

const PRESSED_OPACITY: f32 = 0.7;

pub trait Pressable: StatefulInteractiveElement + Sized {
    fn pressable(self, palette: &Palette) -> Self {
        self.pressable_fill(palette.accented, palette)
    }

    fn pressable_fill(self, fill: Hsla, palette: &Palette) -> Self {
        let pressed = palette.pressed(fill);
        self.press(|style| style.bg(fill), |style| style.bg(pressed))
    }

    fn pressable_card(self, palette: &Palette) -> Self {
        let (border, fill) = (palette.border_accented, palette.accented);
        self.press(|style| style.border_color(border), |style| style.bg(fill))
    }

    fn pressable_tile(self, palette: &Palette) -> Self {
        let (border, fill) = (palette.border_accented, palette.accented);
        let pressed = palette.pressed(fill);
        self.press(
            |style| style.border_color(border).bg(fill),
            |style| style.bg(pressed),
        )
    }

    fn pressable_text(self, color: Hsla) -> Self {
        self.press(
            |style| style.text_color(color),
            |style| style.opacity(PRESSED_OPACITY),
        )
    }

    fn pressable_link(self) -> Self {
        self.press(
            |style| style.underline(),
            |style| style.opacity(PRESSED_OPACITY),
        )
    }

    fn pressable_ring(self, palette: &Palette) -> Self {
        let ring = |color: Hsla| {
            move |style: StyleRefinement| style.shadow(crate::theme::elevation::ring(color, px(3.)))
        };
        let (hover, pressed) = (palette.border_accented, palette.text_muted);
        self.hover(ring(hover)).active(ring(pressed))
    }

    fn pressable_fade(self, opacity: f32) -> Self {
        self.press(
            |style| style.opacity(opacity),
            |style| style.opacity(opacity - 0.12),
        )
    }

    fn press(
        self,
        hover: impl Fn(StyleRefinement) -> StyleRefinement,
        pressed: impl FnOnce(StyleRefinement) -> StyleRefinement,
    ) -> Self {
        self.hover(&hover).active(|style| pressed(hover(style)))
    }
}

impl<E: StatefulInteractiveElement> Pressable for E {}

pub struct LiveRegion {
    id: ElementId,
    text: SharedString,
    kind: Unseen,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Unseen {
    Live,
    Heading(usize),
}

pub fn live_region(id: impl Into<ElementId>, text: impl Into<SharedString>) -> LiveRegion {
    LiveRegion {
        id: id.into(),
        text: text.into(),
        kind: Unseen::Live,
    }
}

pub fn unseen_heading(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    level: usize,
) -> LiveRegion {
    LiveRegion {
        id: id.into(),
        text: text.into(),
        kind: Unseen::Heading(level),
    }
}

impl Element for LiveRegion {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: Position::Absolute,
            inset: Edges {
                top: px(0.).into(),
                left: px(0.).into(),
                ..Default::default()
            },
            size: size(px(1.).into(), px(1.).into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn a11y_role(&self) -> Option<Role> {
        Some(match self.kind {
            Unseen::Live => Role::Status,
            Unseen::Heading(_) => Role::Heading,
        })
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        node.set_label(self.text.to_string());
        match self.kind {
            Unseen::Live => {
                node.set_value(self.text.to_string());
                node.set_live(accesskit::Live::Polite);
            }
            Unseen::Heading(level) => node.set_level(level),
        }
    }
}

mod badges;
mod cards;
mod dialogs;
mod downloads;
mod highlight;
mod in_view;
mod inputs;
mod long_rows;
mod pager;
mod panel;
mod pills;
mod scroll;
mod status;
#[cfg(test)]
mod tests;

pub use badges::*;
pub use cards::*;
pub use dialogs::*;
pub use downloads::*;
pub use highlight::*;
pub use in_view::*;
pub use inputs::*;
pub use long_rows::*;
pub use pager::*;
pub use panel::*;
pub use pills::*;
pub use scroll::*;
pub use status::*;
