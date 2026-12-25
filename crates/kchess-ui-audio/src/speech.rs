mod words;

use std::collections::VecDeque;
use std::time::Duration;

use gpui_kit::*;
use kchess_contracts::check::SpokenWords;
use kchess_contracts::types::{SpeakMoves, SpeechLanguage};
use kchess_contracts::voice::Speech as Made;
use kchess_contracts::{Level, calls};
use kchess_domain::color::Color;
use kchess_domain::games::Outcome;
use kchess_ui::text::{self, Language};

use crate::core::AppCore;
use crate::log::ResultExt as _;

pub use words::{move_words, result_words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    NoVoice,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Player,
    Opponent,
}

const ROOM_ECHO: Duration = Duration::from_millis(250);

// gpui-lints: allow(literal_text) notation, read into words before it is said
const SAMPLE_MOVE: &str = "Nxf3+";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Move,
    Result,
}

fn spoken_language(language: Language) -> SpeechLanguage {
    match language {
        Language::English | Language::Pseudo | Language::PseudoRightToLeft => {
            SpeechLanguage::English
        }
        Language::German => SpeechLanguage::German,
        Language::Arabic => SpeechLanguage::Arabic,
        Language::Spanish => SpeechLanguage::Spanish,
        Language::French => SpeechLanguage::French,
        Language::Portuguese => SpeechLanguage::Portuguese,
        Language::Russian => SpeechLanguage::Russian,
        Language::Hindi => SpeechLanguage::Hindi,
    }
}

pub struct Speech {
    waiting: VecDeque<(Kind, String)>,
    speaking: Option<Task<()>>,
    failure: Option<Failure>,
}

struct SpeechHandle(Entity<Speech>);

impl Global for SpeechHandle {}

pub fn init(cx: &mut App) {
    let speech = cx.new(|_| Speech {
        waiting: VecDeque::new(),
        speaking: None,
        failure: None,
    });
    cx.set_global(SpeechHandle(speech));
}

pub fn handle(cx: &App) -> Option<Entity<Speech>> {
    cx.try_global::<SpeechHandle>()
        .map(|SpeechHandle(speech)| speech.clone())
}

pub fn failure(cx: &App) -> Option<Failure> {
    handle(cx).and_then(|speech| speech.read(cx).failure)
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub struct Spoken(pub Vec<String>);

#[cfg(any(test, feature = "test-support"))]
impl Global for Spoken {}

pub fn say_move(san: &str, by: By, cx: &mut App) {
    let spoken = match crate::settings::frontend(cx).speak_moves {
        SpeakMoves::Off => false,
        SpeakMoves::Opponent => by == By::Opponent,
        SpeakMoves::All => true,
    };
    if spoken && let Some(words) = move_words(san) {
        say(Kind::Move, words, cx);
    }
}

pub fn say_result(outcome: Outcome, player: Option<Color>, cx: &mut App) {
    let frontend = crate::settings::frontend(cx);
    if frontend.speak_moves != SpeakMoves::Off && frontend.speak_results {
        say(Kind::Result, result_words(outcome, player), cx);
    }
}

pub fn say_sample(cx: &mut App) {
    if let Some(words) = move_words(SAMPLE_MOVE) {
        say(Kind::Move, words, cx);
    }
}

pub fn hush(cx: &mut App) {
    if let Some(speech) = handle(cx) {
        speech.update(cx, |speech, cx| {
            if speech.is_speaking() {
                speech.stop();
                cx.notify();
            }
        });
    }
}

fn say(kind: Kind, words: String, cx: &mut App) {
    #[cfg(any(test, feature = "test-support"))]
    if cx.has_global::<Spoken>() {
        cx.global_mut::<Spoken>().0.push(words.clone());
    }
    if let Some(speech) = handle(cx) {
        speech.update(cx, |speech, cx| speech.say(kind, words, cx));
    }
}

impl Speech {
    pub fn is_speaking(&self) -> bool {
        self.speaking.is_some()
    }

    fn stop(&mut self) {
        self.waiting.clear();
        self.speaking = None;
    }

    fn say(&mut self, kind: Kind, words: String, cx: &mut Context<Self>) {
        match kind {
            Kind::Move => {
                self.waiting.retain(|(waiting, _)| *waiting == Kind::Result);
                self.waiting.push_front((kind, words));
                self.speaking = None;
            }
            Kind::Result => self.waiting.push_back((kind, words)),
        }
        if self.speaking.is_none() {
            self.speaking = Some(cx.spawn(async move |this, cx| Self::speak(this, cx).await));
        }
        cx.notify();
    }

    async fn speak(this: WeakEntity<Self>, cx: &mut AsyncApp) {
        loop {
            let next = this.update(cx, |this, cx| {
                let (_, words) = this.waiting.pop_front()?;
                let language = text::language();
                let rate = crate::settings::frontend(cx).speech_rate;
                Some(calls::build(|| {
                    Ok(calls::VoiceSpeak {
                        words: SpokenWords::new(words)?,
                        language: spoken_language(language),
                        rate,
                        systems_language: text::system_language() == Some(language),
                    })
                }))
            });
            let Ok(Some(words)) = next else {
                cx.background_executor().timer(ROOM_ECHO).await;
                let more = this.update(cx, |this, cx| {
                    let more = !this.waiting.is_empty();
                    if !more {
                        this.speaking = None;
                        cx.notify();
                    }
                    more
                });
                if more.unwrap_or(false) {
                    continue;
                }
                return;
            };
            let asked = cx.update(|cx| cx.global::<AppCore>().request(words));
            let made = asked.await.warn_on_err();
            let playing = this.update(cx, |this, cx| this.made(made, cx));
            if let Ok(Some(playing)) = playing {
                playing.finished().await;
            }
        }
    }

    fn made(
        &mut self,
        made: Option<Made>,
        cx: &mut Context<Self>,
    ) -> Option<crate::sound::Playing> {
        let (failure, playing) = match made {
            Some(Made::Recorded { audio }) => match crate::voice::capture::wav_of(&audio) {
                Some((samples, rate)) => (None, crate::sound::play_speech(samples, rate, cx)),
                None => (Some(Failure::Failed), None),
            },
            Some(Made::Spoken) => (None, None),
            Some(Made::NoVoice) => (Some(Failure::NoVoice), None),
            Some(Made::Failed) | None => (Some(Failure::Failed), None),
        };
        if self.failure != failure {
            if let Some(failure) = failure {
                crate::log::write(
                    Level::Warn,
                    "speech",
                    &format!("a move could not be spoken: {failure:?}"),
                );
            }
            self.failure = failure;
            cx.notify();
        }
        playing
    }
}

#[cfg(test)]
mod tests {
    use super::{
        By, Failure, Kind, Made, ROOM_ECHO, Spoken, failure, handle, init, say_move, say_result,
        say_sample,
    };
    use gpui_kit::App;
    use kchess_contracts::calls;
    use kchess_contracts::types::SpeakMoves;
    use kchess_domain::games::Outcome;
    use kchess_ui_app::scripted::Script;

    fn choose(speak_moves: SpeakMoves, speak_results: bool, cx: &mut App) {
        crate::settings::change(cx, move |settings| {
            settings.frontend.speak_moves = speak_moves;
            settings.frontend.speak_results = speak_results;
        });
        cx.set_global(Spoken::default());
    }

    fn start(cx: &mut App) -> Script {
        let script = kchess_ui_app::scripted::start(cx);
        kchess_ui_app::settings::init_for_tests(cx);
        script
    }

    fn said(cx: &App) -> Vec<String> {
        cx.global::<Spoken>().0.clone()
    }

    #[gpui_kit::test]
    fn only_the_chosen_side_is_spoken(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            start(cx);
            for (chosen, expected) in [
                (SpeakMoves::Off, vec![]),
                (SpeakMoves::Opponent, vec!["E 5"]),
                (SpeakMoves::All, vec!["E 4", "E 5"]),
            ] {
                choose(chosen, true, cx);
                say_move("e4", By::Player, cx);
                say_move("e5", By::Opponent, cx);
                assert_eq!(said(cx), expected, "{chosen:?}");
            }
        });
    }

    #[gpui_kit::test]
    fn a_result_is_spoken_only_when_asked_for(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            start(cx);
            for (moves, results, count) in [
                (SpeakMoves::Opponent, true, 1),
                (SpeakMoves::Opponent, false, 0),
                (SpeakMoves::Off, true, 0),
            ] {
                choose(moves, results, cx);
                say_result(Outcome::Draw, None, cx);
                assert_eq!(said(cx).len(), count, "{moves:?} {results}");
            }
        });
    }

    #[gpui_kit::test]
    fn a_new_move_cuts_off_the_last_and_comes_before_the_result(cx: &mut gpui_kit::TestAppContext) {
        let speech = cx.update(|cx| {
            start(cx).answer::<calls::VoiceSpeak>(Made::Spoken);
            init(cx);
            handle(cx).expect("speech")
        });
        cx.update(|cx| {
            speech.update(cx, |speech, cx| {
                speech.say(Kind::Move, "first".into(), cx);
                speech.say(Kind::Result, "result".into(), cx);
                speech.say(Kind::Move, "mating move".into(), cx);
                let waiting: Vec<&str> = speech
                    .waiting
                    .iter()
                    .map(|(_, words)| words.as_str())
                    .collect();
                assert_eq!(waiting, ["mating move", "result"]);
                assert!(speech.is_speaking());
            });
        });
        cx.run_until_parked();
        cx.executor().advance_clock(ROOM_ECHO * 2);
        cx.run_until_parked();
        cx.update(|cx| {
            assert!(!speech.read(cx).is_speaking());
            assert!(speech.read(cx).waiting.is_empty());
        });
    }

    #[gpui_kit::test]
    fn a_result_that_comes_in_the_echo_pause_is_spoken_then(cx: &mut gpui_kit::TestAppContext) {
        let (script, speech) = cx.update(|cx| {
            let script = start(cx);
            script.answer::<calls::VoiceSpeak>(Made::Spoken);
            init(cx);
            (script, handle(cx).expect("speech"))
        });
        cx.update(|cx| speech.update(cx, |speech, cx| speech.say(Kind::Move, "move".into(), cx)));
        cx.run_until_parked();
        cx.update(|cx| {
            speech.update(cx, |speech, cx| {
                assert!(speech.is_speaking(), "the echo is still dying away");
                assert!(speech.waiting.is_empty());
                speech.say(Kind::Result, "result".into(), cx);
            });
        });
        for _ in 0..2 {
            cx.executor().advance_clock(ROOM_ECHO * 2);
            cx.run_until_parked();
        }
        let asked = script.calls::<calls::VoiceSpeak>();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[1][0], "result");
        cx.update(|cx| assert!(!speech.read(cx).is_speaking()));
    }

    #[gpui_kit::test]
    fn a_missing_voice_is_known_until_one_speaks(cx: &mut gpui_kit::TestAppContext) {
        let script = cx.update(|cx| {
            let script = start(cx);
            script.answer::<calls::VoiceSpeak>(Made::NoVoice);
            init(cx);
            say_sample(cx);
            script
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(failure(cx), Some(Failure::NoVoice));
            script.answer::<calls::VoiceSpeak>(Made::Spoken);
            say_sample(cx);
        });
        cx.run_until_parked();
        cx.update(|cx| assert_eq!(failure(cx), None));
        let asked = script.calls::<calls::VoiceSpeak>();
        assert_eq!(asked.len(), 2);
        assert_eq!(asked[0][0], "knight takes F 3, check");
    }
}
