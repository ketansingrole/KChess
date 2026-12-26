use super::{DatabasePage, event, manage, merge, report, store};
use crate::core::AppCore;
use crate::game_db::{Chosen, GameDbHandle};
use crate::loading;
use crate::target;
use crate::widgets;
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{DatabaseId, GameDbGameId, PgnSavePath};
use kchess_contracts::types::{
    DatabaseSource, GameDbQueryFields, GameDbRow, GameDbStructure, GameDbTheme,
};
use kchess_ui::icon;
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use kchess_ui_nav::link::Link;

impl DatabasePage {
    pub(super) fn show_database(
        &mut self,
        database: String,
        player: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_filters(window, cx);
        let kept = database.clone();
        store(cx, |prefs| prefs.database = Some(kept));
        self.database_select.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(database.clone()), window, cx)
        });
        self.database = Some(database);
        self.player_input
            .update(cx, |input, cx| input.set_value(player, window, cx));
        self.reload(cx);
    }

    pub(crate) fn show_structure(
        &mut self,
        database: String,
        player: String,
        structure: GameDbStructure,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_database(database, player, window, cx);
        self.structure_select.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::new_static(structure.as_str()), window, cx)
        });
        self.structure = Some(structure);
        self.more = true;
        self.reload(cx);
    }

    pub(crate) fn show_theme(
        &mut self,
        database: String,
        player: String,
        theme: GameDbTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_database(database, player, window, cx);
        self.theme_select.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::new_static(theme.as_str()), window, cx)
        });
        self.theme = Some(theme);
        self.more = true;
        self.reload(cx);
    }

    pub(crate) fn show_position(
        &mut self,
        fen: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.clear_filters(window, cx);
        self.position = Some(fen);
        self.reload(cx);
    }

    pub(super) fn open_game(
        &mut self,
        row: &GameDbRow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(database) = self.database.clone() {
            kchess_ui_board::analysis::open_database_game(
                database,
                row.id,
                row.white.clone(),
                row.black.clone(),
                window,
                cx,
            );
        }
    }

    pub(super) fn found(&self, cx: &App) -> Option<Chosen> {
        let database = self.database.clone()?;
        Some(Chosen::Search(Box::new(GameDbQueryFields {
            offset: 0,
            ..self.query(database, cx)
        })))
    }

    fn ask_delete_games(
        &self,
        chosen: Chosen,
        count: u64,
        game: Option<&GameDbRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(info) = self.shown_database(cx).cloned() else {
            return;
        };
        let (title, description) = match game {
            Some(game) => (
                text::database::DELETE_THIS_GAME.to_string(),
                text::database::against_is_removed_from(&game.white, &game.black, &info.name),
            ),
            None => (
                text::database::delete(text::games_count(text::Count::of(count as f64))),
                text::database::every_game_this_search_finds_is(&info.name),
            ),
        };
        widgets::confirm_danger(
            window,
            cx,
            title,
            description,
            text::database::DELETE_2,
            move |_, cx| {
                let db = cx.global::<GameDbHandle>().0.clone();
                db.update(cx, |db, cx| {
                    db.delete_games(info.id.clone(), chosen.clone(), cx)
                });
            },
        );
    }

    fn merge_games(&self, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(info) = self.shown_database(cx).cloned() {
            merge::merge(info, chosen, window, cx);
        }
    }

    fn copy_games(&self, chosen: Chosen, count: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(info) = self.shown_database(cx).cloned() {
            target::copy(info, chosen, count, window, cx);
        }
    }

    fn export(&self, chosen: Chosen, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(database) = self.database.clone() else {
            return;
        };
        let place = kchess_ui_board::export::choose_new_path(&format!("{name}.pgn"), cx);
        cx.spawn_in(window, async move |_, cx| {
            let saved = match place.await {
                None => return,
                Some(Err(cause)) => Err(cause),
                Some(Ok(path)) => {
                    let export = calls::build(|| {
                        let (games, search) = chosen.parts()?;
                        Ok(calls::GameDbExport {
                            database: DatabaseId::new(database)?,
                            path: PgnSavePath::new(path.to_string_lossy().into_owned())?,
                            games,
                            search,
                        })
                    });
                    let Ok(request) = cx.update(|_, cx| cx.global::<AppCore>().request(export))
                    else {
                        return;
                    };
                    request
                        .await
                        .map_err(|cause| loading::failure("database", &cause))
                }
            };
            cx.update(|window, cx| match saved {
                Ok(saved) => window.push_notice(
                    Notice::success(text::database::saved(text::games_count(text::Count::of(
                        saved as f64,
                    )))),
                    cx,
                ),
                Err(cause) => kchess_ui_app::notifications::error(
                    Some(text::database::COULD_NOT_SAVE_THE_GAMES.as_str()),
                    cause,
                    window,
                    cx,
                ),
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn games_menu(
        &self,
        chosen: Chosen,
        count: u64,
        game: Option<GameDbRow>,
        cx: &mut Context<Self>,
    ) -> GamesMenu {
        let file_name = match (&game, self.shown_database(cx)) {
            (Some(game), _) => kchess_ui_board::export::game_file_name(&game.white, &game.black),
            (None, Some(info)) => kchess_ui_board::export::file_name(&info.name),
            (None, None) => "games".to_string(),
        };
        GamesMenu {
            chosen,
            count,
            game,
            file_name,
            busy: cx.global::<GameDbHandle>().0.read(cx).busy(cx),
            editable: self
                .shown_database(cx)
                .is_some_and(|info| info.source != DatabaseSource::Own),
            page: cx.entity().downgrade(),
        }
    }

    fn event_table(
        &mut self,
        game: u64,
        event: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(database) = self.database.clone() {
            event::open(cx.entity().downgrade(), database, game, event, window, cx);
        }
    }

    pub(super) fn guess(&mut self, row: &GameDbRow, window: &mut Window, cx: &mut Context<Self>) {
        let Some(database) = self.database.clone() else {
            return;
        };
        let request = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::GameDbGame {
                database: DatabaseId::new(database)?,
                game: GameDbGameId::new(row.id)?,
            })
        }));
        let winner = row.result.winner();
        self.guessing = Some(cx.spawn_in(window, async move |_, cx| {
            let pgn = request.await;
            cx.update(|window, cx| match pgn {
                Ok(pgn) => kchess_ui_nav::link::follow(
                    Link::guess_moves_as_winner(pgn, winner),
                    window,
                    cx,
                ),
                Err(cause) => kchess_ui_app::notifications::error(
                    Some(text::database::COULD_NOT_OPEN_THE_GAME.as_str()),
                    loading::failure("database", &cause),
                    window,
                    cx,
                ),
            })
            .ok();
        }));
    }

    fn about(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(database) = self.database.clone() {
            report::open(cx.entity().downgrade(), database, name, window, cx);
        }
    }

    pub(super) fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(info) = self.shown_database(cx).cloned() {
            manage::ask_rename(info, window, cx);
        }
    }

    pub(super) fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(info) = self.shown_database(cx).cloned() {
            manage::ask_delete(info, window, cx);
        }
    }
}

#[derive(Clone)]
pub(super) struct GamesMenu {
    chosen: Chosen,
    count: u64,
    game: Option<GameDbRow>,
    file_name: String,
    busy: bool,
    editable: bool,
    page: WeakEntity<DatabasePage>,
}

impl GamesMenu {
    fn game_items(&self, menu: PopupMenu) -> PopupMenu {
        let players: Vec<String> = self
            .game
            .iter()
            .flat_map(|game| [game.white.clone(), game.black.clone()])
            .filter(|name| !name.is_empty() && name != "?")
            .collect();
        let menu = players.into_iter().fold(menu, |menu, name| {
            let page = self.page.clone();
            menu.item(
                PopupMenuItem::new(text::database::about(&name))
                    .icon(icon("user"))
                    .on_click(move |_, window, cx| {
                        let name = name.clone();
                        page.update(cx, |page, cx| page.about(name, window, cx))
                            .ok();
                    }),
            )
        });
        let event = self
            .game
            .as_ref()
            .and_then(|game| Some((game.id, game.event.clone()?)))
            .filter(|(_, event)| !event.is_empty() && event != "?");
        let menu = match event {
            Some((game, event)) => {
                let page = self.page.clone();
                menu.item(
                    PopupMenuItem::new(text::database::EVENT_TABLE)
                        .icon(icon("trophy"))
                        .on_click(move |_, window, cx| {
                            let event = event.clone();
                            page.update(cx, |page, cx| page.event_table(game, event, window, cx))
                                .ok();
                        }),
                )
            }
            None => menu,
        };
        let menu = match self.game.clone().filter(|game| game.plies > 0) {
            Some(game) => {
                let page = self.page.clone();
                menu.item(
                    PopupMenuItem::new(text::database::GUESS_THE_MOVE)
                        .icon(icon("target"))
                        .on_click(move |_, window, cx| {
                            page.update(cx, |page, cx| page.guess(&game, window, cx))
                                .ok();
                        }),
                )
            }
            None => menu,
        };
        if self.game.is_some() {
            menu.separator()
        } else {
            menu
        }
    }

    pub(super) fn build(&self, menu: PopupMenu) -> PopupMenu {
        let (copy, export, merge, delete) =
            (self.clone(), self.clone(), self.clone(), self.clone());
        let menu = self.game_items(menu);
        menu.when(!self.busy, |menu| {
            menu.item(
                PopupMenuItem::new(text::database::COPY_TO_DATABASE)
                    .icon(icon("copy"))
                    .on_click(move |_, window, cx| {
                        copy.page
                            .update(cx, |page, cx| {
                                page.copy_games(copy.chosen.clone(), copy.count, window, cx)
                            })
                            .ok();
                    }),
            )
        })
        .item(
            PopupMenuItem::new(text::database::SAVE_AS_PGN)
                .icon(icon("download"))
                .on_click(move |_, window, cx| {
                    export
                        .page
                        .update(cx, |page, cx| {
                            page.export(export.chosen.clone(), export.file_name.clone(), window, cx)
                        })
                        .ok();
                }),
        )
        .when(self.game.is_none(), |menu| {
            menu.item(
                PopupMenuItem::new(text::database::MERGE_INTO_A_STUDY)
                    .icon(icon("book-plus"))
                    .on_click(move |_, window, cx| {
                        merge
                            .page
                            .update(cx, |page, cx| {
                                page.merge_games(merge.chosen.clone(), window, cx)
                            })
                            .ok();
                    }),
            )
        })
        .when(!self.busy && self.editable, |menu| {
            menu.separator().item(
                PopupMenuItem::new(if self.game.is_some() {
                    text::database::DELETE_GAME
                } else {
                    text::database::DELETE_THESE_GAMES
                })
                .icon(icon("trash-2"))
                .on_click(move |_, window, cx| {
                    delete
                        .page
                        .update(cx, |page, cx| {
                            page.ask_delete_games(
                                delete.chosen.clone(),
                                delete.count,
                                delete.game.as_ref(),
                                window,
                                cx,
                            )
                        })
                        .ok();
                }),
            )
        })
    }
}
