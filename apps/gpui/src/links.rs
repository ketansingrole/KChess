use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use std::rc::Rc;

use gpui_kit::component::WindowExt as _;
use gpui_kit::*;

use crate::export::read_game_file;
use crate::game::BroadcastLink;
use crate::pages::analysis::Opening;
use crate::pages::{ActionInfo, PageCommand};
pub(crate) use kchess_domain::pasted::{Pasted, classify};

fn command(
    info: ActionInfo,
    detail: Option<String>,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> PageCommand {
    PageCommand {
        info,
        detail: detail.map(Into::into),
        run: Rc::new(run),
    }
}

fn answer_challenge(id: String) -> PageCommand {
    command(
        ActionInfo::new(
            format!("pasted:challenge:{id}"),
            text::app::ANSWER_THIS_CHALLENGE,
            "swords",
            "",
        ),
        Some(id.clone()),
        move |window, cx| crate::pages::online::show_challenge(&id, window, cx),
    )
}

fn commands(pasted: Pasted) -> Vec<PageCommand> {
    match pasted {
        Pasted::StudyChapter { study, chapter } => vec![command(
            ActionInfo::new(
                format!("pasted:study:{study}:{chapter}"),
                text::app::OPEN_THIS_STUDY_CHAPTER_ON_THE,
                "microscope",
                "",
            ),
            None,
            move |window, cx| crate::pages::analysis::open_study(&study, &chapter, window, cx),
        )],
        Pasted::Broadcast(link) => broadcast_commands(link),
        Pasted::Tv(channel) => vec![command(
            ActionInfo::new(
                format!("pasted:tv:{channel}"),
                text::app::WATCH_THIS_TV_CHANNEL,
                "tv",
                "",
            ),
            None,
            move |window, cx| crate::pages::watch::open_channel(channel.clone(), window, cx),
        )],
        Pasted::Tournament { system, id } => vec![command(
            ActionInfo::new(
                format!("pasted:tournament:{id}"),
                text::app::OPEN_THIS_TOURNAMENT,
                "trophy",
                "",
            ),
            None,
            move |window, cx| crate::pages::tournaments::open_event(system, &id, window, cx),
        )],
        Pasted::Profile(name) => vec![command(
            ActionInfo::new(
                format!("pasted:player:{name}"),
                text::app::open_s_profile(&name),
                "user-search",
                "",
            ),
            None,
            move |window, cx| crate::pages::players::open_player(&name, window, cx),
        )],
        Pasted::FidePlayer(id) => vec![command(
            ActionInfo::new(
                format!("pasted:fide:{id}"),
                text::app::OPEN_THIS_FIDE_PLAYER,
                "user-search",
                "",
            ),
            None,
            move |window, cx| crate::pages::players::open_fide_player(id, window, cx),
        )],
        Pasted::Puzzle(id) => vec![command(
            ActionInfo::new(
                format!("pasted:puzzle:{id}"),
                text::app::SOLVE_THIS_PUZZLE,
                "puzzle",
                "",
            ),
            Some(id.clone()),
            move |window, cx| crate::pages::puzzles::open_puzzle(id.clone(), window, cx),
        )],
        Pasted::Racer(id) => vec![command(
            ActionInfo::new(
                format!("pasted:racer:{id}"),
                text::app::SEE_THIS_PUZZLE_RACES_RESULTS,
                "zap",
                "",
            ),
            Some(id.clone()),
            move |window, cx| crate::pages::puzzles::open_race(id.clone(), window, cx),
        )],
        Pasted::Challenge(id) => vec![answer_challenge(id)],
        Pasted::Game(link) => {
            let id = link.id.clone();
            vec![command(
                ActionInfo::new(
                    format!("pasted:game:{id}"),
                    text::app::OPEN_THIS_GAME_ON_THE_ANALYSIS,
                    "microscope",
                    "",
                ),
                Some(id),
                move |window, cx| crate::pages::analysis::open_linked(&link, window, cx),
            )]
        }
        Pasted::ChesscomGame(id) => vec![command(
            ActionInfo::new(
                format!("pasted:chesscom:{id}"),
                text::app::OPEN_THIS_GAME_ON_THE_ANALYSIS,
                "microscope",
                "",
            ),
            None,
            move |window, cx| crate::pages::analysis::open_synced(&id, window, cx),
        )],
        Pasted::Moves(pgn) => moves_commands(pgn),
        Pasted::Position(fen) => position_commands(fen),
    }
}

fn broadcast_commands(link: BroadcastLink) -> Vec<PageCommand> {
    vec![command(
        ActionInfo::new(
            "pasted:broadcast",
            text::app::WATCH_THIS_BROADCAST,
            "radio",
            "",
        ),
        None,
        move |window, cx| {
            let link = match &link {
                BroadcastLink::Tour(tour) => BroadcastLink::Tour(tour.clone()),
                BroadcastLink::Round { round, game } => BroadcastLink::Round {
                    round: round.clone(),
                    game: game.clone(),
                },
            };
            crate::pages::watch::open_broadcast(link, window, cx)
        },
    )]
}

fn moves_commands(pgn: String) -> Vec<PageCommand> {
    vec![command(
        ActionInfo::new(
            "pasted:moves",
            text::app::ANALYSE_THESE_MOVES,
            "microscope",
            "",
        ),
        None,
        move |window, cx| {
            let pgn = pgn.clone();
            crate::pages::analysis::replace(window, cx, move |analysis, _, cx| {
                let opening = Opening {
                    ply: usize::MAX,
                    ..Opening::default()
                };
                analysis.open_pgn(&pgn, opening, cx)
            });
        },
    )]
}

fn position_commands(fen: String) -> Vec<PageCommand> {
    let orientation = kchess_domain::rules::fen_turn(&fen);
    let (analysed, edited) = (fen.clone(), fen);
    vec![
        command(
            ActionInfo::new(
                "pasted:analyse",
                text::app::ANALYSE_THIS_POSITION,
                "microscope",
                "",
            ),
            None,
            move |window, cx| {
                let fen = analysed.clone();
                crate::pages::analysis::replace(window, cx, move |analysis, _, cx| {
                    analysis.load(Some(&fen), cx);
                    true
                });
            },
        ),
        command(
            ActionInfo::new(
                "pasted:edit",
                text::app::EDIT_THIS_POSITION,
                "pencil-ruler",
                "",
            ),
            None,
            move |window, cx| {
                let setup = crate::game::setup_from_fen(&edited);
                crate::pages::editor::edit_position(setup, orientation, window, cx)
            },
        ),
    ]
}

pub(crate) fn pasted(text: &str) -> Vec<PageCommand> {
    classify(text).map(commands).unwrap_or_default()
}

pub(crate) fn open_pasted(window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    crate::slow_calls::call("the clipboard");
    let item = cx.read_from_clipboard();
    let text = item
        .as_ref()
        .and_then(|item| item.text())
        .unwrap_or_default();
    if let Some(command) = pasted(text.trim()).into_iter().next() {
        (command.run)(window, cx);
    } else if let Some(bytes) = item.as_ref().and_then(clipboard_picture) {
        open_picture(bytes, window, cx);
    } else {
        window.push_notice(text::app::COPY_A_PGN_A_FEN_A, cx);
    }
}

pub(crate) fn clipboard_picture(item: &ClipboardItem) -> Option<Vec<u8>> {
    item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::Image(image) => Some(image.bytes.clone()),
        _ => None,
    })
}

pub(crate) fn open_picture(bytes: Vec<u8>, window: &mut Window, cx: &mut App) {
    let read =
        cx.background_spawn(async move { kchess_ui_reader::picture::read_board_picture(&bytes) });
    window
        .spawn(cx, async move |cx| {
            let read = read.await;
            cx.update(|window, cx| show_picture(read, window, cx)).ok();
        })
        .detach();
}

fn show_picture(
    read: Result<kchess_ui_reader::picture::Recognised, kchess_ui_reader::picture::Refusal>,
    window: &mut Window,
    cx: &mut App,
) {
    match read {
        Ok(recognised) => {
            let orientation = if recognised.white_at_bottom {
                shakmaty::Color::White
            } else {
                shakmaty::Color::Black
            };
            crate::pages::editor::edit_picture(
                &recognised.fen,
                orientation,
                recognised.doubtful,
                window,
                cx,
            )
        }
        Err(refusal) => {
            crate::log::write(
                kchess_contracts::Level::Info,
                "picture",
                &format!("a board picture was not read: {refusal}"),
            );
            kchess_ui_app::notifications::error(
                Some(text::app::COULD_NOT_SET_UP_THAT_POSITION.as_str()),
                refusal.to_string(),
                window,
                cx,
            );
        }
    }
}

const DROPPED_PICTURE_MAX_BYTES: u64 = 40 * 1024 * 1024;

const DATABASE_IMPORT_EXTENSIONS: [&str; 5] = [".pgn", ".pgn.zst", ".pgn.bz2", ".zip", ".7z"];

pub(crate) fn open_dropped(paths: &ExternalPaths, window: &mut Window, cx: &mut App) {
    let Some(path) = paths.paths().first().cloned() else {
        return;
    };
    if kchess_ui_reader::picture::is_picture_file(&path) {
        open_dropped_picture(path, window, cx);
        return;
    }
    if crate::shell::current_page(cx) == Some(crate::pages::Page::Database)
        && is_database_import(&path)
    {
        crate::pages::database::import_dropped(path, window, cx);
        return;
    }
    let read = cx.background_spawn(async move { read_game_file(&path) });
    window
        .spawn(cx, async move |cx| {
            let text = read.await;
            cx.update(|window, cx| open_dropped_text(text, window, cx))
                .ok();
        })
        .detach();
}

fn is_database_import(path: &std::path::Path) -> bool {
    let name = path.to_string_lossy().to_ascii_lowercase();
    DATABASE_IMPORT_EXTENSIONS
        .iter()
        .any(|extension| name.ends_with(extension))
}

fn open_dropped_picture(path: std::path::PathBuf, window: &mut Window, cx: &mut App) {
    let read = cx.background_spawn(async move {
        use crate::log::ResultExt as _;
        let size = std::fs::metadata(&path)
            .warn_on_err()
            .map(|file| file.len());
        if size.is_none_or(|size| size > DROPPED_PICTURE_MAX_BYTES) {
            return Err(kchess_ui_reader::picture::Refusal::Unreadable);
        }
        std::fs::read(&path)
            .warn_on_err()
            .ok_or(kchess_ui_reader::picture::Refusal::Unreadable)
            .and_then(|bytes| kchess_ui_reader::picture::read_board_picture(&bytes))
    });
    window
        .spawn(cx, async move |cx| {
            let read = read.await;
            cx.update(|window, cx| show_picture(read, window, cx)).ok();
        })
        .detach();
}

fn open_dropped_text(text: Option<String>, window: &mut Window, cx: &mut App) {
    let Some(text) = text else {
        kchess_ui_app::notifications::error(
            Some(text::app::COULD_NOT_OPEN_THAT_FILE.as_str()),
            text::app::DROP_A_PGN_OR_FEN_FILE,
            window,
            cx,
        );
        return;
    };
    let games = kchess_domain::position::pgn_games(&text).len();
    if games > 1 {
        crate::shell::open(crate::pages::Page::Studies, window, cx);
        crate::pages::studies::StudiesPage::open_import_with(Some(text), window, cx);
        return;
    }
    kchess_ui_board::analysis::open(kchess_ui_board::analysis::Open::Import(text), window, cx);
}
