use std::path::Path;
use std::time::Duration;

use kchess_contracts::types::{SpeechLanguage, SpeechRate};
use kchess_contracts::voice::Speech;
use tokio::process::Command;

use super::Manner;
use super::program::{Ran, record, run};

const LONGEST: Duration = Duration::from_secs(10);

pub(super) async fn speak(words: &str, manner: Manner) -> Speech {
    match record(|recording| espeak(words, manner, recording), LONGEST).await {
        Ok(speech) => return speech,
        Err(Ran::Missing) => {}
        Err(_) => return Speech::Failed,
    }
    match run(&mut speech_service(words, manner), LONGEST).await {
        Ran::Well => Speech::Spoken,
        Ran::Missing => Speech::NoVoice,
        Ran::Badly | Ran::Stopped => Speech::Failed,
    }
}

fn spoken(language: SpeechLanguage) -> &'static str {
    match language {
        SpeechLanguage::Portuguese => "pt-br",
        other => other.as_str(),
    }
}

fn espeak(words: &str, manner: Manner, recording: &Path) -> Command {
    let words_a_minute = match manner.rate {
        SpeechRate::Slow => "130",
        SpeechRate::Normal => "165",
        SpeechRate::Fast => "230",
    };
    let mut command = Command::new("espeak-ng");
    command
        .args(["-v", spoken(manner.language), "-s", words_a_minute, "-w"])
        .arg(recording)
        .arg(words);
    command
}

fn speech_service(words: &str, manner: Manner) -> Command {
    let rate = match manner.rate {
        SpeechRate::Slow => "-30",
        SpeechRate::Normal => "0",
        SpeechRate::Fast => "40",
    };
    let mut command = Command::new("spd-say");
    command
        .args(["--wait", "--application-name", "kchess"])
        .args(["--language", spoken(manner.language), "--rate", rate])
        .arg(words);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(command: &Command) -> Vec<String> {
        command
            .as_std()
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn both_programs_are_told_the_language_and_rate() {
        let manner = Manner {
            language: SpeechLanguage::German,
            rate: SpeechRate::Fast,
            systems_language: false,
        };
        assert_eq!(
            arguments(&espeak("Springer F 3", manner, Path::new("/tmp/a.wav"))),
            ["-v", "de", "-s", "230", "-w", "/tmp/a.wav", "Springer F 3"]
        );
        assert_eq!(
            arguments(&speech_service("Springer F 3", manner)),
            [
                "--wait",
                "--application-name",
                "kchess",
                "--language",
                "de",
                "--rate",
                "40",
                "Springer F 3"
            ]
        );
    }

    #[test]
    fn portuguese_is_spoken_as_in_brazil() {
        let manner = Manner {
            language: SpeechLanguage::Portuguese,
            rate: SpeechRate::Normal,
            systems_language: false,
        };
        for command in [
            espeak("Xeque", manner, Path::new("/tmp/a.wav")),
            speech_service("Xeque", manner),
        ] {
            assert!(arguments(&command).contains(&"pt-br".to_string()));
        }
    }
}
