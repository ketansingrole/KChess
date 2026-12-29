use gpui_kit::*;

use super::command::{Command, Kind};
use crate::assets::icon;
use crate::pages::settings::SectionExt as _;
use crate::pages::settings::{Quick, Section, Toggle};
use crate::settings::SettingsHandle;
use kchess_ui::text;

fn on_off(on: bool) -> Option<String> {
    Some(if on { text::app::ON } else { text::app::OFF }.into())
}

fn setting(toggle: &'static Toggle, quick: &'static Quick, cx: &App) -> Command {
    let (on, set) = (toggle.on, toggle.set);
    let settings = &cx.global::<SettingsHandle>().0.read(cx).settings;
    Command::new(
        format!("setting:{}", quick.id),
        toggle.label(),
        icon(quick.icon),
        move |_, cx| crate::settings::change(cx, move |settings| set(settings, !on(settings))),
    )
    .keywords(quick.keywords)
    .hint(on_off(on(settings)))
    .kbds(quick.page_key.and_then(|keys| keys(cx)))
}

pub(super) fn toggles(page: bool, cx: &App) -> impl Iterator<Item = Command> + '_ {
    crate::pages::settings::TOGGLES
        .iter()
        .filter_map(|toggle| Some((toggle, toggle.quick.as_ref()?)))
        .filter(move |(_, quick)| !page || quick.page_key.is_some())
        .map(move |(toggle, quick)| setting(toggle, quick, cx))
}

pub(super) fn settings_commands(cx: &App) -> Vec<Command> {
    let settings = cx.global::<SettingsHandle>().0.read(cx).settings.clone();
    let front = &settings.frontend;
    let mut list: Vec<Command> = crate::pages::settings::APPEARANCES
        .into_iter()
        .map(|(appearance, label, glyph)| {
            Command::new(
                format!("setting:appearance:{appearance:?}"),
                text::app::appearance(label),
                icon(glyph),
                move |_, cx| {
                    crate::settings::change(cx, move |s| s.frontend.appearance = appearance)
                },
            )
            .keywords("theme mode colour color scheme")
            .hint((front.appearance == appearance).then_some(text::app::CURRENT))
        })
        .collect();
    list.extend(toggles(false, cx));
    for (mode, label) in crate::pages::settings::COORDINATES {
        list.push(
            Command::new(
                format!("setting:coordinates:{mode:?}"),
                text::app::coordinates(label),
                icon("table-cell-center"),
                move |_, cx| crate::settings::change(cx, move |s| s.frontend.coordinates = mode),
            )
            .keywords("board labels files ranks")
            .hint((front.coordinates == mode).then_some(text::app::CURRENT)),
        );
    }
    list.extend(looks(front));
    if crate::updates::view::can_check(cx) {
        list.push(
            Command::new(
                "app:check-updates",
                text::app::CHECK_FOR_UPDATES,
                icon("refresh-cw"),
                |window, cx| {
                    let updates = cx.global::<crate::updates::UpdatesHandle>().0.clone();
                    updates.update(cx, |updates, cx| updates.check(cx));
                    crate::shell::open_settings(Section::Updates, window, cx);
                },
            )
            .keywords("upgrade new version release"),
        );
    }
    for &section in Section::ALL {
        list.push(
            Command::new(
                format!("settings:{section:?}"),
                section.label(),
                section.icon(),
                move |window, cx| crate::shell::open_settings(section, window, cx),
            )
            .kind(Kind::Section)
            .detail(text::PAGE_SETTINGS)
            .hint(
                (section == Section::Updates)
                    .then(|| crate::updates::client_version(&crate::updates::current_version())),
            )
            .keywords(crate::pages::settings::section_keywords(section))
            .rows(section, searched_rows(section)),
        );
    }
    list
}

fn looks(front: &kchess_contracts::types::FrontendPreferences) -> Vec<Command> {
    use kchess_ui_board::board::looks;
    let boards = looks::boards().iter().map(|board| {
        let id = board.id.clone();
        let current = front.board_theme == id;
        Command::new(
            format!("setting:board:{id}"),
            text::app::board(&board.name),
            icon("layout-grid"),
            move |_, cx| {
                let id = id.clone();
                crate::settings::change(cx, move |s| s.frontend.board_theme = id)
            },
        )
        .keywords("board theme colours squares look")
        .hint(current.then_some(text::app::CURRENT))
    });
    let pieces = looks::piece_sets().iter().map(|set| {
        let id = set.id.clone();
        let current = front.piece_set == id;
        Command::new(
            format!("setting:pieces:{id}"),
            text::app::pieces(&set.name),
            icon("chess-knight"),
            move |_, cx| {
                let id = id.clone();
                crate::settings::change(cx, move |s| s.frontend.piece_set = id)
            },
        )
        .keywords("piece set style look")
        .hint(current.then_some(text::app::CURRENT))
    });
    boards.chain(own_boards(front)).chain(pieces).collect()
}

fn own_boards(front: &kchess_contracts::types::FrontendPreferences) -> Vec<Command> {
    use kchess_domain::looks::{OWN_COLOURS, OWN_PICTURE};
    let picture = (!front.own_board_picture.is_empty())
        .then_some((OWN_PICTURE, kchess_ui::text::settings::MY_PICTURE));
    [(OWN_COLOURS, kchess_ui::text::settings::MY_COLOURS)]
        .into_iter()
        .chain(picture)
        .map(|(id, name)| {
            Command::new(
                format!("setting:board:{id}"),
                text::app::board(name.as_str()),
                icon("layout-grid"),
                move |_, cx| {
                    crate::settings::change(cx, move |s| s.frontend.board_theme = id.into())
                },
            )
            .keywords("board theme colours squares look own custom")
            .hint((front.board_theme == id).then_some(text::app::CURRENT))
        })
        .collect()
}

fn searched_rows(section: Section) -> Vec<&'static str> {
    crate::pages::settings::section_rows(section)
        .into_iter()
        .filter(|title| {
            !crate::pages::settings::TOGGLES
                .iter()
                .any(|toggle| toggle.title == *title && toggle.quick.is_some())
        })
        .map(|title| title.as_str())
        .collect()
}
