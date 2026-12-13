use gpui_kit::component::Icon;
use gpui_kit::*;
use kchess_ui::text;

use super::command::{Command, Kind};
use super::settings::toggles;
use crate::assets::icon;
use crate::online::Phase;
use crate::pages::PageExt as _;
use crate::pages::{ActionRole, Page};

pub(super) fn go(page: Page) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| crate::shell::open(page, window, cx)
}

pub(super) fn page_id(page: Page) -> String {
    format!("page:{page:?}")
}

fn current(page: Page, cx: &App) -> Option<String> {
    (crate::shell::current_page(cx) == Some(page)).then(|| text::app::CURRENT.into())
}

pub(super) fn places(cx: &App) -> Vec<Command> {
    Page::all()
        .map(|page| {
            let info = page.info();
            Command::new(page_id(page), info.label, icon(info.icon), go(page))
                .kind(Kind::Page)
                .keywords(info.keywords)
                .kbds(
                    crate::pages::opened_by(page, cx)
                        .and_then(|action| crate::menu::keys(action.as_ref(), cx)),
                )
                .hint(current(page, cx))
        })
        .chain(crate::pages::places(cx).into_iter().map(Command::of))
        .collect()
}

pub(super) fn page_commands(cx: &App) -> Vec<Command> {
    let own_settings = crate::shell::zen_page(cx).then(|| toggles(true, cx));
    own_settings
        .into_iter()
        .flatten()
        .chain(crate::shell::page_commands(cx).into_iter().map(|command| {
            let keys = match command.info.role {
                Some(ActionRole::Copy) => crate::menu::keys(&gpui_kit::component::input::Copy, cx),
                Some(ActionRole::New) => crate::menu::keys(&crate::menu::New, cx),
                Some(ActionRole::Flip) => crate::menu::keys(&crate::menu::FlipBoard, cx),
                None => None,
            };
            Command::of(command).kbds(keys)
        }))
        .collect()
}

pub(super) fn resume(cx: &App) -> Vec<Command> {
    let online = crate::online::handle(cx).read(cx);
    let mut list = Vec::new();
    let playing = kchess_ui_app::online_game::facts(cx).map_or_else(
        || online.phase() == Phase::Playing,
        |facts| facts.phase == kchess_domain::online_game::model::GamePhase::Playing,
    );
    if playing && crate::shell::current_page(cx) != Some(Page::Online) {
        list.push(
            Command::new(
                "resume:online",
                text::app::RETURN_TO_YOUR_ONLINE_GAME,
                icon("globe"),
                go(Page::Online),
            )
            .hint(Some(text::app::IN_PROGRESS)),
        );
    }
    list
}

pub(super) fn modes(include_go: bool, cx: &App) -> Vec<Command> {
    let rows: [(&'static str, &str, Icon, Option<String>); 5] = [
        (
            "",
            text::app::GO_TO_PAGE.as_str(),
            icon("arrow-right"),
            crate::menu::keys(&crate::menu::Search, cx),
        ),
        (
            ">",
            text::app::RUN_A_COMMAND_2.as_str(),
            icon("terminal"),
            crate::menu::keys(&crate::menu::Commands, cx),
        ),
        (
            "@",
            text::app::FIND_A_PLAYER.as_str(),
            icon("at-sign"),
            None,
        ),
        (
            "#",
            text::app::CHANGE_A_SETTING.as_str(),
            icon("sliders-horizontal"),
            None,
        ),
        (
            "?",
            text::app::SEARCH_HELP.as_str(),
            icon("circle-help"),
            None,
        ),
    ];
    rows.into_iter()
        .filter(|(prefix, ..)| {
            (include_go || !prefix.is_empty()) && !(include_go && *prefix == "?")
        })
        .map(|(prefix, label, glyph, kbds)| {
            let mut command = Command::new(format!("mode:{prefix}"), label, glyph, |_, _| {});
            if !prefix.is_empty() {
                command = command.detail(prefix);
            }
            command.prefix = Some(prefix);
            command.kbds(kbds)
        })
        .collect()
}
