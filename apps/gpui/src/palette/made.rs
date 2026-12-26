use gpui_kit::*;

use super::actions::{app_commands, help_commands, play_commands, player_commands};
use super::command::{Command, Group, Kind, group, once_each, searched};
use super::pages::{go, modes, page_commands, page_id, places, resume};
use super::settings::settings_commands;
use crate::assets::icon;
use crate::pages::{Page, PageCommand};
use crate::quick_pick::{self, Mode};
use kchess_ui::text;

pub(super) type Pasted = Option<(String, Vec<PageCommand>)>;

fn pasted_commands(last: &mut Pasted, text: &str) -> Vec<PageCommand> {
    if let Some((read, commands)) = last
        && read == text
    {
        return commands.clone();
    }
    let commands = crate::links::pasted(text);
    *last = Some((text.to_string(), commands.clone()));
    commands
}

pub(super) enum Made {
    Plain(Vec<Group>),
    PageThen(Vec<Group>),
    FoundPageThen(String, Vec<Group>),
    Home {
        modes: Option<Group>,
        resume: Vec<Command>,
        recent: Vec<String>,
        places: Vec<Command>,
        rest: Vec<Command>,
        pages: Vec<Command>,
    },
    Search {
        text: String,
        pasted: Option<Group>,
        results: Vec<Group>,
    },
}

impl Made {
    pub(super) fn shown(&self, cx: &App) -> Vec<Group> {
        match self {
            Made::Plain(groups) => groups.iter().map(Clone::clone).collect(),
            Made::PageThen(groups) => group(Some(text::app::THIS_PAGE.as_str()), page_commands(cx))
                .into_iter()
                .chain(groups.iter().map(Clone::clone))
                .collect(),
            Made::FoundPageThen(text, groups) => once_each(
                searched(text::app::THIS_PAGE.as_str(), text, page_commands(cx), 8)
                    .into_iter()
                    .chain(groups.iter().map(Clone::clone))
                    .collect(),
            ),
            Made::Home {
                modes,
                resume,
                recent,
                places,
                rest,
                pages,
            } => {
                let all = [places.clone(), page_commands(cx), rest.clone()].concat();
                let recent: Vec<Command> = recent
                    .iter()
                    .filter_map(|id| all.iter().find(|c| c.id == *id).cloned())
                    .filter(|c| !resume.iter().any(|r| r.id == c.id))
                    .take(6)
                    .enumerate()
                    .map(|(index, command)| {
                        if index == 0 && command.hint.is_none() {
                            command.hint(Some(text::app::RECENTLY_USED))
                        } else {
                            command
                        }
                    })
                    .collect();
                let had_recent = !recent.is_empty();
                [
                    modes.clone(),
                    group(None, resume.clone()),
                    group(None, recent),
                    group(
                        if had_recent {
                            Some(text::app::PAGES.as_str())
                        } else {
                            None
                        },
                        pages.clone(),
                    ),
                ]
                .into_iter()
                .flatten()
                .collect()
            }
            Made::Search {
                text,
                pasted,
                results,
            } => {
                let mut results: Vec<Group> = results
                    .iter()
                    .map(Clone::clone)
                    .chain(
                        searched(text::app::THIS_PAGE.as_str(), text, page_commands(cx), 8)
                            .map(|g| g.at(1)),
                    )
                    .collect();
                results.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.order.cmp(&b.order)));
                once_each(pasted.iter().map(Clone::clone).chain(results).collect())
            }
        }
    }
}

pub(super) fn make(query: &str, pasted: &mut Pasted, cx: &App) -> Made {
    let (mode, text) = quick_pick::parse(query);
    match mode {
        Mode::Help if text.is_empty() => Made::Plain(
            [
                group(None, modes(true, cx)),
                group(Some(text::app::HELP.as_str()), help_commands(false)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        Mode::Help => Made::Plain(
            searched(text::app::HELP.as_str(), text, help_commands(true), 14)
                .into_iter()
                .collect(),
        ),
        Mode::Commands if text.is_empty() => Made::PageThen(
            [
                group(
                    Some(text::NAV_PLAY.as_str()),
                    play_commands(cx)
                        .into_iter()
                        .filter(|c| c.kind != Kind::OtherSide)
                        .collect(),
                ),
                group(Some(text::app::APP.as_str()), app_commands(cx)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        Mode::Commands => Made::FoundPageThen(
            text.to_string(),
            [
                searched(text::NAV_PLAY.as_str(), text, play_commands(cx), 12),
                searched(text::app::APP.as_str(), text, app_commands(cx), 8),
                searched(text::PAGE_SETTINGS.as_str(), text, settings_commands(cx), 8),
            ]
            .into_iter()
            .flatten()
            .collect(),
        ),
        Mode::Settings if text.is_empty() => {
            let all = settings_commands(cx);
            let (sections, toggles): (Vec<Command>, Vec<Command>) =
                all.into_iter().partition(|c| c.kind == Kind::Section);
            Made::Plain(
                [
                    group(Some(text::app::QUICK_SETTINGS.as_str()), toggles),
                    group(Some(text::app::SETTINGS_PAGES.as_str()), sections),
                ]
                .into_iter()
                .flatten()
                .collect(),
            )
        }
        Mode::Settings => Made::Plain(
            searched(
                text::PAGE_SETTINGS.as_str(),
                text,
                settings_commands(cx),
                20,
            )
            .into_iter()
            .collect(),
        ),
        Mode::Players => players_made(text, cx),
        Mode::All if text.is_empty() => home_made(cx),
        Mode::All => Made::Search {
            text: text.to_string(),
            pasted: group(
                Some(text::app::PASTED.as_str()),
                pasted_commands(pasted, text)
                    .into_iter()
                    .map(Command::of)
                    .collect(),
            ),
            results: [
                searched(text::app::GO_TO.as_str(), text, places(cx), 8).map(|g| g.at(0)),
                searched(text::NAV_PLAY.as_str(), text, play_commands(cx), 8).map(|g| g.at(2)),
                searched(text::app::COMMANDS.as_str(), text, app_commands(cx), 8).map(|g| g.at(3)),
                searched(text::PAGE_SETTINGS.as_str(), text, settings_commands(cx), 8)
                    .map(|g| g.at(4)),
                searched(text::PAGE_FRIENDS.as_str(), text, player_commands(cx), 8)
                    .map(|g| g.at(5)),
                searched(text::app::HELP.as_str(), text, help_commands(false), 3).map(|g| g.at(6)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        },
    }
}

fn players_made(text: &str, cx: &App) -> Made {
    let players = player_commands(cx);
    let mut out = Vec::new();
    let none = players.is_empty();
    if text.is_empty() {
        out.extend(group(Some(text::PAGE_FRIENDS.as_str()), players));
        if none {
            out.extend(group(
                None,
                vec![Command::new(
                    page_id(Page::Players),
                    text::app::TYPE_A_LICHESS_USERNAME_TO_LOOK,
                    icon("user-search"),
                    go(Page::Players),
                )],
            ));
        }
    } else {
        out.extend(searched(text::PAGE_FRIENDS.as_str(), text, players, 12));
        let name = text.trim_start_matches('@').to_string();
        out.extend(group(
            None,
            vec![Command::new(
                format!("lookup:{text}"),
                text::app::look_up_on_lichess(text),
                icon("user-search"),
                move |window, cx| crate::pages::players::open_player(&name, window, cx),
            )],
        ));
    }
    Made::Plain(out)
}

fn home_made(cx: &App) -> Made {
    let places = places(cx);
    let pages: Vec<Command> = places
        .iter()
        .filter(|c| c.kind == Kind::Page)
        .cloned()
        .collect();
    Made::Home {
        modes: group(None, modes(false, cx)),
        resume: resume(cx),
        recent: crate::prefs::get(cx)
            .palette_recent
            .clone()
            .unwrap_or_default(),
        places,
        rest: [
            play_commands(cx),
            app_commands(cx),
            settings_commands(cx),
            player_commands(cx),
            help_commands(false),
        ]
        .concat(),
        pages,
    }
}
