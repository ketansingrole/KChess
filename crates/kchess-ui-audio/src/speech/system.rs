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

use super::Manner;

#[derive(Debug, PartialEq)]
pub(super) enum Made {
    Audio {
        samples: Vec<f32>,
        rate: u32,
    },
    #[cfg_attr(
        not(any(test, target_os = "linux")),
        expect(dead_code, reason = "only Linux's speech service plays its own sound")
    )]
    Spoken,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    NoVoice,
    Failed,
}

pub(super) fn synthesize(words: &str, manner: Manner) -> Result<Made, Failure> {
    platform::synthesize(words, manner)
}

pub(super) fn interrupt() {
    #[cfg(target_os = "linux")]
    linux::interrupt();
}

#[cfg(all(test, any(windows, target_os = "macos")))]
mod tests {
    use super::*;
    use kchess_contracts::types::SpeechRate;
    use kchess_ui::text::Language;

    #[test]
    fn the_systems_voice_speaks_and_slower_takes_longer() {
        let length = |rate| {
            let manner = Manner {
                language: Language::English,
                rate,
            };
            match synthesize("knight takes F 3, check", manner) {
                Ok(Made::Audio { samples, rate }) => {
                    assert!(samples.iter().any(|sample| sample.abs() > 0.01));
                    samples.len() as f64 / f64::from(rate)
                }
                other => panic!("no audio: {other:?}"),
            }
        };
        let (slow, fast) = (length(SpeechRate::Slow), length(SpeechRate::Fast));
        assert!(slow > fast && fast > 0.5, "{slow} {fast}");
    }
}
