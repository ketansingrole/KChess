#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(windows))]
mod program;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use self::linux as platform;
#[cfg(target_os = "macos")]
use self::macos as platform;
#[cfg(windows)]
use self::windows as platform;

use base64::Engine as _;
use kchess_contracts::types::{SpeechLanguage, SpeechRate};
use kchess_contracts::voice::Speech;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manner {
    pub language: SpeechLanguage,
    pub rate: SpeechRate,
    pub systems_language: bool,
}

pub async fn speak(words: &str, manner: Manner) -> Speech {
    platform::speak(words, manner).await
}

fn recorded(wav: &[u8]) -> Speech {
    Speech::Recorded {
        audio: base64::engine::general_purpose::STANDARD.encode(wav),
    }
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;

    async fn recorded_bytes(rate: SpeechRate) -> usize {
        let manner = Manner {
            language: SpeechLanguage::English,
            rate,
            systems_language: true,
        };
        match speak("knight takes F 3, check", manner).await {
            Speech::Recorded { audio } => audio.len(),
            other => panic!("no recording: {other:?}"),
        }
    }

    #[tokio::test]
    async fn the_systems_voice_speaks_and_slower_takes_longer() {
        let slow = recorded_bytes(SpeechRate::Slow).await;
        let fast = recorded_bytes(SpeechRate::Fast).await;
        assert!(slow > fast && fast > 10_000, "{slow} {fast}");
    }
}
