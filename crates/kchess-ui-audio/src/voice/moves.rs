use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use kchess_domain::variant::Setup;
use kchess_ui::text;

use super::control::Control;
use super::{Entry, Heard, VoiceEvent};
use kchess_contracts::types::{VoiceOutcome, VoiceSource, VoiceUpdateFields};
use kchess_domain::voice::{PuzzleCommand, SpokenMove};
use kchess_ui::icon;

pub struct Reply {
    pub said: String,
    pub feedback: String,
    pub understood: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub uci: String,
    pub san: String,
}

pub struct Turn<'a> {
    pub taking: bool,
    pub idle: Option<&'a str>,
    pub immediate: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Nothing,
    Play(String),
}

pub struct Offer {
    pub command: PuzzleCommand,
    pub now: bool,
    pub done: &'static str,
    pub not_now: &'static str,
}

impl Offer {
    pub fn new(
        command: PuzzleCommand,
        now: bool,
        done: &'static str,
        not_now: &'static str,
    ) -> Offer {
        Offer {
            command,
            now,
            done,
            not_now,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Nothing,
    Play(String),
    Command(PuzzleCommand),
}

pub fn offered_grammar(offers: &[Offer]) -> Vec<String> {
    let commands: Vec<PuzzleCommand> = offers.iter().map(|offer| offer.command).collect();
    kchess_domain::voice::commands_grammar(&commands)
}

const FIRST_CHOICE_ID_PAST_BAR_BUTTONS: usize = 10;

pub struct VoiceMoves {
    pub source: VoiceSource,
    pub control: Control,
    pub choices: Vec<Choice>,
    context: String,
    line: Option<Vec<String>>,
    pending: Option<Entry>,
    last_miss: Option<Entry>,
    position_entries: Vec<Entry>,
    position_line: Vec<String>,
}

pub fn spoken_move(text: &str, setup: &Setup) -> SpokenMove {
    match setup.position() {
        Some(pos) => kchess_domain::voice::spoken_move(text, &pos),
        None => {
            crate::log::write(
                kchess_contracts::Level::Warn,
                "voice",
                &format!("a phrase was heard at an illegal position: {}", setup.fen),
            );
            SpokenMove::Invalid
        }
    }
}

fn meant<'a>(before: &[String], line: &'a [String]) -> Option<&'a str> {
    (line.len() == before.len() + 1 && line.starts_with(before))
        .then(|| line[before.len()].as_str())
}

impl VoiceMoves {
    pub fn new(source: VoiceSource, cx: &mut App) -> VoiceMoves {
        VoiceMoves {
            source,
            control: Control::new(true, cx),
            choices: Vec::new(),
            context: String::new(),
            line: None,
            pending: None,
            last_miss: None,
            position_entries: Vec::new(),
            position_line: Vec::new(),
        }
    }

    pub(crate) fn toggle(&mut self, on: bool, grammar: Vec<String>, active: bool, cx: &mut App) {
        self.settle(VoiceOutcome::Abandoned, None, cx);
        self.choices.clear();
        self.control.toggle(on, grammar, active, cx);
    }

    pub fn sync(
        &mut self,
        context: &str,
        line: Option<Vec<String>>,
        grammar: Vec<String>,
        active: bool,
        cx: &mut App,
    ) {
        if context != self.context {
            self.context = context.to_string();
            if !self.choices.is_empty() {
                self.settle(VoiceOutcome::Abandoned, None, cx);
                self.choices.clear();
                self.control.feedback = None;
            }
            self.learn(line.as_deref(), cx);
        }
        self.line = line;
        self.control.sync(grammar, active, cx);
    }

    pub(crate) fn is_on(&self, cx: &App) -> bool {
        self.control.is_on(cx)
    }

    fn record(
        &mut self,
        heard: &Heard,
        outcome: VoiceOutcome,
        parsed: Option<&str>,
        fen: &str,
        track: bool,
        cx: &mut App,
    ) -> Option<Entry> {
        let entry = super::log(
            &super::Attempt {
                source: self.source,
                heard,
                outcome,
                parsed,
                expected: None,
                fen: Some(fen),
            },
            self.last_miss.clone(),
            cx,
        )?;
        if track {
            if self.position_entries.is_empty() {
                self.position_line = self.line.clone().unwrap_or_default();
            }
            self.position_entries.push(entry.clone());
        }
        if matches!(outcome, VoiceOutcome::Invalid | VoiceOutcome::Unclear) {
            self.last_miss = Some(entry.clone());
        }
        Some(entry)
    }

    fn settle(&mut self, outcome: VoiceOutcome, expected: Option<&str>, cx: &App) {
        let Some(attempt) = self.pending.take() else {
            return;
        };
        if !matches!(
            outcome,
            VoiceOutcome::Played | VoiceOutcome::Confirmed | VoiceOutcome::Picked
        ) {
            self.last_miss = Some(attempt.clone());
        }
        let update = VoiceUpdateFields {
            outcome: Some(outcome),
            expected: expected.map(str::to_string),
        };
        super::amend(attempt, update, cx);
    }

    fn learn(&mut self, line: Option<&[String]>, cx: &App) {
        let entries = std::mem::take(&mut self.position_entries);
        let before = std::mem::take(&mut self.position_line);
        self.last_miss = None;
        let Some(san) = line.and_then(|line| meant(&before, line)) else {
            return;
        };
        for entry in entries {
            let update = VoiceUpdateFields {
                outcome: None,
                expected: Some(san.to_string()),
            };
            super::amend(entry, update, cx);
        }
    }

    fn heard(
        &mut self,
        event: &VoiceEvent,
        fen: &str,
        taking: bool,
        cx: &mut App,
    ) -> Option<Heard> {
        if !self.control.owns(event) {
            return None;
        }
        match event {
            VoiceEvent::Missed { heard, .. } => {
                self.missed(heard, fen, taking, cx);
                None
            }
            VoiceEvent::Heard { heard, .. } => Some(heard.clone()),
        }
    }

    fn missed(&mut self, heard: &Heard, fen: &str, taking: bool, cx: &mut App) {
        if self.control.enabled {
            self.record(heard, VoiceOutcome::Unclear, None, fen, taking, cx);
        }
    }

    pub fn hear(
        &mut self,
        event: &VoiceEvent,
        setup: &Setup,
        turn: Turn,
        command: impl FnOnce(&str) -> Option<Reply>,
        cx: &mut App,
    ) -> Option<Action> {
        let heard = self.heard(event, &setup.fen, turn.taking, cx)?;
        Some(self.phrase(&heard, setup, turn, command, cx))
    }

    fn phrase(
        &mut self,
        heard: &Heard,
        setup: &Setup,
        turn: Turn,
        command: impl FnOnce(&str) -> Option<Reply>,
        cx: &mut App,
    ) -> Action {
        let Turn {
            taking,
            idle,
            immediate,
        } = turn;
        if !self.control.enabled {
            return Action::Nothing;
        }
        let fen = setup.fen.clone();
        self.control.heard = Some(heard.text.clone().into());
        if let Some(reply) = command(&heard.text) {
            let outcome = if reply.understood {
                VoiceOutcome::Command
            } else {
                VoiceOutcome::Invalid
            };
            self.record(heard, outcome, Some(&reply.said), &fen, false, cx);
            if !self.choices.is_empty() {
                self.settle(VoiceOutcome::Abandoned, None, cx);
            }
            self.choices.clear();
            self.control.feedback = Some(reply.feedback.into());
            return Action::Nothing;
        }
        if !taking {
            self.record(
                heard,
                VoiceOutcome::Invalid,
                Some(text::audio::NOT_YOUR_MOVE.as_str()),
                &fen,
                false,
                cx,
            );
            self.control.feedback = idle.map(|idle| SharedString::from(idle.to_string()));
            return Action::Nothing;
        }
        let number = kchess_domain::voice::spoken_choice(&heard.text);
        if let Some(number) = number
            && !self.choices.is_empty()
            && !heard.unclear
        {
            self.record(
                heard,
                VoiceOutcome::Command,
                Some(&format!("#{number}")),
                &fen,
                true,
                cx,
            );
            return match self
                .choices
                .get(usize::from(number).saturating_sub(1))
                .cloned()
            {
                Some(choice) => self.choose(choice, VoiceOutcome::Confirmed, cx),
                None => {
                    self.control.feedback =
                        Some(text::audio::CHOOSE_ONE_OF_THE_NUMBERED_MOVES.into());
                    Action::Nothing
                }
            };
        }
        self.hear_move(heard, setup, immediate, &fen, cx)
    }

    fn hear_move(
        &mut self,
        heard: &Heard,
        setup: &Setup,
        immediate: bool,
        fen: &str,
        cx: &mut App,
    ) -> Action {
        let parsed = spoken_move(&heard.text, setup);
        match parsed {
            SpokenMove::Cancel if !heard.unclear => {
                self.record(heard, VoiceOutcome::Command, Some("cancel"), fen, true, cx);
                self.cancel(cx);
                Action::Nothing
            }
            SpokenMove::Confirm if !heard.unclear => {
                self.record(heard, VoiceOutcome::Command, Some("confirm"), fen, true, cx);
                match self.choices.as_slice() {
                    [only] => {
                        let only = only.clone();
                        self.choose(only, VoiceOutcome::Confirmed, cx)
                    }
                    _ => {
                        self.control.feedback = Some(text::audio::SAY_A_MOVE_OR_CHOOSE_ITS.into());
                        Action::Nothing
                    }
                }
            }
            SpokenMove::Move { choices } => {
                let offered: Vec<Choice> = choices
                    .into_iter()
                    .map(|choice| Choice {
                        uci: choice.uci,
                        san: choice.san,
                    })
                    .collect();
                self.offer(heard, offered, immediate, fen, cx)
            }
            _ => {
                self.record(
                    heard,
                    if heard.unclear {
                        VoiceOutcome::Unclear
                    } else {
                        VoiceOutcome::Invalid
                    },
                    None,
                    fen,
                    true,
                    cx,
                );
                self.control.feedback = Some(
                    if heard.unclear {
                        text::audio::DIDNT_CATCH_THAT_REPEAT_OR_TRY.to_string()
                    } else {
                        text::audio::heard_no_legal_move_matches(&heard.text)
                    }
                    .into(),
                );
                Action::Nothing
            }
        }
    }

    pub fn hear_offered(
        &mut self,
        event: &VoiceEvent,
        setup: &Setup,
        turn: Turn,
        offers: &[Offer],
        cx: &mut App,
    ) -> Option<Said> {
        let mut chosen = None;
        let command = |text: &str| {
            let command = kchess_domain::voice::puzzle_command(text)?;
            let offer = offers.iter().find(|offer| offer.command == command)?;
            chosen = offer.now.then_some(command);
            Some(Reply {
                said: command.as_str().into(),
                feedback: if offer.now { offer.done } else { offer.not_now }.into(),
                understood: offer.now,
            })
        };
        let action = self.hear(event, setup, turn, command, cx)?;
        Some(match action {
            Action::Play(uci) => Said::Play(uci),
            Action::Nothing => chosen.map_or(Said::Nothing, Said::Command),
        })
    }

    fn offer(
        &mut self,
        heard: &Heard,
        offered: Vec<Choice>,
        immediate: bool,
        fen: &str,
        cx: &mut App,
    ) -> Action {
        let sans = offered
            .iter()
            .map(|choice| choice.san.as_str())
            .collect::<Vec<_>>()
            .join("|");
        if let ([only], [pending]) = (offered.as_slice(), self.choices.as_slice())
            && only.uci == pending.uci
        {
            let pending = pending.clone();
            self.record(
                heard,
                VoiceOutcome::Command,
                Some(&text::audio::repeat(&sans)),
                fen,
                true,
                cx,
            );
            return self.choose(pending, VoiceOutcome::Confirmed, cx);
        }
        if !self.choices.is_empty() {
            self.settle(VoiceOutcome::Replaced, None, cx);
        }
        let confirm = crate::settings::frontend(cx).voice_confirm_moves;
        if let [only] = offered.as_slice()
            && (immediate || (!confirm && !heard.unclear))
        {
            self.record(heard, VoiceOutcome::Played, Some(&sans), fen, true, cx);
            let only = only.clone();
            return self.choose(only, VoiceOutcome::Played, cx);
        }
        self.pending = self.record(heard, VoiceOutcome::Pending, Some(&sans), fen, true, cx);
        self.control.feedback = Some(
            match offered.as_slice() {
                [only] if heard.unclear => text::audio::did_you_mean_say_confirm_or(&only.san),
                [only] => text::audio::play_say_confirm_or_cancel(&only.san),
                _ => text::audio::SEVERAL_MOVES_MATCH_SAY_ITS_NUMBER.into(),
            }
            .into(),
        );
        self.choices = offered;
        Action::Nothing
    }

    fn choose(&mut self, choice: Choice, outcome: VoiceOutcome, cx: &App) -> Action {
        self.settle(outcome, Some(&choice.san), cx);
        self.choices.clear();
        self.control.feedback = Some(text::audio::played(&choice.san).into());
        Action::Play(choice.uci)
    }

    pub(crate) fn choice_buttons(
        &self,
        id: &'static str,
        pick: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
        cancel: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Vec<AnyElement> {
        let mut buttons: Vec<AnyElement> = self
            .choices
            .iter()
            .enumerate()
            .map(|(index, choice)| {
                let pick = pick.clone();
                let uci = choice.uci.clone();
                Button::new((id, FIRST_CHOICE_ID_PAST_BAR_BUTTONS + index))
                    .small()
                    .outline()
                    .label(format!("{} · {}", index + 1, choice.san))
                    .on_click(move |_, window, cx| pick(uci.clone(), window, cx))
                    .into_any_element()
            })
            .collect();
        if !self.choices.is_empty() {
            buttons.push(
                Button::new((id, 99usize))
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .ghost()
                    .icon(icon("x"))
                    .accessibility_label(text::audio::CANCEL_MOVE)
                    .on_click(move |_, window, cx| cancel(window, cx))
                    .into_any_element(),
            );
        }
        buttons
    }

    pub(crate) fn picked(&mut self, uci: &str, cx: &App) -> Action {
        match self
            .choices
            .iter()
            .find(|choice| choice.uci == uci)
            .cloned()
        {
            Some(choice) => self.choose(choice, VoiceOutcome::Picked, cx),
            None => Action::Nothing,
        }
    }

    pub(crate) fn cancel(&mut self, cx: &App) {
        self.settle(VoiceOutcome::Cancelled, None, cx);
        self.choices.clear();
        self.control.feedback = Some(text::audio::MOVE_CANCELLED.into());
    }
}

pub struct BoardBar {
    pub id: &'static str,
    pub hint: &'static str,
    pub active: bool,
    pub listening: bool,
    pub grammar: Vec<String>,
}

pub struct Access<V> {
    pub write: fn(&mut V) -> &mut VoiceMoves,
    pub play: fn(&mut V, &str, &mut Window, &mut Context<V>),
}

impl<V> Clone for Access<V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<V> Copy for Access<V> {}

pub fn board_bar<V: 'static>(
    state: &VoiceMoves,
    page: WeakEntity<V>,
    access: Access<V>,
    bar: BoardBar,
    cx: &App,
) -> (AnyElement, Option<AnyElement>) {
    let (owner, on) = (state.control.owner, state.is_on(cx));
    let (feedback, heard) = (state.control.feedback.clone(), state.control.heard.clone());
    let (pick, cancel, toggle) = (page.clone(), page.clone(), page);
    let extra = state.choice_buttons(
        bar.id,
        move |uci, window, cx| {
            pick.update(cx, |this, cx| {
                if let Action::Play(uci) = (access.write)(this).picked(&uci, cx) {
                    (access.play)(this, &uci, window, cx);
                }
                cx.notify();
            })
            .ok();
        },
        move |_, cx| {
            cancel
                .update(cx, |this, cx| {
                    (access.write)(this).cancel(cx);
                    cx.notify();
                })
                .ok();
        },
    );
    let (grammar, listening) = (bar.grammar, bar.listening);
    let bar = super::bar::Bar {
        id: bar.id,
        owner,
        enabled: on,
        active: bar.active,
        hint: bar.hint.into(),
        feedback,
        heard,
        extra,
        inline: false,
        end: true,
    };
    let line = super::bar::voice_line(&bar, cx);
    let controls = super::voice_bar(
        bar,
        move |on, _, cx| {
            let grammar = grammar.clone();
            toggle
                .update(cx, |this, cx| {
                    (access.write)(this).toggle(on, grammar, listening, cx);
                    cx.notify();
                })
                .ok();
        },
        cx,
    );
    (controls, line)
}

#[cfg(test)]
mod tests {
    use super::meant;
    use super::{Action, Offer, Said, Setup, SpokenMove, Turn, VoiceMoves, spoken_move};
    use crate::voice::{Heard, VoiceEvent};
    use kchess_contracts::types::VoiceSource;
    use kchess_domain::voice::PuzzleCommand;

    #[gpui_kit::test]
    fn a_board_acts_only_on_its_own_clear_phrases(cx: &mut gpui_kit::TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            let script = kchess_ui_app::scripted::start(cx);
            kchess_ui_app::settings::init_for_tests(cx);
            crate::voice::init(cx);
            script
        });
        script.answer::<kchess_contracts::calls::SaveVoiceAttempt>(1);
        cx.update(|cx| {
            let start = Setup::standard();
            let turn = |taking| Turn {
                taking,
                idle: Some("Wait for your move"),
                immediate: true,
            };
            let mut board = VoiceMoves::new(VoiceSource::Puzzles, cx);
            let mut other = VoiceMoves::new(VoiceSource::Puzzles, cx);
            let theirs = other.control.hear_clearly("e four");
            assert_eq!(board.hear(&theirs, &start, turn(true), |_| None, cx), None);
            let mine = board.control.hear_clearly("e four");
            let unsure = VoiceEvent::Missed {
                owner: board.control.owner,
                heard: Heard::clear("e four"),
            };
            assert_eq!(board.hear(&unsure, &start, turn(true), |_| None, cx), None);
            assert_eq!(board.control.feedback, None);
            assert_eq!(
                board.hear(&mine, &start, turn(false), |_| None, cx),
                Some(Action::Nothing)
            );
            assert_eq!(
                board.control.feedback.as_ref().map(ToString::to_string),
                Some("Wait for your move".to_string())
            );
            assert_eq!(
                board.hear(&mine, &start, turn(true), |_| None, cx),
                Some(Action::Play("e2e4".into()))
            );
            let offers = [Offer::new(PuzzleCommand::Hint, true, "Hint", "No hint")];
            let hint = board.control.hear_clearly("hint");
            assert_eq!(
                board.hear_offered(&hint, &start, turn(true), &offers, cx),
                Some(Said::Command(PuzzleCommand::Hint))
            );
            let not_now = [Offer::new(PuzzleCommand::Hint, false, "Hint", "No hint")];
            assert_eq!(
                board.hear_offered(&hint, &start, turn(true), &not_now, cx),
                Some(Said::Nothing)
            );
            assert_eq!(
                board.control.feedback.as_ref().map(ToString::to_string),
                Some("No hint".to_string())
            );
        });
        cx.run_until_parked();
        assert!(script.count::<kchess_contracts::calls::SaveVoiceAttempt>() >= 1);
    }

    #[test]
    fn spoken_words_become_legal_moves() {
        let start = Setup::standard();
        let first = |text: &str| match spoken_move(text, &start) {
            SpokenMove::Move { choices } => choices[0].clone(),
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(first("e four").uci, "e2e4");
        assert_eq!(first("e four").san, "e4");
        assert_eq!(first("knight f three").uci, "g1f3");
        assert_eq!(spoken_move("confirm", &start), SpokenMove::Confirm);
        let empty = Setup::standard_at("8/8/8/8/8/8/8/8 w - - 0 1");
        assert_eq!(spoken_move("e four", &empty), SpokenMove::Invalid);
    }

    #[test]
    fn phrases_learn_the_move_played_next_and_nothing_else() {
        let line = |sans: &[&str]| sans.iter().map(|san| san.to_string()).collect::<Vec<_>>();
        assert_eq!(meant(&line(&["e4"]), &line(&["e4", "e5"])), Some("e5"));
        assert_eq!(meant(&[], &line(&["d4"])), Some("d4"));

        assert_eq!(meant(&line(&["e4", "e5"]), &line(&["e4"])), None);
        assert_eq!(meant(&line(&["e4"]), &line(&["e4", "e5", "Nf3"])), None);
        assert_eq!(meant(&line(&["e4"]), &line(&["d4", "d5"])), None);
    }
}
