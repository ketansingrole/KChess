use super::Settings;
use super::open;
use crate::SettingsPage;
use gpui_kit::AppContext as _;
use kchess_contracts::calls;
use kchess_contracts::types::CloseAction;
use kchess_contracts::types::CoordinateMode;
use kchess_contracts::types::PieceAnimation;
use kchess_contracts::types::{AiConnection, AiEffort, AiModel, AiModelList};
use kchess_ui::text;
use std::sync::Arc;
use std::sync::Mutex;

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

#[test]
fn every_speech_choice_is_named_in_its_picker() {
    use kchess_contracts::types::{SpeakMoves, SpeechRate};
    let moves: Vec<_> = crate::speech::WHOSE_MOVES
        .iter()
        .map(|(of, _)| *of)
        .collect();
    assert_eq!(moves, SpeakMoves::ALL);
    let speeds: Vec<_> = crate::speech::SPEEDS.iter().map(|(of, _)| *of).collect();
    assert_eq!(speeds, SpeechRate::ALL);
}

#[gpui_kit::test]
fn speech_settings_follow_what_is_stored(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::types::{SpeakMoves, SpeechRate};
    let mut settings = open(cx);
    settings.show(Section::Sound);
    assert!(!settings.shows("reset-speakMoves"), "off to begin with");
    settings.change(|s| {
        s.frontend.speak_moves = SpeakMoves::All;
        s.frontend.speech_rate = SpeechRate::Fast;
    });
    assert!(settings.shows("reset-speakMoves"));
    assert!(settings.shows("reset-speechRate"));
    let page = settings.page.clone();
    let rows = settings.app.cx().update(|cx| {
        let speech = page.read(cx).speech.clone();
        [speech.moves, speech.speed]
            .map(|picker| picker.read(cx).selected_index(cx).map(|index| index.row))
    });
    assert_eq!(rows, [Some(2), Some(2)]);
}

#[gpui_kit::test]
fn computer_levels_keep_their_order_and_one_at_least(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Gameplay);
    let labels: Vec<String> = kchess_domain::training::engine_levels::ladder()
        .iter()
        .map(|rung| rung.label.clone())
        .collect();
    let id = |label: &str| format!("level-{label}");
    let chosen = settings.settings().core.engine_levels;
    assert!(chosen.len() > 1, "a new profile offers several levels");

    for label in &labels[..labels.len() - 1] {
        if settings.checked(id(label)) == Some(true) {
            settings.click(id(label));
        }
    }
    let last = id(&labels[labels.len() - 1]);
    if settings.checked(last.clone()) != Some(true) {
        settings.click(last.clone());
        settings.click(id(&labels[0]));
    }
    let left = settings.settings().core.engine_levels;
    assert_eq!(left.len(), 1, "{left:?}");
    assert!(!settings.enabled(last.clone()), "the one left");

    settings.click(id(&labels[0]));
    let both = settings.settings().core.engine_levels;
    assert_eq!(both.len(), 2);
    assert_eq!(both[1], left[0], "ladder order: {both:?}");
    assert!(settings.enabled(last));
    assert!(settings.shows("reset-engineLevels"));
    settings.click("reset-engineLevels");
    assert_eq!(settings.settings().core.engine_levels, chosen);
}

#[gpui_kit::test]
fn switches_follow_the_one_they_depend_on(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Gestures);
    assert!(settings.enabled("swipe-indicator"));
    settings.click("swipe-navigation");
    assert!(!settings.enabled("swipe-indicator"));

    settings.show(Section::Notifications);
    assert!(settings.enabled("notify-opponent"));
    settings.click("notifications");
    assert!(!settings.settings().frontend.notifications_enabled);
    for id in ["notify-active", "notify-opponent", "notify-sound"] {
        assert!(!settings.enabled(id), "{id}");
    }
}

#[gpui_kit::test]
fn the_boards_look_is_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Appearance);
    settings.click(("coordinates", 1usize));
    settings.click(("animation", 0usize));
    settings.click(("notation", 1usize));
    let frontend = settings.settings().frontend;
    assert_eq!(frontend.coordinates, CoordinateMode::Outside);
    assert_eq!(frontend.piece_animation, PieceAnimation::None);
    assert!(frontend.figurine_notation);
    assert_eq!(settings.selected(("coordinates", 1usize)), Some(true));
    let set = crate::board::looks::piece_sets()
        .iter()
        .map(|set| set.id.clone())
        .find(|id| *id != frontend.piece_set)
        .expect("another piece set");
    settings.click(format!("piece-set-{set}"));
    assert_eq!(settings.settings().frontend.piece_set, set);
}

#[gpui_kit::test]
fn light_and_dark_themes_are_chosen_apart(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Themes);
    let other = super::theme_list(&[])[1].id.clone();
    settings.click(format!("dark-theme-{other}"));
    let frontend = settings.settings().frontend;
    assert_eq!(frontend.dark_theme, other);
    assert_ne!(frontend.light_theme, other);
    assert_eq!(settings.selected(format!("dark-theme-{other}")), Some(true));
    assert_eq!(
        settings.selected(format!("light-theme-{other}")),
        Some(false)
    );
}

#[gpui_kit::test]
fn closing_the_window_is_chosen(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Notifications);
    settings.click(("close-action", 1usize));
    let quit = settings.settings().frontend.close_action;
    settings.click(("close-action", 0usize));
    let background = settings.settings().frontend.close_action;
    let platform = kchess_ui_app::background::chosen(CloseAction::Default);
    for (chosen, meant) in [
        (quit, CloseAction::Quit),
        (background, CloseAction::Background),
    ] {
        if meant == platform {
            assert_eq!(chosen, CloseAction::Default);
        } else {
            assert_eq!(chosen, meant);
        }
    }
}

#[gpui_kit::test]
fn settings_changed_elsewhere_show_in_the_controls(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.show(Section::Online);
    settings.change(|s| {
        s.frontend.sound_volume = 0.35;
        s.core.correspondence_poll = 30.;
    });
    let page = settings.page.clone();
    let (volume, poll) = settings.app.cx().update(|cx| {
        let page = page.read(cx);
        (
            page.volume.read(cx).value().start(),
            page.poll.read(cx).selected_index(cx).map(|index| index.row),
        )
    });
    assert!((volume - 0.35).abs() < 0.001, "{volume}");
    assert_eq!(poll, Some(4), "30 min");
    assert!(settings.shows("reset-correspondencePoll"));
    settings.show(Section::Sound);
    assert!(settings.shows("reset-soundVolume"));
}

#[gpui_kit::test]
fn a_change_is_saved_through_the_core_and_shown_again(cx: &mut gpui_kit::TestAppContext) {
    let stored = Arc::new(Mutex::new(None::<kchess_contracts::types::Settings>));
    let mut settings = open_with(cx, |script| {
        let (save, read) = (stored.clone(), stored.clone());
        script
            .on::<calls::SaveDesktopSettings>(move |call| {
                *save.lock().unwrap() = Some(call.settings.clone());
                Ok(call.settings)
            })
            .on::<calls::DesktopSettings>(move |_| {
                Ok(read.lock().unwrap().clone().expect("saved"))
            });
    });

    settings.app.with_window(|_, cx| {
        let defaults = kchess_contracts::defaults::default_settings();
        let themes = kchess_contracts::types::CustomThemeReport {
            themes: Vec::new(),
            dir: String::new(),
            problems: Vec::new(),
        };
        kchess_ui_app::settings::init(defaults, Ok(themes), cx);
    });
    settings.show(Section::Sound);
    settings.click("sound");
    settings.wait(std::time::Duration::from_secs(1));
    let saved = stored.lock().unwrap().clone().expect("the change saved");
    assert!(!saved.frontend.sound_enabled);

    assert_eq!(
        reopened_checked(&mut settings, Section::Sound, "sound"),
        Some(false)
    );
}

fn reopened_checked(settings: &mut Settings, section: Section, id: &'static str) -> Option<bool> {
    let (window, page) = settings.app.open_window(Default::default(), |window, cx| {
        cx.new(|cx| SettingsPage::new(window, cx))
    });
    settings
        .app
        .cx()
        .update(|cx| page.update(cx, |page, cx| page.show(section, cx)));
    settings.app.cx().run_until_parked();
    settings
        .app
        .cx()
        .update_window(window, |_, window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            window.simulate_next_frame(cx);
            window.render_frame(cx);
            window.find(id).checked()
        })
        .expect("the window")
}

#[gpui_kit::test]
fn the_updaters_switches_change_their_settings(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    settings.app.with_window(|_, cx| {
        cx.set_global(crate::host::Host {
            updater: Some(crate::host::Updater {
                card: |about, _, _, _| about,
                can_check: |_| true,
            }),
            ..Default::default()
        })
    });
    settings.show(Section::Updates);
    let before = settings.settings().frontend;
    for id in [
        "update-auto-check",
        "update-auto-download",
        "update-install-on-quit",
        "update-show-notes",
    ] {
        settings.click(id);
    }
    let after = settings.settings().frontend;
    assert_eq!(after.update_auto_check, !before.update_auto_check);
    assert_ne!(after, before);
}

#[gpui_kit::test]
fn the_language_picker_sets_the_language_and_follows_another_windows_choice(
    cx: &mut gpui_kit::TestAppContext,
) {
    use gpui_kit::component::IndexPath;
    use gpui_kit::component::select::SelectEvent;
    use kchess_ui::text::Language;
    use kchess_ui_app::interface_language;

    let mut settings = open(cx);
    settings.show(Section::Appearance);
    let picker = settings
        .app
        .cx()
        .update(|cx| settings.page.read(cx).language.clone());
    let shown = |settings: &mut Settings| {
        settings
            .app
            .cx()
            .update(|cx| picker.read(cx).selected_index(cx).map(|index| index.row))
    };
    assert_eq!(shown(&mut settings), Some(0), "the system's");
    settings.app.with_window(|window, cx| {
        picker.update(cx, |state, cx| {
            state.set_selected_index(Some(IndexPath::new(4)), window, cx);
            cx.emit(SelectEvent::Confirm(None));
        })
    });
    settings.app.cx().run_until_parked();
    let chosen = settings
        .app
        .cx()
        .update(|cx| interface_language::chosen(cx));
    assert_eq!(chosen, Some(Language::Spanish));
    settings
        .app
        .with_window(|_, cx| interface_language::choose(Some(Language::Hindi), cx));
    settings.app.cx().run_until_parked();
    assert_eq!(shown(&mut settings), Some(8));
}

#[test]
fn every_sound_row_can_be_searched_for() {
    let rows = crate::section_rows(Section::Sound);
    for row in [
        text::settings::SOUND_THEME,
        text::settings::VOLUME,
        text::settings::SPEAK_MOVES,
        text::settings::SPEECH_SPEED,
    ] {
        assert!(rows.contains(&row), "{row}");
    }
}

#[gpui_kit::test]
fn the_automatic_size_is_named_in_the_new_language(cx: &mut gpui_kit::TestAppContext) {
    let mut settings = open(cx);
    let shown = |settings: &mut Settings| {
        let page = settings.page.clone();
        settings.drawn(move |_, cx| page.read(cx).zoom.read(cx).selected_value().cloned())
    };
    let english = shown(&mut settings).expect("the size shown");
    assert!(english.starts_with("Auto ("), "{english}");
    settings.drawn(|_, cx| {
        text::use_language_on_this_thread(Some(text::Language::German));
        kchess_ui::relabel::announce(cx);
    });
    let german = shown(&mut settings).expect("the size shown");
    text::use_language_on_this_thread(None);
    assert!(german.starts_with("Automatisch ("), "{german}");
}
