use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use kchess_contracts::types::SpeechRate;

use super::program::{Ran, record, run};
use super::{Failure, Made, Manner};

static SERVICE_SPEAKING: AtomicBool = AtomicBool::new(false);

pub(super) fn synthesize(words: &str, manner: Manner) -> Result<Made, Failure> {
    match record(|recording| espeak(words, manner, recording)) {
        Err(Ran::Missing) => {}
        made => return made.map_err(Failure::from),
    }
    SERVICE_SPEAKING.store(true, Ordering::Release);
    let ran = run(&mut speech_service(words, manner));
    SERVICE_SPEAKING.store(false, Ordering::Release);
    match ran {
        Ran::Well => Ok(Made::Spoken),
        ran => Err(ran.into()),
    }
}

pub(super) fn interrupt() {
    if SERVICE_SPEAKING.load(Ordering::Acquire) {
        std::thread::spawn(|| run(Command::new("spd-say").arg("--stop")));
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
        .args(["-v", manner.language.tag(), "-s", words_a_minute, "-w"])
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
        .args(["--language", manner.language.tag(), "--rate", rate])
        .arg(words);
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use kchess_ui::text::Language;

    fn arguments(command: &Command) -> Vec<String> {
        command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn both_programs_are_told_the_language_and_rate() {
        let manner = Manner {
            language: Language::German,
            rate: SpeechRate::Fast,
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
}
