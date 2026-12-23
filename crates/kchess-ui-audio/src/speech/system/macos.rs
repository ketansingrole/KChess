use std::path::Path;
use std::process::Command;

use kchess_contracts::types::SpeechRate;
use kchess_ui::text::{Language, system_language};

use super::program::record;
use super::{Failure, Made, Manner};

pub(super) fn synthesize(words: &str, manner: Manner) -> Result<Made, Failure> {
    let voice = (system_language() != Some(manner.language)).then(|| voice_of(manner.language));
    record(|recording| say(words, manner.rate, voice, recording)).map_err(|_| {
        if voice.is_some() {
            Failure::NoVoice
        } else {
            Failure::Failed
        }
    })
}

fn voice_of(language: Language) -> &'static str {
    match language {
        // gpui-lints: allow(literal_text) the name macOS gives a voice
        Language::German => "Anna",
        // gpui-lints: allow(literal_text) the name macOS gives a voice
        Language::Arabic => "Majed",
        // gpui-lints: allow(literal_text) the name macOS gives a voice
        Language::English | Language::Pseudo | Language::PseudoRightToLeft => "Samantha",
    }
}

fn say(words: &str, rate: SpeechRate, voice: Option<&str>, recording: &Path) -> Command {
    let words_a_minute = match rate {
        SpeechRate::Slow => "130",
        SpeechRate::Normal => "175",
        SpeechRate::Fast => "240",
    };
    let mut command = Command::new("/usr/bin/say");
    if let Some(voice) = voice {
        command.args(["-v", voice]);
    }
    command
        .args(["-r", words_a_minute])
        .args(["--file-format=WAVE", "--data-format=LEI16@22050", "-o"])
        .arg(recording)
        .arg(words);
    command
}
