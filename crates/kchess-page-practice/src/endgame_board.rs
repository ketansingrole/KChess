use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, Icon, v_flex};
use gpui_kit::*;
use kchess_ui::text;
use kchess_ui::theme::font;
use shakmaty::Color;

use super::engine_move::{EngineMove, HasEngine};
use crate::board::{Arrow, BoardEvent, BoardState, ChessBoard};
use crate::game::surface::MoveBox;
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::theme::Palette;
use crate::voice::VoiceEvent;
use crate::voice::moves::{Access, BoardBar, Offer, VoiceMoves, board_bar, offered_grammar};
use crate::widgets::{self, Tone};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PlayLayout, tab_bar_height};

pub(crate) trait PlaysOut: HasEngine {
    fn play_mut(&mut self) -> &mut Play;
    fn setup(&self) -> Setup;
    fn on_move(&mut self, uci: &str, cx: &mut Context<Self>);
    fn redraw(&mut self, cx: &mut Context<Self>);
    fn voice_heard(&mut self, event: &VoiceEvent, cx: &mut Context<Self>);

    fn typed_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let setup = self.setup();
        if let Some(uci) = self.play_mut().move_box.take_at(&setup, window, cx) {
            self.on_move(&uci, cx);
        }
    }
}

pub(crate) struct Play {
    pub board: Entity<ChessBoard>,
    pub move_box: MoveBox,
    pub voice: VoiceMoves,
    pub layout: PlayLayout,
    pub _subscriptions: Vec<Subscription>,
}

impl Play {
    pub(crate) fn new<V: PlaysOut>(window: &mut Window, cx: &mut Context<V>) -> Play {
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let (move_box, typed) = MoveBox::new(V::typed_move, window, cx);
        let settings = cx.global::<SettingsHandle>().0.clone();
        let voice = crate::voice::handle(cx);
        let subscriptions = vec![
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.on_move(uci, cx);
                }
            }),
            typed,
            cx.subscribe(&settings, |this, _, _: &SettingsChanged, cx| {
                this.redraw(cx)
            }),
            cx.subscribe(&voice, |this, _, event: &VoiceEvent, cx| {
                this.voice_heard(event, cx)
            }),
            cx.observe(&voice, |_, _, cx| cx.notify()),
        ];
        Play {
            board,
            move_box,
            voice: VoiceMoves::new(crate::voice::VoiceSource::Endgames, cx),
            layout: PlayLayout::under(tab_bar_height::<crate::Tab, _>, cx),
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn redraw<V: 'static>(
        &self,
        shown: &Shown,
        marks: impl FnOnce(&mut BoardState),
        cx: &mut Context<V>,
    ) {
        let Some(state) = shown.state(marks, cx) else {
            return;
        };
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
        cx.notify();
    }

    pub(crate) fn sync_voice(
        &mut self,
        context: &str,
        line: Vec<String>,
        offers: &[Offer],
        listening: bool,
        cx: &mut App,
    ) {
        self.voice
            .sync(context, Some(line), offered_grammar(offers), listening, cx);
    }
}

pub(crate) fn voice_bar<V: PlaysOut>(
    voice: &VoiceMoves,
    (id, hint): (&'static str, &'static str),
    listening: bool,
    offers: &[Offer],
    cx: &Context<V>,
) -> (AnyElement, Option<AnyElement>) {
    board_bar(
        voice,
        cx.entity().downgrade(),
        Access {
            write: |this: &mut V| &mut this.play_mut().voice,
            play: |this: &mut V, uci, _, cx| this.on_move(uci, cx),
        },
        BoardBar {
            id,
            hint,
            active: listening,
            listening,
            grammar: offered_grammar(offers),
        },
        cx,
    )
}

pub(crate) fn board_column(
    id: &'static str,
    board_size: Pixels,
    play: &Play,
    your_turn: bool,
    (voice, voice_line): (AnyElement, Option<AnyElement>),
    palette: &Palette,
) -> impl IntoElement + use<> {
    let entry = widgets::move_entry(&play.move_box.input, your_turn, palette);
    v_flex()
        .id(id)
        .test_support()
        .w(board_size)
        .flex_none()
        .gap(widgets::STACK_GAP)
        .child(crate::board::resizable(&play.board))
        .child(widgets::input_row(entry, voice))
        .children(voice_line)
        .children(play.move_box.message(palette))
}

pub(crate) fn engine_error(engine: &EngineMove, palette: &Palette) -> Option<Div> {
    engine.error.as_ref().map(|error| {
        div()
            .text_size(font::SMALL)
            .text_color(palette.error)
            .child(text::said(error))
    })
}

pub(crate) fn engine_missing(to: &str) -> (Tone, Icon, String, Option<String>) {
    (
        Tone::Alert,
        icon("triangle-alert"),
        kchess_ui_nav::engine_setup::TITLE.to_string(),
        Some(kchess_ui_nav::engine_setup::detail(to)),
    )
}

pub(crate) fn hint_button(id: &'static str, enabled: bool) -> Button {
    Button::new(id)
        .outline()
        .icon(icon("lightbulb"))
        .label(text::practice::HINT)
        .disabled(!enabled)
}

pub(crate) fn takeback_button(id: &'static str, enabled: bool) -> Button {
    Button::new(id)
        .outline()
        .icon(icon("undo-2"))
        .label(text::practice::TAKE_BACK)
        .disabled(!enabled)
}

pub(crate) fn flip_button(id: &'static str) -> Button {
    Button::new(id)
        .outline()
        .icon(icon("arrow-up-down"))
        .tooltip_with_action(text::FLIP_BOARD, &kchess_ui_board::FlipBoard, None)
        .accessibility_label(text::FLIP_BOARD)
}

pub(crate) fn last_move(
    moves: &[String],
    fen_after: impl FnOnce(&[String]) -> String,
) -> Option<(String, &str)> {
    moves
        .split_last()
        .map(|(last, earlier)| (fen_after(earlier), last.as_str()))
}

pub(crate) fn move_squares(fen: &str, uci: &str) -> Option<(shakmaty::Square, shakmaty::Square)> {
    let squares = kchess_domain::training::puzzle::move_squares(fen, uci)?;
    Some((
        squares.first()?.parse().ok()?,
        squares.get(1)?.parse().ok()?,
    ))
}

pub(crate) fn taken_back(moves: &[String], yours: impl Fn(&[String]) -> bool) -> Vec<String> {
    let mut kept = moves.to_vec();
    kept.pop();
    while !kept.is_empty() && !yours(&kept) {
        kept.pop();
    }
    kept
}

pub(crate) struct Shown<'a> {
    pub fen: &'a str,
    pub last: Option<(&'a str, &'a str)>,
    pub player: Color,
    pub flipped: bool,
    pub your_turn: bool,
    pub hint: Option<&'a str>,
    pub reveal: bool,
}

impl Shown<'_> {
    fn state(&self, marks: impl FnOnce(&mut BoardState), cx: &App) -> Option<BoardState> {
        let position = kchess_domain::rules::setup_start(Variant::Standard, self.fen)?;
        let last = self
            .last
            .and_then(|(before, uci)| move_squares(before, uci));
        let orientation = if self.flipped {
            !self.player
        } else {
            self.player
        };
        let movable = self.your_turn.then_some(self.player);
        let mut state = BoardState::of(&position, orientation, movable, last);
        marks(&mut state);
        if let Some((from, to)) = self.hint.and_then(|hint| move_squares(self.fen, hint)) {
            state.arrows.push(Arrow::hint(from, to));
        }
        state.blindfold = crate::settings::frontend(cx).blindfold && !self.reveal;
        Some(state)
    }
}

#[cfg(test)]
mod tests {
    use super::taken_back;

    #[test]
    fn a_takeback_goes_back_to_your_previous_turn() {
        let moves: Vec<String> = ["e2e4", "e7e5", "g1f3", "b8c6"].map(String::from).to_vec();
        let yours = |kept: &[String]| kept.len().is_multiple_of(2);
        assert_eq!(taken_back(&moves, yours), ["e2e4", "e7e5"]);
        assert_eq!(taken_back(&moves[..3], yours), ["e2e4", "e7e5"]);
        assert!(taken_back(&moves[..1], yours).is_empty());
        assert!(taken_back(&[], yours).is_empty());
    }
}
