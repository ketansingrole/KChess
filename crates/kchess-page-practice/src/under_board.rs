use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::text;

use crate::theme::Palette;
use crate::widgets;

const FILES: &str = "abcdefgh";
const RANKS: &str = "12345678";

pub(crate) fn height() -> Pixels {
    widgets::STACK_GAP + widgets::PLAYER_LINE
}

pub(crate) struct SquareBox {
    input: Entity<InputState>,
}

impl SquareBox {
    pub(crate) fn new<V: 'static>(
        typed: fn(&mut V, &str, &mut Context<V>),
        window: &mut Window,
        cx: &mut Context<V>,
    ) -> (SquareBox, Subscription) {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::practice::TYPE_A_SQUARE,
                window,
                cx,
            )
        });
        let subscription =
            cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let value = input.read(cx).value().to_lowercase();
                let (kept, square) = square_typed(&value);
                if let Some(square) = square {
                    typed(this, &square, cx);
                }
                if value != kept {
                    input.update(cx, |input, cx| input.set_value(kept, window, cx));
                }
            });
        (SquareBox { input }, subscription)
    }

    pub(crate) fn focused(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    pub(crate) fn clear(&self, window: &mut Window, cx: &mut App) {
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
    }

    fn entry(&self, enabled: bool, palette: &Palette) -> Div {
        widgets::text_entry(
            &self.input,
            enabled,
            text::practice::TYPE_THE_SQUARE.as_str(),
            false,
            palette,
        )
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }
}

fn square_typed(value: &str) -> (String, Option<String>) {
    let mut chars = value.chars().filter(|c| !c.is_whitespace());
    match (chars.next(), chars.next()) {
        (Some(file), Some(rank)) if FILES.contains(file) && RANKS.contains(rank) => {
            (String::new(), Some(format!("{file}{rank}")))
        }
        (Some(file), _) if FILES.contains(file) => (file.to_string(), None),
        _ => (String::new(), None),
    }
}

pub(crate) fn row(
    square: Option<(&SquareBox, bool)>,
    voice: Option<AnyElement>,
    palette: &Palette,
) -> Div {
    let entry = square.map_or_else(div, |(square, enabled)| square.entry(enabled, palette));
    match voice {
        Some(voice) => widgets::input_row(entry, voice),
        None => widgets::lone_entry(entry),
    }
    .h(widgets::PLAYER_LINE)
}

pub(crate) fn column(
    id: &'static str,
    board_size: Pixels,
    board: impl IntoElement,
    row: Div,
    voice_line: Option<AnyElement>,
) -> impl IntoElement {
    v_flex()
        .id(id)
        .test_support()
        .w(board_size)
        .flex_none()
        .gap(widgets::STACK_GAP)
        .child(board)
        .child(row)
        .children(voice_line)
}

#[cfg(test)]
mod tests {
    use super::square_typed;

    #[test]
    fn a_square_answers_once_typed_whole() {
        assert_eq!(square_typed(""), (String::new(), None));
        assert_eq!(square_typed("e"), ("e".into(), None));
        assert_eq!(square_typed("e4"), (String::new(), Some("e4".into())));
        assert_eq!(square_typed("e 4"), (String::new(), Some("e4".into())));

        assert_eq!(square_typed("4"), (String::new(), None));
        assert_eq!(square_typed("x"), (String::new(), None));
        assert_eq!(square_typed("ex"), ("e".into(), None));
        assert_eq!(square_typed("e9"), ("e".into(), None));
    }
}
