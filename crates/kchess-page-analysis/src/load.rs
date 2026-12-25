use crate::log::ResultExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;

use kchess_contracts::calls;
use kchess_contracts::check::{GameId, LichessId, StudyId};

use kchess_contracts::{ErrorKind, Level};
use kchess_ui_board::analysis::{Analysis, AnalysisBoard, Open, Saving, Shown};

use super::{AnalysisPage, Opening};
use crate::core::AppCore;
use crate::game::played::GameOrigin;
use crate::game::session::SessionSaver;
use crate::study::Settled;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::Page;
use kchess_ui_nav::sections::Section;

pub(crate) fn board(window: &mut Window, cx: &mut App) -> Option<Entity<AnalysisPage>> {
    kchess_ui_nav::shell::made::<AnalysisPage>(window, cx)
}

pub(crate) fn when_read(
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(Entity<AnalysisPage>, &mut Window, &mut App) + 'static,
) {
    let Some(analysis) = board(window, cx) else {
        return;
    };
    let asked = window.focused(cx);
    analysis.update(cx, |page, cx| {
        SessionSaver::when_read(
            page,
            move |_, window, cx| {
                let analysis = cx.entity();
                window.defer(cx, move |window, cx| {
                    kchess_ui_nav::shell::keeping_keys_since(asked, window, cx, |window, cx| {
                        then(analysis, window, cx)
                    })
                });
            },
            window,
            cx,
        );
    });
}

use kchess_ui_board::analysis::{hold_open, is_latest_open, start_open};

pub fn replace(
    window: &mut Window,
    cx: &mut App,
    load: impl Fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>) -> bool + 'static,
) {
    kchess_ui_board::analysis::supersede_opens(cx);
    when_read(window, cx, move |analysis, window, cx| {
        replace_read(analysis, window, cx, load)
    });
}

pub(crate) fn replace_read(
    analysis: Entity<AnalysisPage>,
    window: &mut Window,
    cx: &mut App,
    load: impl Fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>) -> bool + 'static,
) {
    replace_loaded(analysis, std::rc::Rc::new(load), window, cx);
}

fn replace_loaded(analysis: Entity<AnalysisPage>, load: Load, window: &mut Window, cx: &mut App) {
    let board = analysis.read(cx);
    if board.study_writes_pending() {
        save_study_then(analysis, load, window, cx);
    } else if board.unsaved() {
        ask_first(analysis, load, window, cx);
    } else {
        run(&analysis, &*load, window, cx);
    }
}

fn run(
    analysis: &Entity<AnalysisPage>,
    load: &dyn Fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>) -> bool,
    window: &mut Window,
    cx: &mut App,
) {
    if analysis.update(cx, |analysis, cx| load(analysis, window, cx)) {
        kchess_ui_nav::shell::open(Page::Analysis, window, cx);
    }
}

fn save_study_then(analysis: Entity<AnalysisPage>, load: Load, window: &mut Window, cx: &mut App) {
    let turn = start_open(cx);
    let settled = analysis.update(cx, |analysis, cx| analysis.settle_study(cx, |_, _| ()));
    let task = window.spawn(cx, async move |cx| {
        let settled = settled.await;
        cx.update(|window, cx| match settled {
            _ if !is_latest_open(turn, cx) => {}
            Settled::Saved(()) => replace_loaded(analysis, load, window, cx),
            Settled::Moved => {}
            Settled::Kept => ask_first(analysis, load, window, cx),
        })
        .ok();
    });
    hold_open(task, cx);
}

fn ask_first(analysis: Entity<AnalysisPage>, load: Load, window: &mut Window, cx: &mut App) {
    crate::widgets::open_alert_dialog(window, cx, move |dialog, _, cx| {
        let palette = *cx.global::<crate::theme::Palette>();
        let (discard_analysis, discard_load) = (analysis.clone(), load.clone());
        let discard = Button::new("replace-analysis-discard")
            .small()
            .outline()
            .danger()
            .label(text::analysis::DONT_SAVE)
            .on_click(move |_, window, cx| {
                window.close_dialog(cx);
                run(&discard_analysis, &*discard_load, window, cx);
            });
        let keep = Button::new("replace-analysis-cancel")
            .small()
            .outline()
            .label(text::CANCEL)
            .on_click(|_, window, cx| window.close_dialog(cx));
        let saving = {
            let (analysis, load) = (analysis.clone(), load.clone());
            move |window: &mut Window, cx: &mut App| save_then(&analysis, load.clone(), window, cx)
        };
        let on_enter = saving.clone();
        let save = Button::new("replace-analysis-save")
            .small()
            .primary()
            .label(text::analysis::SAVE_AS_STUDY)
            .on_click(move |_, window, cx| {
                window.close_dialog(cx);
                saving(window, cx);
            });
        dialog
            .title(text::analysis::SAVE_THE_ANALYSIS_FIRST)
            .description(text::analysis::THE_ANALYSIS_BOARD_HAS_MOVES_THAT)
            .on_ok(move |_, window, cx| {
                on_enter(window, cx);
                true
            })
            .footer(crate::widgets::dialog_footer(
                None,
                Some(discard.into_any_element()),
                [keep.into_any_element(), save.into_any_element()],
                &palette,
            ))
    });
}

type Load = std::rc::Rc<dyn Fn(&mut AnalysisPage, &mut Window, &mut Context<AnalysisPage>) -> bool>;

fn save_then(analysis: &Entity<AnalysisPage>, load: Load, window: &mut Window, cx: &mut App) {
    let name = analysis.read(cx).players().unwrap_or_else(|| {
        cx.global::<crate::studies::StudyHandle>()
            .0
            .read(cx)
            .fresh_name(text::analysis::UNTITLED_STUDY.as_str())
    });
    let saved = analysis.update(cx, |analysis, cx| analysis.save_as_study(name.clone(), cx));
    let analysis = analysis.clone();
    window
        .spawn(cx, async move |cx| {
            let saved = saved.await;
            cx.update(|window, cx| match saved {
                Ok(_) => {
                    window.push_notice(
                        Notice::success(text::analysis::saved_as_the_study(&name)),
                        cx,
                    );
                    run(&analysis, &*load, window, cx);
                }
                Err(cause) => kchess_ui_app::notifications::error(
                    Some(text::analysis::COULD_NOT_SAVE_THE_ANALYSIS.as_str()),
                    text::said(&cause),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
}

pub fn new_board(window: &mut Window, cx: &mut App) {
    replace(window, cx, |analysis, _, cx| {
        analysis.load(None, cx);
        true
    });
}

fn import(text: String, window: &mut Window, cx: &mut App) {
    kchess_ui_board::analysis::supersede_opens(cx);
    when_read(window, cx, move |analysis, window, cx| {
        kchess_ui_nav::shell::open(Page::Analysis, window, cx);
        analysis.update(cx, |analysis, cx| analysis.import_text(text, window, cx));
    });
}

pub(crate) fn practise_game(
    game: kchess_contracts::types::MistakeGame,
    items: Vec<kchess_contracts::types::Drill>,
    window: &mut Window,
    cx: &mut App,
) {
    when_read(window, cx, move |analysis, window, cx| {
        if analysis.read(cx).mainline_key() == game.key {
            analysis.update(cx, |analysis, cx| analysis.practise_game(&game, items, cx));
            kchess_ui_nav::shell::open(Page::Analysis, window, cx);
            return;
        }
        replace_read(analysis, window, cx, move |analysis, _, cx| {
            analysis.practise_game(&game, items.clone(), cx)
        });
    });
}

pub(crate) fn open_line(moves: Vec<String>, window: &mut Window, cx: &mut App) {
    replace(window, cx, move |analysis, _, cx| {
        analysis.load_line(&moves, cx);
        true
    });
}

pub(crate) fn analyse_puzzle(
    puzzle: kchess_contracts::types::Puzzle,
    wrong_moves: Vec<kchess_contracts::types::PuzzleWrongMove>,
    window: &mut Window,
    cx: &mut App,
) {
    replace(window, cx, move |analysis, _, cx| {
        analysis.open_puzzle(&puzzle, &wrong_moves, cx)
    });
}

pub(crate) fn open_exported(
    id: &str,
    white: String,
    black: String,
    orientation: shakmaty::Color,
    window: &mut Window,
    cx: &mut App,
) {
    let origin = GameOrigin {
        white: Some(white),
        black: Some(black),
        ..GameOrigin::lichess(id)
    };
    open_exported_at(id, origin, orientation, 0, None, window, cx);
}

pub fn open_linked(link: &crate::game::GameLink, window: &mut Window, cx: &mut App) {
    let connected = crate::accounts::handle(cx)
        .read(cx)
        .active(cx)
        .is_some_and(|account| !account.is_empty());
    let challenge =
        (connected && link.ply.is_none() && link.id.len() == 8).then(|| link.id.clone());
    open_exported_at(
        &link.id,
        GameOrigin::lichess(&link.id),
        link.orientation,
        link.ply.unwrap_or(0),
        challenge,
        window,
        cx,
    );
}

fn open_exported_at(
    id: &str,
    origin: GameOrigin,
    orientation: shakmaty::Color,
    ply: usize,
    challenge: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let turn = start_open(cx);
    let export = cx.global::<AppCore>().lookup(calls::build(|| {
        Ok(calls::ExportGame {
            id: GameId::new(id.to_string())?,
        })
    }));
    let opening = Opening {
        ply,
        orientation: Some(orientation),
        origin: Some(origin),
        review: false,
    };
    let pgn = async move {
        match (export.await, challenge) {
            (Ok(pgn), _) => Ok(pgn),
            (Err(cause), Some(id)) if cause.kind == Some(ErrorKind::NotFound) => {
                Err(Unfetched::Challenge(id))
            }
            (Err(cause), _) => Err(Unfetched::Message(text::analysis::could_not_open_the_game(
                kchess_ui_app::loading::failure("analysis", &cause),
            ))),
        }
    };
    open_fetched(turn, pgn, opening, window, cx);
}

pub fn open_study(study: &str, chapter: &str, window: &mut Window, cx: &mut App) {
    let turn = start_open(cx);
    let fetch = cx.global::<AppCore>().lookup(calls::build(|| {
        Ok(calls::LichessStudyChapter {
            id: LichessId::new(study.to_string())?,
            chapter: StudyId::new(chapter.to_string())?,
        })
    }));
    let task = window.spawn(cx, async move |cx| {
        let pgn = match fetch.await {
            Ok(found) => Some(found.pgn),
            Err(_) if !cx.update(|_, cx| is_latest_open(turn, cx)).unwrap_or(false) => return,
            Err(cause) => {
                let message = text::analysis::could_not_open_the_study(
                    kchess_ui_app::loading::failure("analysis", &cause),
                );
                cx.update(|window, cx| window.push_notice(message, cx)).ok();
                return;
            }
        };
        cx.update(|window, cx| {
            let orientation = pgn.as_deref().and_then(crate::game::pgn_orientation);
            let pgn = async move {
                pgn.ok_or_else(|| {
                    Unfetched::Message(text::analysis::THAT_STUDY_COULD_NOT_BE_READ.into())
                })
            };
            let opening = Opening {
                orientation,
                ..Opening::default()
            };
            open_fetched(turn, pgn, opening, window, cx);
        })
        .ok();
    });
    hold_open(task, cx);
}

enum Unfetched {
    Message(String),
    Challenge(String),
}

fn open_fetched(
    turn: crate::loading::Turn,
    pgn: impl std::future::Future<Output = Result<String, Unfetched>> + 'static,
    opening: Opening,
    window: &mut Window,
    cx: &mut App,
) {
    let task = window.spawn(cx, async move |cx| {
        let pgn = pgn.await;
        cx.update(|window, cx| match pgn {
            _ if !is_latest_open(turn, cx) => {}
            Ok(pgn) => show_fetched(pgn, opening, window, cx),
            Err(Unfetched::Message(message)) => window.push_notice(message, cx),
            Err(Unfetched::Challenge(id)) => {
                kchess_ui_nav::link::follow(Link::Challenge(id), window, cx)
            }
        })
        .ok();
    });
    hold_open(task, cx);
}

fn show_fetched(pgn: String, opening: Opening, window: &mut Window, cx: &mut App) {
    if !crate::game::pgn_analysable(&pgn) || crate::game::tree::TreeNode::from_pgn(&pgn).is_none() {
        window.push_notice(text::analysis::THE_ANALYSIS_BOARD_CANNOT_OPEN_THIS, cx);
        return;
    }
    crate::replace(window, cx, move |analysis, _, cx| {
        analysis.open_pgn(&pgn, opening.clone(), cx)
    });
}

pub fn open_synced(id: &str, window: &mut Window, cx: &mut App) {
    let turn = start_open(cx);
    let read = cx.global::<AppCore>().lookup(calls::build(|| {
        Ok(calls::SyncedGame {
            id: GameId::new(id.to_string())?,
        })
    }));
    let task = window.spawn(cx, async move |cx| {
        let read = read.await;
        cx.update(|window, cx| match read {
            _ if !is_latest_open(turn, cx) => {}
            Ok(Some(game)) if game.pgn.is_some() => {
                let opening = Opening {
                    ply: 0,
                    orientation: Some(game.color),
                    origin: Some(GameOrigin::synced(&game)),
                    review: false,
                };
                show_fetched(game.pgn.unwrap_or_default(), opening, window, cx);
            }
            Ok(_) => not_synced(window, cx),
            Err(cause) => window.push_notice(
                text::analysis::could_not_open_the_game(kchess_ui_app::loading::failure(
                    "analysis", &cause,
                )),
                cx,
            ),
        })
        .ok();
    });
    hold_open(task, cx);
}

fn not_synced(window: &mut Window, cx: &mut App) {
    let note = Notice::new().message(text::analysis::THAT_GAME_ISNT_IN_YOUR_SYNCED);
    let note = if crate::accounts::handle(cx).read(cx).chesscom().is_empty() {
        crate::widgets::action_notification(
            note,
            "chesscom-link-add",
            text::analysis::ADD_PLAYER.as_str(),
            |window, cx| kchess_ui_nav::shell::open_settings(Section::Accounts, window, cx),
        )
    } else {
        crate::widgets::action_notification(
            note,
            "chesscom-link-sync",
            text::analysis::SYNC.as_str(),
            |window, cx| {
                crate::accounts::handle(cx)
                    .update(cx, |accounts, cx| accounts.sync_chesscom(None, window, cx))
            },
        )
    };
    window.push_notice(note, cx);
}

fn open_library_study(id: String, window: &mut Window, cx: &mut App) {
    when_read(window, cx, move |analysis, window, cx| {
        if analysis.read(cx).study_id() == id {
            kchess_ui_nav::shell::open(Page::Analysis, window, cx);
            return;
        }
        replace_read(
            analysis,
            window,
            cx,
            move |analysis, window, cx| match analysis.open_study(&id, None, cx) {
                Ok(()) => true,
                Err(cause) => {
                    kchess_ui_app::notifications::error(None, text::said(&cause), window, cx);
                    false
                }
            },
        );
    });
}

fn open_study_line(
    id: String,
    chapter: String,
    moves: Vec<String>,
    window: &mut Window,
    cx: &mut App,
) {
    when_read(window, cx, move |analysis, window, cx| {
        let shown = {
            let board = analysis.read(cx);
            board.study_id() == id && board.chapter_id() == chapter
        };
        if shown {
            analysis.update(cx, |analysis, cx| analysis.show_line(&moves, cx));
            kchess_ui_nav::shell::open(Page::Analysis, window, cx);
            return;
        }
        replace_read(
            analysis,
            window,
            cx,
            move |analysis, window, cx| match analysis.open_study(&id, Some(&chapter), cx) {
                Ok(()) => {
                    analysis.show_line(&moves, cx);
                    true
                }
                Err(cause) => {
                    kchess_ui_app::notifications::error(None, text::said(&cause), window, cx);
                    false
                }
            },
        );
    });
}

fn new_study(name: String, window: &mut Window, cx: &mut App) {
    replace(window, cx, move |analysis, window, cx| {
        analysis.load(None, cx);
        let saved = analysis.save_as_study(name.clone(), cx);
        window
            .spawn(cx, async move |cx| {
                if let Err(cause) = saved.await {
                    crate::log::write(
                        Level::Warn,
                        "studies",
                        &format!("Could not save study: {cause}"),
                    );
                    cx.update(|window, cx| {
                        kchess_ui_app::notifications::error(None, text::said(&cause), window, cx)
                    })
                    .ok();
                }
            })
            .detach();
        true
    });
}

fn study_changed(saved: String, window: &mut Window, cx: &mut App) {
    if let Some(analysis) = board(window, cx)
        && analysis.read(cx).study_id() == saved
    {
        let chapter = analysis.read(cx).chapter_id().to_string();
        analysis.update(cx, |analysis, cx| {
            if analysis.unsaved_study_edits() {
                drop(analysis.flush_study(cx));
            } else {
                analysis.open_study(&saved, Some(&chapter), cx).log_err();
            }
        });
    }
}

struct Board;

impl AnalysisBoard for Board {
    fn open(&self, open: Open, window: &mut Window, cx: &mut App) {
        match open {
            Open::Pgn {
                pgn,
                opening,
                unreadable,
            } => replace(window, cx, move |analysis, window, cx| {
                let opened = analysis.open_pgn(&pgn, opening.clone(), cx);
                if !opened && unreadable {
                    kchess_ui_app::notifications::error(
                        Some(text::analysis::COULD_NOT_OPEN_THE_GAME_2.as_str()),
                        text::analysis::THAT_GAME_COULD_NOT_BE_READ,
                        window,
                        cx,
                    );
                }
                opened
            }),
            Open::Position(fen) => replace(window, cx, move |analysis, _, cx| {
                analysis.load(fen.as_deref(), cx);
                true
            }),
            Open::Import(text) => import(text, window, cx),
            Open::Played { game, review } => replace(window, cx, move |analysis, _, cx| {
                analysis.open_played(&game, review, cx)
            }),
            Open::Setup { setup, orientation } => replace(window, cx, move |analysis, _, cx| {
                analysis.analyse_setup(&setup, orientation, cx)
            }),
            Open::Line(moves) => open_line(moves, window, cx),
            Open::Study(id) => open_library_study(id, window, cx),
            Open::NewStudy(name) => new_study(name, window, cx),
            Open::StudyLine {
                study,
                chapter,
                moves,
            } => open_study_line(study, chapter, moves, window, cx),
            Open::StudyChanged(id) => study_changed(id, window, cx),
            Open::LichessChapter { study, chapter } => open_study(&study, &chapter, window, cx),
            Open::Linked(link) => open_linked(&link, window, cx),
            Open::Exported {
                id,
                white,
                black,
                orientation,
            } => open_exported(&id, white, black, orientation, window, cx),
            Open::Puzzle {
                puzzle,
                wrong_moves,
            } => analyse_puzzle(puzzle, wrong_moves, window, cx),
            Open::Practise { game, items } => practise_game(game, items, window, cx),
        }
    }

    fn shown(&self, window: &mut Window, cx: &mut App) -> Option<Shown> {
        let board = board(window, cx)?;
        let board = board.read(cx);
        Some(Shown {
            study_id: board.study_id().to_string(),
            pgn: board.pgn(),
            event: board.header(kchess_domain::pgn::tag::EVENT),
        })
    }

    fn save_study(&self, window: &mut Window, cx: &mut App) -> Option<Saving> {
        let board = board(window, cx)?;
        let saving = board.update(cx, |board, cx| board.flush_study(cx));
        Some(Box::pin(saving))
    }
}

pub fn init(cx: &mut App) {
    cx.set_global(Analysis(std::rc::Rc::new(Board)));
}
