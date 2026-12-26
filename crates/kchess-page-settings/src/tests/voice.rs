use super::Section;
use super::open_with;
use kchess_contracts::calls;
use kchess_contracts::types::VoiceAttempt;
use kchess_contracts::types::VoiceOutcome;
use kchess_contracts::types::VoiceSource;
use kchess_contracts::types::VoiceWord;
use kchess_contracts::types::{VoiceAttemptInput, VoiceAttemptInputFields};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

pub(super) fn phrases(count: i64) -> Vec<VoiceAttempt> {
    (0..count)
        .map(|id| VoiceAttempt {
            id,
            at: 1_700_000_000_000 - id * 60_000,
            input: VoiceAttemptInput::new(VoiceAttemptInputFields {
                source: VoiceSource::Coordinates,
                heard: "b four".into(),
                confidence: 0.5,
                words: vec![
                    VoiceWord {
                        word: "b".into(),
                        conf: 0.4,
                    },
                    VoiceWord {
                        word: "four".into(),
                        conf: 0.9,
                    },
                ],
                outcome: if id % 2 == 0 {
                    VoiceOutcome::Wrong
                } else {
                    VoiceOutcome::Correct
                },
                parsed: Some("b4".into()),
                expected: Some("e4".into()),
                fen: None,
                retry_of: (id % 3 == 0).then_some(id + 1),
            })
            .expect("an attempt"),
        })
        .collect()
}

#[gpui_kit::test]
fn the_voice_history_lists_phrases_and_clears_once_asked(cx: &mut gpui_kit::TestAppContext) {
    let cleared = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let (read, clear) = (cleared.clone(), cleared.clone());
        script
            .on::<calls::VoiceHistory>(move |_| {
                Ok(if read.load(Ordering::SeqCst) {
                    Vec::new()
                } else {
                    phrases(45)
                })
            })
            .on::<calls::ClearVoiceHistory>(move |_| {
                clear.store(true, Ordering::SeqCst);
                Ok(())
            });
    });
    settings.show(Section::Voice);
    assert!(settings.enabled("voice-history-export"));
    assert!(settings.shows("voice-history-more"), "40 of 45 shown");

    let page = settings.page.clone();
    settings.app.cx().update(|cx| {
        let scroll = page.read(cx).scroll.clone();
        let bottom = scroll.max_offset().y;
        scroll.set_offset(gpui_kit::point(gpui_kit::px(0.), -bottom));
    });
    settings.click("voice-history-more");
    assert!(!settings.shows("voice-history-more"));
    settings.app.cx().update(|cx| {
        page.read(cx)
            .scroll
            .set_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)))
    });
    settings.click("voice-history-clear");
    settings.cancel();
    assert_eq!(settings.script.count::<calls::ClearVoiceHistory>(), 0);
    assert!(settings.enabled("voice-history-clear"));
    settings.click("voice-history-clear");
    settings.confirm("Clear");
    assert_eq!(settings.script.count::<calls::ClearVoiceHistory>(), 1);
    assert!(!settings.enabled("voice-history-clear"), "nothing left");
    assert!(!settings.enabled("voice-history-export"));
}

#[gpui_kit::test]
fn refresh_reads_the_history_again(cx: &mut gpui_kit::TestAppContext) {
    let logged = Arc::new(AtomicBool::new(false));
    let mut settings = open_with(cx, |script| {
        let read = logged.clone();
        script.on::<calls::VoiceHistory>(move |_| {
            Ok(phrases(if read.load(Ordering::SeqCst) { 2 } else { 0 }))
        });
    });
    settings.show(Section::Voice);
    assert!(!settings.enabled("voice-history-clear"));
    logged.store(true, Ordering::SeqCst);
    settings.click("voice-history-refresh");
    assert!(settings.enabled("voice-history-clear"));
}

#[gpui_kit::test]
fn voice_switches_change_their_settings(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |_| {});
    settings.show(Section::Voice);
    let before = settings.settings();
    settings.click("voice-history");
    assert_eq!(
        settings.settings().core.voice_history,
        !before.core.voice_history
    );
    settings.click("voice-push-to-talk");
    assert_ne!(settings.settings().frontend, before.frontend);
}

#[test]
fn every_voice_figure_is_named_in_the_chosen_language() {
    use crate::voice_history::{figures, stats};
    use kchess_ui::text::{Language, use_language_on_this_thread};
    let named = |language| {
        use_language_on_this_thread(Some(language));
        figures(&stats(&[])).map(|(_, label)| label.text())
    };
    let (english, german) = (named(Language::English), named(Language::German));
    use_language_on_this_thread(None);
    assert_eq!(english[..2], ["phrases", "understood"]);
    assert!(
        english
            .iter()
            .zip(&german)
            .all(|(english, german)| english != german),
        "{german:?}"
    );
}
