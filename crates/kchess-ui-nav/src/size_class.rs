use gpui_kit::*;

use crate::play_layout::page_area;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SizeClass {
    Compact,
    Medium,
    Expanded,
    Large,
}

pub const MEDIUM_FROM: Pixels = px(640.);
pub const EXPANDED_FROM: Pixels = px(840.);
pub const LARGE_FROM: Pixels = px(1200.);

impl SizeClass {
    pub fn of(width: Pixels) -> SizeClass {
        if width < MEDIUM_FROM {
            SizeClass::Compact
        } else if width < EXPANDED_FROM {
            SizeClass::Medium
        } else if width < LARGE_FROM {
            SizeClass::Expanded
        } else {
            SizeClass::Large
        }
    }

    pub fn of_page(window: &Window) -> SizeClass {
        SizeClass::of(page_area(window).map_or(window.viewport_size().width, |area| area.width))
    }

    pub fn is_compact(self) -> bool {
        self == SizeClass::Compact
    }

    pub fn is_expanded_or_larger(self) -> bool {
        self >= SizeClass::Expanded
    }
}

#[cfg(test)]
mod tests {
    use super::SizeClass;
    use gpui_kit::px;

    #[test]
    fn each_class_starts_at_its_breakpoint() {
        assert_eq!(SizeClass::of(px(320.)), SizeClass::Compact);
        assert_eq!(SizeClass::of(px(639.)), SizeClass::Compact);
        assert_eq!(SizeClass::of(px(640.)), SizeClass::Medium);
        assert_eq!(SizeClass::of(px(839.)), SizeClass::Medium);
        assert_eq!(SizeClass::of(px(840.)), SizeClass::Expanded);
        assert_eq!(SizeClass::of(px(1199.)), SizeClass::Expanded);
        assert_eq!(SizeClass::of(px(1200.)), SizeClass::Large);
    }

    #[test]
    fn the_smallest_window_with_the_sidebar_closed_is_not_compact() {
        let (width, _) = crate::interface_zoom::SMALLEST_WINDOW_AT_100;
        assert_eq!(SizeClass::of(px(width)), SizeClass::Medium);
    }

    #[test]
    fn classes_order_from_compact_to_large() {
        assert!(SizeClass::Compact < SizeClass::Medium);
        assert!(SizeClass::Medium < SizeClass::Expanded);
        assert!(SizeClass::Expanded.is_expanded_or_larger());
        assert!(SizeClass::Large.is_expanded_or_larger());
        assert!(!SizeClass::Medium.is_expanded_or_larger());
        assert!(SizeClass::Compact.is_compact());
    }
}
