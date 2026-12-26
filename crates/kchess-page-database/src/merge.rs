use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, LibraryId, StudyName};
use kchess_contracts::types::{DatabaseInfo, GameDbMerged};
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use kchess_ui_app::studies::StudyHandle;
use kchess_ui_board::analysis::Open;
use kchess_ui_data::game_db::Chosen;

use crate::core::AppCore;
use crate::loading;
use crate::target;

pub(crate) fn merge(from: DatabaseInfo, chosen: Chosen, window: &mut Window, cx: &mut App) {
    let library = cx.global::<StudyHandle>().0.read(cx);
    let ask = target::Ask {
        title: text::database::MERGE_INTO_A_STUDY_2.as_str(),
        choices: target::study_targets(library.items()),
        kind: text::database::STUDY.as_str(),
        first: None,
        name: library.fresh_name(&from.name),
        confirm: text::database::MERGE.to_string(),
        glyph: "book-plus",
    };
    target::open(ask, window, cx, move |into, name, window, cx| {
        start(from.id.clone(), chosen.clone(), into, name, window, cx);
    });
}

fn start(
    database: String,
    chosen: Chosen,
    study: Option<String>,
    name: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let request = cx.global::<AppCore>().request(calls::build(|| {
        let (games, search) = chosen.parts()?;
        Ok(calls::GameDbMergeGames {
            database: DatabaseId::new(database)?,
            games,
            search,
            study: study.map(LibraryId::new).transpose()?,
            name: name.map(StudyName::new).transpose()?,
        })
    }));
    window
        .spawn(cx, async move |cx| {
            let answer = request.await;
            cx.update(|window, cx| match answer {
                Ok(merged) => {
                    let library = cx.global::<StudyHandle>().0.clone();
                    library.update(cx, |library, cx| library.apply(&merged.saved, cx));
                    let name = library
                        .read(cx)
                        .study(&merged.study)
                        .map(|study| study.name.clone())
                        .unwrap_or_default();
                    window.push_notice(Notice::success(summary(&merged, &name)), cx);
                    kchess_ui_board::analysis::open(
                        Open::StudyLine {
                            study: merged.study,
                            chapter: merged.chapter,
                            moves: Vec::new(),
                        },
                        window,
                        cx,
                    );
                }
                Err(cause) => kchess_ui_app::notifications::error(
                    Some(text::database::COULD_NOT_MERGE_THE_GAMES.as_str()),
                    loading::failure("database", &cause),
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
}

pub(crate) fn summary(merged: &GameDbMerged, study: &str) -> String {
    let mut summary = text::database::merged_into(
        text::games_count(text::Count::of(merged.merged as f64)),
        study,
    );
    if merged.left_out > 0 {
        summary.push_str(&text::database::from_another_position_left_out(
            merged.left_out,
        ));
    }
    if merged.no_room > 0 {
        summary.push_str(&text::database::more_did_not_fit_in_one(merged.no_room));
    }
    summary
}
