use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::Username;
use kchess_contracts::types::{PlayedTournament, TournamentSummary, TournamentSystem};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui_nav::link::Link;

use super::PlayersPage;
use kchess_ui::theme::Palette;
use kchess_ui_app::core::AppCore;
use kchess_ui_board::widgets::{self, Pill};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum EventsTab {
    #[default]
    Played,
    Organised,
}

#[derive(Default)]
pub(super) struct PlayerEvents {
    pub tab: EventsTab,
    pub played: Option<Result<Vec<PlayedTournament>, ()>>,
    pub organised: Option<Result<Vec<TournamentSummary>, ()>>,
}

impl PlayersPage {
    pub(super) fn load_events(&mut self, cx: &mut Context<Self>) {
        let Some(username) = self.username() else {
            return;
        };
        let epoch = self.profile_loading.current();
        self.events.played = None;
        self.events.organised = None;
        let core = cx.global::<AppCore>().clone();
        let played = core.lookup(calls::build(|| {
            Ok(calls::PlayedTournaments {
                username: Username::new(username.clone())?,
            })
        }));
        let organised = core.lookup(calls::build(|| {
            Ok(calls::CreatedTournaments {
                username: Username::new(username)?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let played = played.await;
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                this.events.played = Some(played.map_err(|cause| {
                    kchess_ui_app::loading::failure("players", &cause);
                }));
                cx.notify();
            })
            .ok();
            let organised = organised.await;
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                this.events.organised = Some(organised.map_err(|cause| {
                    kchess_ui_app::loading::failure("players", &cause);
                }));
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    fn event_rows(&self, tab: EventsTab, palette: &Palette) -> Option<Result<Vec<AnyElement>, ()>> {
        let open = |id: &str| {
            let id = id.to_string();
            move |window: &mut Window, cx: &mut App| {
                kchess_ui_nav::link::follow(
                    Link::Tournament {
                        system: TournamentSystem::Arena,
                        id: id.clone(),
                    },
                    window,
                    cx,
                )
            }
        };
        match tab {
            EventsTab::Played => self.events.played.as_ref().map(|played| {
                played.as_ref().map_err(|_| ()).map(|played| {
                    played
                        .iter()
                        .enumerate()
                        .map(|(index, entry)| {
                            let event = &entry.tournament;
                            let detail = format!(
                                "#{} · {}",
                                entry.rank.as_f64().unwrap_or_default(),
                                entry.score.as_f64().unwrap_or_default()
                            );
                            kchess_ui_data::event_rows::event_row(
                                ("players-played", index),
                                event,
                                Some(detail.into()),
                                open(&event.id),
                                palette,
                            )
                        })
                        .collect()
                })
            }),
            EventsTab::Organised => self.events.organised.as_ref().map(|organised| {
                organised.as_ref().map_err(|_| ()).map(|organised| {
                    organised
                        .iter()
                        .enumerate()
                        .map(|(index, event)| {
                            kchess_ui_data::event_rows::event_row(
                                ("players-organised", index),
                                event,
                                None,
                                open(&event.id),
                                palette,
                            )
                        })
                        .collect()
                })
            }),
        }
    }

    pub(super) fn events_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let page = cx.entity().downgrade();
        let tab = self.events.tab;
        let choose = move |index: usize, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| {
                page.events.tab = if index == 0 {
                    EventsTab::Played
                } else {
                    EventsTab::Organised
                };
                cx.notify();
            })
            .ok();
        };
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::PAGE_TOURNAMENTS, palette))
            .child(widgets::pills(
                "players-events-tab",
                vec![
                    Pill::labelled(text::players::PLAYED),
                    Pill::labelled(text::players::ORGANISED),
                ],
                usize::from(tab == EventsTab::Organised),
                choose,
                true,
                palette,
            ));
        let rows = self.event_rows(tab, palette);
        match rows {
            None => card.child(widgets::loading_rows(
                "players-events-loading",
                text::players::LOADING,
                3,
                palette,
            )),
            Some(Err(())) => card.child(widgets::retry_line(
                "players-events-retry",
                text::players::LICHESS_ISNT_SENDING_THIS_PLAYERS_TOURNAMENTS,
                palette.text_muted,
                cx.listener(|this, _, _, cx| this.load_events(cx)),
            )),
            Some(Ok(rows)) if rows.is_empty() => card.child(widgets::hint(
                if tab == EventsTab::Played {
                    text::players::NO_TOURNAMENTS_PLAYED_YET
                } else {
                    text::players::NO_TOURNAMENTS_ORGANISED_YET
                },
                palette,
            )),
            Some(Ok(rows)) => card.child(v_flex().children(rows)),
        }
    }
}
