use gpui_kit::component::IndexPath;
use gpui_kit::component::select::{Select, SelectEvent};
use gpui_kit::*;
use kchess_contracts::types::{SettingsFields, SpeakMoves, SpeechRate};
use kchess_ui::text;
use kchess_ui::theme::Palette;
use kchess_ui_app::settings::{AppSettings, SettingKey};
use kchess_ui_board::speech::{self, Failure};

use crate::rows::Rows;
use crate::{Choices, SettingsPage, defaults, labels_of, name_of, widgets};

pub(crate) const WHOSE_MOVES: [(SpeakMoves, text::Message); 3] = [
    (SpeakMoves::Off, text::settings::SPEAK_NO_MOVES),
    (SpeakMoves::Opponent, text::settings::SPEAK_OPPONENTS_MOVES),
    (SpeakMoves::All, text::settings::SPEAK_ALL_MOVES),
];

pub(crate) const SPEEDS: [(SpeechRate, text::Message); 3] = [
    (SpeechRate::Slow, text::settings::SPEECH_SLOW),
    (SpeechRate::Normal, text::settings::SPEECH_NORMAL),
    (SpeechRate::Fast, text::settings::SPEECH_FAST),
];

fn row_of<T: PartialEq>(choices: &[(T, text::Message)], chosen: T) -> Option<IndexPath> {
    choices
        .iter()
        .position(|(choice, _)| *choice == chosen)
        .map(IndexPath::new)
}

fn failure_message(failure: Failure) -> text::Message {
    match failure {
        Failure::NoVoice if cfg!(target_os = "linux") => text::settings::SPEECH_NEEDS_ESPEAK,
        Failure::NoVoice => text::settings::SPEECH_NEEDS_A_VOICE,
        Failure::Failed => text::settings::SPEECH_FAILED,
    }
}

#[derive(Clone)]
pub(crate) struct Pickers {
    pub(crate) moves: Entity<Choices>,
    pub(crate) speed: Entity<Choices>,
}

impl Pickers {
    pub(crate) fn new(
        handle: &Entity<AppSettings>,
        window: &mut Window,
        cx: &mut Context<SettingsPage>,
    ) -> Self {
        let (moves, speed) = Self::shown(handle, cx);
        Pickers {
            moves: cx
                .new(|cx| kchess_ui::relabel::select(labels_of(&WHOSE_MOVES), moves, window, cx)),
            speed: cx.new(|cx| kchess_ui::relabel::select(labels_of(&SPEEDS), speed, window, cx)),
        }
    }

    fn shown(handle: &Entity<AppSettings>, cx: &App) -> (Option<IndexPath>, Option<IndexPath>) {
        let frontend = &handle.read(cx).settings.frontend;
        (
            row_of(&WHOSE_MOVES, frontend.speak_moves),
            row_of(&SPEEDS, frontend.speech_rate),
        )
    }

    pub(crate) fn follow(&self, handle: &Entity<AppSettings>, window: &mut Window, cx: &mut App) {
        let (moves, speed) = Self::shown(handle, cx);
        for (picker, row) in [(&self.moves, moves), (&self.speed, speed)] {
            picker.update(cx, |state, cx| {
                if state.selected_index(cx) != row {
                    state.set_selected_index(row, window, cx);
                }
            });
        }
    }

    pub(crate) fn rows(
        &self,
        rows: Rows,
        settings: &SettingsFields,
        palette: &Palette,
        cx: &App,
    ) -> Rows {
        let speaks = settings.frontend.speak_moves != SpeakMoves::Off;
        let failure = speech::failure(cx).filter(|_| speaks);
        rows.row(
            text::settings::SPEAK_MOVES,
            failure.map(|failure| failure_message(failure).into()),
            widgets::setting_field(
                Select::new(&self.moves).accessibility_label(text::settings::SPEAK_MOVES),
            ),
            Some(defaults::Reset::new(
                SettingKey::SpeakMoves,
                settings,
                |d| name_of(&WHOSE_MOVES, d.frontend.speak_moves),
            )),
            palette,
        )
        .row(
            text::settings::SPEECH_SPEED,
            None,
            widgets::setting_field(
                Select::new(&self.speed)
                    .disabled(!speaks)
                    .accessibility_label(text::settings::SPEECH_SPEED),
            ),
            Some(defaults::Reset::new(
                SettingKey::SpeechRate,
                settings,
                |d| name_of(&SPEEDS, d.frontend.speech_rate),
            )),
            palette,
        )
    }
}

impl SettingsPage {
    pub(super) fn follow_spoken_moves(
        pickers: &Pickers,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let mut following = vec![
            cx.subscribe(&pickers.moves, Self::speak_moves_chosen),
            cx.subscribe(&pickers.speed, Self::speech_speed_chosen),
        ];
        following
            .extend(speech::handle(cx).map(|speech| cx.observe(&speech, |_, _, cx| cx.notify())));
        following
    }

    fn speak_moves_chosen(
        &mut self,
        state: Entity<Choices>,
        _: &SelectEvent<Vec<SharedString>>,
        cx: &mut Context<Self>,
    ) {
        let row = state.read(cx).selected_index(cx).map(|index| index.row);
        if let Some(&(chosen, _)) = row.and_then(|row| WHOSE_MOVES.get(row)) {
            crate::settings::change(cx, move |s| s.frontend.speak_moves = chosen);
            if chosen == SpeakMoves::Off {
                speech::hush(cx);
            } else {
                speech::say_sample(cx);
            }
        }
    }

    fn speech_speed_chosen(
        &mut self,
        state: Entity<Choices>,
        _: &SelectEvent<Vec<SharedString>>,
        cx: &mut Context<Self>,
    ) {
        let row = state.read(cx).selected_index(cx).map(|index| index.row);
        if let Some(&(chosen, _)) = row.and_then(|row| SPEEDS.get(row)) {
            crate::settings::change(cx, move |s| s.frontend.speech_rate = chosen);
            speech::say_sample(cx);
        }
    }
}
