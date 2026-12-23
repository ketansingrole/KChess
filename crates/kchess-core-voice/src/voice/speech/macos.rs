use std::path::Path;

use kchess_contracts::types::{SpeechLanguage, SpeechRate};
use kchess_contracts::voice::Speech;
use tokio::process::Command;

use super::Manner;
use super::program::record;

pub(super) async fn speak(words: &str, manner: Manner) -> Speech {
    let voice = (!manner.systems_language).then(|| voice_of(manner.language));
    match record(|recording| say(words, manner.rate, voice, recording)).await {
        Ok(speech) => speech,
        Err(_) if voice.is_some() => Speech::NoVoice,
        Err(_) => Speech::Failed,
    }
}

fn voice_of(language: SpeechLanguage) -> &'static str {
    match language {
        SpeechLanguage::German => "Anna",
        SpeechLanguage::Arabic => "Majed",
        SpeechLanguage::Spanish => "Paulina",
        SpeechLanguage::French => "Thomas",
        SpeechLanguage::Portuguese => "Luciana",
        SpeechLanguage::Russian => "Milena",
        SpeechLanguage::Hindi => "Lekha",
        SpeechLanguage::English => "Samantha",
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
