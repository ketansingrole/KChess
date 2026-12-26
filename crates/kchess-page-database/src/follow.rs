use super::search::NAME_WAIT;
use super::{DatabasePage, store};
use crate::game_db::{GameDbEvent, GameDbHandle, follow_databases};
use crate::live_game::Refused;
use crate::widgets::Choice;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::*;
use kchess_contracts::types::{
    DatabaseInfo, GameDbSide, GameDbSort, GameDbStructure, GameDbTheme, Speed,
};
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use kchess_ui_data::player_search::SEARCH_WAIT;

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
                    this.theme = GameDbTheme::from_key(value);
                    this.reload(cx);
                }
            },
        ));
        subscriptions.extend(Self::subscribe_order(
            &self.sort_select,
            &self.size_select,
            cx,
        ));
        subscriptions.extend(Self::subscribe_inputs(self.filter_inputs(), cx));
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
                    this.side = GameDbSide::from_key(value).unwrap_or(GameDbSide::Either);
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
                    this.speed = Speed::from_key(value);
                    this.reload(cx);
                }
            }),
            cx.subscribe(
                structure,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        this.structure = GameDbStructure::from_key(value);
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
                    this.sort = GameDbSort::from_key(value).unwrap_or(GameDbSort::Newest);
                    let key = this.sort.as_str();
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
        inputs: [(&'static str, &Entity<InputState>); 11],
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        inputs
            .into_iter()
            .map(|(key, input)| {
                let wait = match key {
                    "player" | "event" => NAME_WAIT,
                    _ => SEARCH_WAIT,
                };
                cx.subscribe(input, move |this, _, event: &InputEvent, cx| {
                    if let InputEvent::Change = event {
                        this.typed(wait, cx);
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
        if !follow_databases(
            &self.database_select,
            &mut self.listed,
            &mut self.database,
            window,
            cx,
        ) {
            if self.edited(cx) != self.read_from {
                self.load(cx);
            }
            return;
        }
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
