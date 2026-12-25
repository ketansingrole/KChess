use kchess_ui::text;

use super::*;

pub(crate) use kchess_domain::puzzle::Theme;
use kchess_domain::puzzle::theme_groups;

fn mix() -> Theme {
    Theme {
        key: "mix".into(),
        name: text::puzzles::HEALTHY_MIX.into(),
    }
}

pub(super) fn themes() -> Vec<Theme> {
    std::iter::once(mix())
        .chain(
            theme_groups()
                .iter()
                .flat_map(|group| group.themes.iter().cloned()),
        )
        .collect()
}

pub(super) type ThemeChoices = SearchableVec<SearchableGroup<Choice>>;

pub(super) fn theme_choices(cx: &App) -> ThemeChoices {
    let mut first = vec![mix()];
    if let Some(opening) = crate::prefs::get(cx).puzzle_opening.clone() {
        first.push(Theme {
            key: opening.key,
            name: opening.name,
        });
    }
    let choices = |themes: Vec<Theme>| {
        themes
            .into_iter()
            .map(|theme| Choice::new(theme.key, theme.name))
    };
    SearchableVec::new(
        std::iter::once(SearchableGroup::new("").items(choices(first)))
            .chain(theme_groups().iter().map(|group| {
                SearchableGroup::new(group.label.clone()).items(choices(group.themes.clone()))
            }))
            .collect::<Vec<_>>(),
    )
}

pub(super) fn theme_items(cx: &App) -> Vec<Theme> {
    let mut list = themes();
    if let Some(opening) = crate::prefs::get(cx).puzzle_opening.clone() {
        list.insert(
            1,
            Theme {
                key: opening.key,
                name: opening.name,
            },
        );
    }
    list
}

pub(super) fn theme_name(key: &str, themes: &[Theme]) -> String {
    if let Some(theme) = themes.iter().find(|theme| theme.key == key) {
        return theme.name.clone();
    }
    let mut name = String::new();
    for (index, letter) in key.chars().enumerate() {
        if index == 0 {
            name.extend(letter.to_uppercase());
        } else {
            if letter.is_uppercase() {
                name.push(' ');
            }
            name.push(letter);
        }
    }
    name
}
