use super::search::{sort_key, sort_of, speed_of, structure_of, theme_of};
use super::{DatabasePage, store};
use crate::game_db::{GameDbEvent, GameDbHandle};
use crate::live_game::Refused;
use crate::widgets::Choice;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;
use kchess_contracts::types::{DatabaseInfo, GameDbSide};
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;

impl DatabasePage {
    pub(super) fn subscribe(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let mut subscriptions = Self::subscribe_filters(
            &self.database_select,
            &self.side_select,
            &self.rating_select,
            &self.speed_select,
            &self.structure_select,
            cx,
        );
        subscriptions.push(cx.subscribe(
            &self.theme_select,
            |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.theme = theme_of(value);
                    this.reload(cx);
                }
            },
        ));
        subscriptions.extend(Self::subscribe_order(
            &self.sort_select,
            &self.size_select,
            cx,
        ));
        subscriptions.extend(Self::subscribe_inputs(
            [
                &self.player_input,
                &self.event_input,
                &self.from_input,
                &self.to_input,
                &self.min_moves_input,
                &self.max_moves_input,
                &self.material_input,
                &self.pieces_input,
                &self.manoeuvre_input,
                &self.annotator_input,
                &self.comment_input,
            ],
            cx,
        ));
        subscriptions.extend(Self::follow_databases(window, cx));
        subscriptions
    }

    fn subscribe_filters(
        database: &Entity<SelectState<Vec<Choice>>>,
        side: &Entity<SelectState<Vec<Choice>>>,
        rating: &Entity<SelectState<Vec<Choice>>>,
        speed: &Entity<SelectState<Vec<Choice>>>,
        structure: &Entity<SelectState<Vec<Choice>>>,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe(database, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.choose_database(value.to_string(), cx);
                }
            }),
            cx.subscribe(side, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.side = match value.as_ref() {
                        "white" => GameDbSide::White,
                        "black" => GameDbSide::Black,
                        _ => GameDbSide::Either,
                    };
                    this.reload(cx);
                }
            }),
            cx.subscribe(rating, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.min_elo = value.parse::<u32>().ok().filter(|elo| *elo > 0);
                    this.reload(cx);
                }
            }),
            cx.subscribe(speed, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.speed = speed_of(value);
                    this.reload(cx);
                }
            }),
            cx.subscribe(
                structure,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        this.structure = structure_of(value);
                        this.reload(cx);
                    }
                },
            ),
        ]
    }

    fn subscribe_order(
        sort: &Entity<SelectState<Vec<Choice>>>,
        size: &Entity<SelectState<Vec<Choice>>>,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.subscribe(sort, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.sort = sort_of(value);
                    let key = sort_key(this.sort);
                    store(cx, |kept| kept.sort = Some(key.to_string()));
                    this.reload(cx);
                }
            }),
            cx.subscribe(size, |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event
                    && let Ok(size) = value.parse::<usize>()
                {
                    this.page_size = size;
                    store(cx, |kept| kept.page_size = Some(size));
                    this.reload(cx);
                }
            }),
        ]
    }

    fn subscribe_inputs(
        inputs: [&Entity<InputState>; 11],
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        inputs
            .into_iter()
            .map(|input| {
                cx.subscribe(input, |this, _, event: &InputEvent, cx| {
                    if let InputEvent::Change = event {
                        this.typed(cx);
                    }
                })
            })
            .collect()
    }

    fn follow_databases(window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let mut subscriptions = vec![Refused::watch(cx, |this| &mut this.refused, Self::load)];
        let databases = cx.global::<GameDbHandle>().0.clone();
        subscriptions.push(cx.observe_in(&databases, window, |this, _, window, cx| {
            this.sync_databases(window, cx);
            cx.notify();
        }));
        subscriptions.push(cx.subscribe_in(
            &databases,
            window,
            |this, _, event: &GameDbEvent, window, cx| match event {
                GameDbEvent::PlayerInstalled { database, username } => {
                    this.show_database(database.clone(), username.clone(), window, cx)
                }
                GameDbEvent::LichessInstalled { database } => {
                    this.show_database(database.clone(), String::new(), window, cx)
                }
                GameDbEvent::Copied { database, added } => window.push_notice(
                    Notice::success(text::database::copied_to(
                        text::games_count(text::Count::of(*added as f64)),
                        &database.name,
                    )),
                    cx,
                ),
                GameDbEvent::TournamentDownloaded { .. }
                | GameDbEvent::BroadcastDownloaded { .. } => {}
                GameDbEvent::GamesDeleted { database, removed } if *removed > 0 => {
                    let database = database.clone();
                    window.push_notice(
                        Notice::new()
                            .title(text::database::deleted(text::games_count(text::Count::of(
                                *removed as f64,
                            ))))
                            .action(
                                "undo-delete-games",
                                text::database::UNDO.as_str(),
                                move |_, cx| {
                                    let db = cx.global::<GameDbHandle>().0.clone();
                                    db.update(cx, |db, cx| {
                                        db.restore_deleted(database.clone(), cx)
                                    });
                                },
                            ),
                        cx,
                    );
                }
                GameDbEvent::GamesDeleted { .. } => {}
                GameDbEvent::GamesRestored { added } => window.push_notice(
                    Notice::success(text::database::put_back(text::games_count(
                        text::Count::of(*added as f64),
                    ))),
                    cx,
                ),
                GameDbEvent::DuplicatesRemoved { removed } => window.push_notice(
                    Notice::success(text::database::removed(text::database::duplicates_count(
                        text::Count::of(*removed as f64),
                    ))),
                    cx,
                ),
            },
        ));
        subscriptions
    }

    pub(super) fn databases<'a>(&self, cx: &'a App) -> &'a [DatabaseInfo] {
        cx.global::<GameDbHandle>().0.read(cx).databases(cx)
    }

    pub(super) fn shown_database<'a>(&self, cx: &'a App) -> Option<&'a DatabaseInfo> {
        let id = self.database.as_deref()?;
        self.databases(cx).iter().find(|info| info.id == id)
    }

    pub(super) fn sync_databases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let listed: Vec<(String, String)> = self
            .databases(cx)
            .iter()
            .map(|info| (info.id.clone(), info.name.clone()))
            .collect();
        if listed == self.listed {
            if self.edited(cx) != self.read_from {
                self.load(cx);
            }
            return;
        }
        self.listed = listed.clone();
        let chosen = self
            .database
            .clone()
            .filter(|id| listed.iter().any(|(listed, _)| listed == id))
            .or_else(|| listed.first().map(|(id, _)| id.clone()));
        let items: Vec<Choice> = listed
            .iter()
            .map(|(id, name)| Choice::new(id.clone(), name.clone()))
            .collect();
        self.database_select.update(cx, |state, cx| {
            state.set_items(items, window, cx);
            if let Some(id) = &chosen {
                state.set_selected_value(&SharedString::from(id.clone()), window, cx);
            }
        });
        self.database = chosen;
        self.reload(cx);
    }

    fn choose_database(&mut self, id: String, cx: &mut Context<Self>) {
        if self.database.as_deref() == Some(id.as_str()) {
            return;
        }
        let kept = id.clone();
        store(cx, |prefs| prefs.database = Some(kept));
        self.database = Some(id);
        self.reload(cx);
    }
}
