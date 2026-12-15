use kchess_contracts::calls;
use kchess_contracts::types::{AiConnection, AiEffort, AiModel, AiModelList};

use super::{Section, open_with};

fn chatgpt(connected: bool) -> AiConnection {
    AiConnection {
        connected,
        registered: true,
        email: connected.then(|| "player@example.org".into()),
        model: None,
        effort: AiEffort::Auto,
        effort_refused: false,
    }
}

#[gpui_kit::test]
fn chatgpt_connects_and_disconnects(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open_with(cx, |script| {
        script
            .answer::<calls::AiStatus>(chatgpt(false))
            .answer::<calls::AiConnect>(chatgpt(true))
            .answer::<calls::AiDisconnect>(chatgpt(false))
            .answer::<calls::AiModels>(AiModelList::Listed {
                models: vec![AiModel {
                    slug: "gpt-5".into(),
                    name: "GPT-5".into(),
                }],
            });
    });
    settings.show(Section::Ai);
    settings.click("ai-connect");
    assert_eq!(settings.script.count::<calls::AiConnect>(), 1);
    assert!(!settings.asking(), "registered before: nothing to explain");
    assert!(settings.shows("ai-disconnect"));
    assert!(!settings.shows("ai-connect"));
    let page = settings.page.clone();
    let model = settings.app.cx().update(|cx| {
        page.read(cx)
            .ai_model
            .read(cx)
            .selected_index(cx)
            .map(|index| index.row)
    });
    assert_eq!(model, Some(0), "the account's first model");
    settings.click("ai-disconnect");
    assert_eq!(settings.script.count::<calls::AiDisconnect>(), 1);
    assert!(settings.shows("ai-connect"));
}

#[test]
fn every_sound_theme_is_named_in_the_picker() {
    let named: Vec<_> = crate::SOUND_THEMES
        .iter()
        .map(|(theme, _)| *theme)
        .collect();
    assert_eq!(named, kchess_contracts::types::SoundTheme::ALL);
}
