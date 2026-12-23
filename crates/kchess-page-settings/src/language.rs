use gpui_kit::component::IndexPath;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;
use kchess_ui::text::{self, Language};
use kchess_ui_app::interface_language;
use kchess_ui_app::prefs::Preferences;

pub(super) type LanguagePicker = Entity<SelectState<Vec<SharedString>>>;

fn choices() -> impl Iterator<Item = Option<Language>> {
    std::iter::once(None).chain(Language::CHOOSABLE.map(Some))
}

fn labels(_: &App) -> Vec<SharedString> {
    choices()
        .map(|choice| {
            choice.map_or_else(
                || SharedString::from(text::settings::SYSTEM),
                |language| SharedString::from(language.own_name()),
            )
        })
        .collect()
}

fn chosen_row(cx: &App) -> Option<IndexPath> {
    let chosen = interface_language::chosen(cx);
    choices()
        .position(|choice| choice == chosen)
        .map(IndexPath::new)
}

pub(super) fn picker(window: &mut Window, cx: &mut App) -> LanguagePicker {
    let picker = cx.new(|cx| {
        let chosen = chosen_row(cx);
        let state = kchess_ui::relabel::select(labels, chosen, window, cx);
        cx.observe_global_in::<Preferences>(window, |state: &mut SelectState<_>, window, cx| {
            let chosen = chosen_row(cx);
            if state.selected_index(cx) != chosen {
                state.set_selected_index(chosen, window, cx);
            }
        })
        .detach();
        state
    });
    cx.subscribe(&picker, |state, _: &SelectEvent<Vec<SharedString>>, cx| {
        let row = state.read(cx).selected_index(cx).map(|index| index.row);
        if let Some(choice) = row.and_then(|row| choices().nth(row)) {
            interface_language::choose(choice, cx);
        }
    })
    .detach();
    picker
}
