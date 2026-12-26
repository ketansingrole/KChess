use gpui_kit::base::LayoutDirection;
use gpui_kit::{AbsoluteLength, App, DefiniteLength, Div, Length, Styled, px};

use crate::text;

pub fn is_right_to_left() -> bool {
    text::language().is_right_to_left()
}

pub fn layout_direction() -> LayoutDirection {
    if is_right_to_left() {
        LayoutDirection::Rtl
    } else {
        LayoutDirection::Ltr
    }
}

pub fn follow_language(cx: &mut App) {
    layout_direction().set_global(cx);
}

pub fn h_flex() -> Div {
    let row = gpui_kit::component::h_flex();
    if is_right_to_left() {
        row.flex_row_reverse()
    } else {
        row
    }
}

pub fn mirrored_icon_name(name: &'static str) -> &'static str {
    if !is_right_to_left() {
        return name;
    }
    match name {
        "chevron-left" => "chevron-right",
        "chevron-right" => "chevron-left",
        "arrow-left" => "arrow-right",
        "arrow-right" => "arrow-left",
        "panel-left" => "panel-right",
        "panel-right" => "panel-left",
        "skip-back" => "skip-forward",
        "skip-forward" => "skip-back",
        other => other,
    }
}

macro_rules! edge {
    ($name:ident, $start:ident, $end:ident, $len:ty) => {
        fn $name(self, length: impl Into<$len> + Clone) -> Self {
            if is_right_to_left() {
                self.$end(length)
            } else {
                self.$start(length)
            }
        }
    };
}

pub trait LogicalEdges: Styled + Sized {
    edge!(pad_start, pl, pr, DefiniteLength);
    edge!(pad_end, pr, pl, DefiniteLength);
    edge!(margin_start, ml, mr, Length);
    edge!(margin_end, mr, ml, Length);
    edge!(inset_start, left, right, Length);
    edge!(inset_end, right, left, Length);
    edge!(rounded_top_start, rounded_tl, rounded_tr, AbsoluteLength);
    edge!(rounded_top_end, rounded_tr, rounded_tl, AbsoluteLength);
    edge!(rounded_bottom_start, rounded_bl, rounded_br, AbsoluteLength);
    edge!(rounded_bottom_end, rounded_br, rounded_bl, AbsoluteLength);
    edge!(rounded_start, rounded_l, rounded_r, AbsoluteLength);
    edge!(rounded_end, rounded_r, rounded_l, AbsoluteLength);

    fn border_start(mut self, width: impl Into<AbsoluteLength>) -> Self {
        let width = Some(width.into());
        let widths = &mut self.style().border_widths;
        if is_right_to_left() {
            widths.right = width;
        } else {
            widths.left = width;
        }
        self
    }

    fn border_end(mut self, width: impl Into<AbsoluteLength>) -> Self {
        let width = Some(width.into());
        let widths = &mut self.style().border_widths;
        if is_right_to_left() {
            widths.left = width;
        } else {
            widths.right = width;
        }
        self
    }

    fn inset_start_0(self) -> Self {
        self.inset_start(px(0.))
    }

    fn inset_end_0(self) -> Self {
        self.inset_end(px(0.))
    }

    fn border_start_1(self) -> Self {
        self.border_start(px(1.))
    }

    fn border_end_1(self) -> Self {
        self.border_end(px(1.))
    }

    fn flex_reading_row(self) -> Self {
        if is_right_to_left() {
            self.flex().flex_row_reverse()
        } else {
            self.flex().flex_row()
        }
    }

    fn text_align_start(self) -> Self {
        if is_right_to_left() {
            self.text_right()
        } else {
            self.text_left()
        }
    }

    fn text_align_end(self) -> Self {
        if is_right_to_left() {
            self.text_left()
        } else {
            self.text_right()
        }
    }

    fn justify_row_start(mut self) -> Self {
        self.style().justify_content = Some(gpui_kit::JustifyContent::FlexStart);
        self
    }

    fn justify_row_end(mut self) -> Self {
        self.style().justify_content = Some(gpui_kit::JustifyContent::FlexEnd);
        self
    }
}

impl<T: Styled + Sized> LogicalEdges for T {}

#[cfg(test)]
mod tests;
