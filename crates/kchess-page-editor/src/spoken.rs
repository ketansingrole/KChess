use gpui_kit::*;
use kchess_domain::voice::{self, EditorAction};
use kchess_ui::text;
use kchess_ui_audio::voice::{Attempt, VoiceEvent, VoiceOutcome, VoiceSource};
use shakmaty::Color;

use crate::EditorPage;

impl EditorPage {
    pub(crate) fn voice_heard(
        &mut self,
        event: &VoiceEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.voice.owns(event) || !self.voice.enabled {
            return;
        }
        let heard = match event {
            VoiceEvent::Missed { heard, .. } => {
                let attempt = Attempt {
                    source: VoiceSource::Editor,
                    heard,
                    outcome: VoiceOutcome::Unclear,
                    parsed: None,
                    expected: None,
                    fen: None,
                };
                kchess_ui_audio::voice::log(&attempt, None, cx);
                return;
            }
            VoiceEvent::Heard { heard, .. } => heard,
        };
        let action = voice::spoken_edit(&heard.text, self.last_color);
        let fen = self.problem().is_none().then(|| self.fen());
        let parsed = action
            .as_ref()
            .and_then(|action| serde_json::to_string(action).ok());
        let attempt = Attempt {
            source: VoiceSource::Editor,
            heard,
            outcome: if action.is_some() {
                VoiceOutcome::Command
            } else if heard.unclear {
                VoiceOutcome::Unclear
            } else {
                VoiceOutcome::Invalid
            },
            parsed: parsed.as_deref(),
            expected: None,
            fen: fen.as_deref(),
        };
        kchess_ui_audio::voice::log(&attempt, None, cx);
        let side = |color: &str| {
            if color == "white" {
                text::SIDE_WHITE
            } else {
                text::SIDE_BLACK
            }
        };
        let feedback = match action {
            Some(EditorAction::Place {
                square,
                color,
                role,
            }) => {
                self.last_color = if color == "white" { "white" } else { "black" };
                self.put_piece(&square, Some((color.as_str(), role)), cx);
                text::editor::on(side(&color), text::piece_named(role), square.to_uppercase())
            }
            Some(EditorAction::Remove { square }) => {
                self.put_piece(&square, None, cx);
                text::editor::cleared(square.to_uppercase())
            }
            Some(EditorAction::Clear) => {
                self.clear_board(cx);
                text::editor::BOARD_CLEARED.into()
            }
            Some(EditorAction::Start) => {
                self.start_position(cx);
                text::editor::STARTING_POSITION.into()
            }
            Some(EditorAction::Turn { color }) => {
                self.set_turn(
                    if color == "white" {
                        Color::White
                    } else {
                        Color::Black
                    },
                    cx,
                );
                text::editor::to_move(side(&color))
            }
            Some(EditorAction::Flip) => {
                self.flip(cx);
                text::editor::BOARD_FLIPPED.into()
            }
            Some(EditorAction::Analyze) => match self.problem() {
                Some(problem) => text::editor::cant_analyse_yet(&problem),
                None => {
                    self.analyse(window, cx);
                    String::new()
                }
            },
            _ if heard.unclear => text::editor::DIDNT_CATCH_THAT_TRY_WHITE_KNIGHT.into(),
            _ => text::editor::heard_try_white_knight_f_three(&heard.text),
        };
        self.voice.feedback = (!feedback.is_empty()).then(|| feedback.into());
        cx.notify();
    }
}
