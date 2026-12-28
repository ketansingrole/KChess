mod dialogs;

use super::*;
pub(super) use dialogs::{EventDialog, RoundDialog};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::input::{Textarea, TextareaState};
use kchess_contracts::check::Username;
use kchess_contracts::types::{
    BroadcastForm, BroadcastFormFields, BroadcastInfo, BroadcastPage, BroadcastRoundForm,
    BroadcastRoundFormFields, BroadcastRoundRef, BroadcastScope, BroadcastSource,
    BroadcastSourceKind, BroadcastVisibility, MyBroadcastRound, Reply,
};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui_data::game_db::GameDbHandle;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum Filter {
    #[default]
    Top,
    Official,
    Mine,
}

pub(super) const ALL_ROUNDS: &str = "all-live-rounds";

#[derive(Default)]
pub(super) struct Directory {
    pub(super) filter: Filter,
    official: Option<Vec<BroadcastSummary>>,
    mine: Option<BroadcastPage>,
    my_rounds: Vec<MyBroadcastRound>,
    reads: Loading,
    owned: HashSet<String>,
    owner: Option<String>,
    pub(super) creator: Option<(String, BroadcastPage)>,
}

fn round_card(round: &MyBroadcastRound) -> BroadcastSummary {
    BroadcastSummary {
        players: None,
        tour_id: round.tour_id.clone(),
        tour_name: round.tour_name.clone(),
        description: None,
        image: None,
        round_id: Some(round.round_id.clone()),
        round_name: Some(round.round_name.clone()),
        ongoing: round.ongoing,
        starts_at: round.starts_at,
        section: if round.ongoing {
            BroadcastSection::Active
        } else if round.finished {
            BroadcastSection::Past
        } else {
            BroadcastSection::Upcoming
        },
    }
}

impl Directory {
    pub(super) fn mine(&self) -> Vec<BroadcastSummary> {
        let mut list: Vec<BroadcastSummary> = self
            .mine
            .as_ref()
            .map(|page| page.items.clone())
            .unwrap_or_default();
        let first_page = self.mine.as_ref().is_none_or(|page| page.page <= 1);
        if first_page {
            for round in &self.my_rounds {
                if !list.iter().any(|item| item.tour_id == round.tour_id) {
                    list.push(round_card(round));
                }
            }
        }
        list
    }

    pub(super) fn official(&self) -> Option<&Vec<BroadcastSummary>> {
        self.official.as_ref()
    }

    pub(super) fn busy(&self) -> bool {
        self.reads.busy()
    }

    pub(super) fn unanswered(&self) -> bool {
        let shows_a_list = match self.filter {
            Filter::Top => true,
            Filter::Official => self.official.is_some(),
            Filter::Mine => self.mine.is_some(),
        };
        self.reads.unanswered() && !shows_a_list
    }

    pub(super) fn error(&self) -> Option<SharedString> {
        self.reads.error()
    }

    pub(super) fn owns(&self, tour: &str, cx: &App) -> bool {
        self.owner.is_some()
            && self.owner == kchess_ui_app::accounts::active(cx)
            && self.owned.contains(tour)
    }

    fn owned_out_of_date(&self, cx: &App) -> bool {
        self.owner != kchess_ui_app::accounts::active(cx)
    }
}

impl WatchPage {
    pub(super) fn choose_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.broadcasts.directory.filter = filter;
        match filter {
            Filter::Top => {
                self.broadcasts.directory.reads.stop();
                self.broadcasts.load(cx);
            }
            Filter::Official => {
                let call = cx.global::<AppCore>().lookup(calls::OfficialBroadcasts {});
                self.broadcasts.directory.reads.load(
                    cx,
                    "watch",
                    |this: &mut WatchPage| &mut this.broadcasts.directory.reads,
                    call,
                    |this, answer, _| {
                        if let Ok(list) = answer {
                            this.broadcasts.directory.official = Some(list);
                        }
                    },
                );
            }
            Filter::Mine => self.load_mine(1, cx),
        }
        cx.notify();
    }

    pub(super) fn load_mine(&mut self, page: u32, cx: &mut Context<Self>) {
        let Some(account) = kchess_ui_app::accounts::active(cx) else {
            return;
        };
        let core = cx.global::<AppCore>().clone();
        let own = core.lookup(calls::build(|| {
            Ok(calls::UserBroadcasts {
                username: Username::new(account.clone())?,
                page: Some(kchess_contracts::check::Bounded::new(u64::from(page))?),
            })
        }));
        let rounds = core.request(calls::build(|| {
            Ok(calls::MyBroadcastRounds {
                account: Username::new(account.clone())?,
            })
        }));
        let call = async move { own.await.map(|own| (own, rounds)) };
        self.broadcasts.directory.reads.load(
            cx,
            "watch",
            |this: &mut WatchPage| &mut this.broadcasts.directory.reads,
            call,
            move |this, answer, cx| {
                let Ok((own, rounds)) = answer else {
                    return;
                };
                let directory = &mut this.broadcasts.directory;
                if directory.owner.as_deref() != Some(account.as_str()) {
                    directory.owned.clear();
                }
                directory.owner = Some(account.clone());
                directory
                    .owned
                    .extend(own.items.iter().map(|item| item.tour_id.clone()));
                directory.mine = Some(own);
                this.adopt_my_rounds(rounds, cx);
            },
        );
    }

    pub(crate) fn signed_in(&mut self, cx: &mut Context<Self>) {
        let directory = &self.broadcasts.directory;
        if directory.reads.needs_reconnect() {
            let page = directory.mine.as_ref().map_or(1, |mine| mine.page);
            self.load_mine(page, cx);
        }
    }

    fn adopt_my_rounds(
        &mut self,
        rounds: impl std::future::Future<
            Output = Result<Reply<Vec<MyBroadcastRound>>, kchess_contracts::CoreError>,
        > + 'static,
        cx: &mut Context<Self>,
    ) {
        let turn = self.broadcasts.directory.reads.current();
        cx.spawn(async move |this, cx| {
            let answer = rounds.await;
            this.update(cx, |this, cx| {
                let directory = &mut this.broadcasts.directory;
                if !directory.reads.is_current(turn) {
                    return;
                }
                match answer {
                    Ok(Reply::Done(rounds)) => {
                        directory.owned.extend(
                            rounds
                                .iter()
                                .filter(|round| round.writeable)
                                .map(|round| round.tour_id.clone()),
                        );
                        directory.my_rounds = rounds;
                    }
                    Ok(Reply::NeedsReconnect) => directory.reads.show_reconnect(),
                    Err(cause) => directory
                        .reads
                        .show_error(kchess_ui_app::loading::failed("watch", &cause)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn check_owner(&mut self, cx: &mut Context<Self>) {
        if self.broadcasts.directory.owned_out_of_date(cx) && !self.broadcasts.directory.busy() {
            self.load_mine(1, cx);
        }
    }

    pub(super) fn filter_pills(&self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let mut filters = vec![Filter::Top, Filter::Official];
        if kchess_ui_app::accounts::active(cx).is_some() {
            filters.push(Filter::Mine);
        }
        let selected = filters
            .iter()
            .position(|filter| *filter == self.broadcasts.directory.filter)
            .unwrap_or(0);
        let pills = filters
            .iter()
            .map(|filter| {
                widgets::Pill::labelled(match filter {
                    Filter::Top => text::watch::TOP,
                    Filter::Official => text::watch::OFFICIAL,
                    Filter::Mine => text::watch::MINE,
                })
            })
            .collect();
        let page = cx.entity().downgrade();
        widgets::header_pills(
            "broadcast-filter",
            pills,
            selected,
            move |index, _, cx| {
                let filter = filters[index];
                page.update(cx, |this, cx| this.choose_filter(filter, cx))
                    .ok();
            },
            palette,
        )
        .into_any_element()
    }

    pub(super) fn mine_notice(
        &self,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let directory = &self.broadcasts.directory;
        if directory.reads.needs_reconnect() {
            let account = kchess_ui_app::accounts::active(cx).unwrap_or_default();
            return Some(
                widgets::reconnect_banner(
                    "broadcast-mine-reconnect",
                    text::watch::connect_again_to_allow_running_broadcasts(&account),
                    false,
                )
                .into_any_element(),
            );
        }
        (directory.mine.is_some() && directory.mine().is_empty()).then(|| {
            widgets::empty_state(
                icon("radio"),
                text::watch::NO_BROADCASTS_YET,
                text::watch::A_BROADCAST_RELAYS_THE_GAMES_OF,
                palette,
            )
            .child(self.new_broadcast_button(cx))
            .into_any_element()
        })
    }

    pub(super) fn creator_pager(&self, mine: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let directory = &self.broadcasts.directory;
        let page = if mine {
            directory.mine.as_ref()?
        } else {
            &directory.creator.as_ref()?.1
        };
        (page.pages > 1).then(|| {
            widgets::pager(
                if mine {
                    "broadcast-mine-pages"
                } else {
                    "broadcast-creator-pages"
                },
                page.page.saturating_sub(1) as usize,
                page.pages as usize,
                cx.listener(move |this, page: &usize, _, cx| {
                    let page = *page as u32 + 1;
                    if mine {
                        this.load_mine(page, cx);
                    } else {
                        this.search_page(page, cx);
                    }
                }),
            )
            .into_any_element()
        })
    }

    pub(super) fn new_broadcast_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("broadcast-new")
            .small()
            .outline()
            .icon(icon("plus"))
            .label(text::watch::NEW_BROADCAST)
            .on_click(cx.listener(|this, _, window, cx| this.edit_event(false, window, cx)))
    }

    pub(super) fn tour_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tour = self.broadcasts.tour.as_ref()?;
        let owner = self.broadcasts.directory.owns(&tour.id, cx);
        let round = Some(self.broadcasts.round.clone())
            .filter(|round| !round.is_empty() && round != ALL_ROUNDS);
        let page = cx.entity().downgrade();
        Some(
            Button::new("broadcast-menu")
                .ghost()
                .small()
                .size(kchess_ui::widgets::ICON_TARGET)
                .icon(icon("ellipsis"))
                .accessibility_label(text::watch::BROADCAST)
                .dropdown_menu(move |menu, _, _| {
                    let act = |action: fn(&mut WatchPage, &mut Window, &mut Context<WatchPage>)| {
                        let page = page.clone();
                        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                            page.update(cx, |this, cx| action(this, window, cx)).ok();
                        }
                    };
                    let mut menu = menu;
                    if round.is_some() {
                        menu = menu.item(PopupMenuItem::new(text::watch::DOWNLOAD_ROUND).on_click(
                            act(|this, window, cx| {
                                this.download(BroadcastScope::Round, window, cx)
                            }),
                        ));
                    }
                    menu = menu.item(PopupMenuItem::new(text::watch::DOWNLOAD_EVENT).on_click(
                        act(|this, window, cx| this.download(BroadcastScope::Tour, window, cx)),
                    ));
                    if owner {
                        menu = menu
                            .separator()
                            .item(PopupMenuItem::new(text::watch::EDIT_EVENT).on_click(act(
                                |this, window, cx| this.edit_event(true, window, cx),
                            )))
                            .item(PopupMenuItem::new(text::watch::ADD_ROUND).on_click(act(
                                |this, window, cx| this.edit_round(false, window, cx),
                            )));
                        if round.is_some() {
                            menu = menu
                                .item(PopupMenuItem::new(text::watch::EDIT_ROUND).on_click(act(
                                    |this, window, cx| this.edit_round(true, window, cx),
                                )))
                                .item(
                                    PopupMenuItem::new(text::watch::SEND_GAMES).on_click(act(
                                        |this, window, cx| this.send_games(window, cx),
                                    )),
                                )
                                .item(PopupMenuItem::new(text::watch::RESET_ROUND).on_click(act(
                                    |this, window, cx| this.reset_round(window, cx),
                                )));
                        }
                    }
                    menu
                })
                .into_any_element(),
        )
    }

    fn download(&mut self, scope: BroadcastScope, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tour) = self.broadcasts.tour.as_ref() else {
            return;
        };
        let (id, name) = match scope {
            BroadcastScope::Round => {
                let round = self.broadcasts.round.clone();
                let name = tour.rounds.iter().find(|r| r.id == round).map_or_else(
                    || tour.name.clone(),
                    |r| format!("{} {}", tour.name, r.name),
                );
                (round, name)
            }
            BroadcastScope::Tour => (tour.id.clone(), tour.name.clone()),
        };
        let ask = kchess_ui_data::database_target::Ask {
            title: text::watch::DOWNLOAD_GAMES.as_str(),
            choices: kchess_ui_data::database_target::targets(
                cx.global::<GameDbHandle>().0.read(cx).databases(cx),
                None,
            ),
            kind: text::PAGE_DATABASE_SHORT.as_str(),
            first: None,
            name,
            confirm: text::watch::DOWNLOAD.to_string(),
            glyph: "download",
        };
        kchess_ui_data::database_target::open(ask, window, cx, move |into, name, _, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            db.update(cx, |db, cx| {
                db.install_broadcast(scope, id.clone(), into.clone(), name.clone(), cx)
            });
        });
    }

    fn edit_event(&mut self, editing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = kchess_ui_app::accounts::active(cx) else {
            return;
        };
        let tour = if editing {
            let Some(tour) = self.broadcasts.tour.clone() else {
                return;
            };
            Some(tour)
        } else {
            None
        };
        let page = cx.entity().downgrade();
        let title = if editing {
            text::watch::EDIT_EVENT
        } else {
            text::watch::NEW_BROADCAST
        };
        let dialog = cx.new(|cx| EventDialog::new(page, account, tour, window, cx));
        widgets::open_dialog(window, cx, move |dialog_box, _, _| {
            dialog_box
                .title(title)
                .w(DialogSize::Medium)
                .child(dialog.clone())
        });
    }

    fn edit_round(&mut self, editing: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(account), Some(tour)) = (
            kchess_ui_app::accounts::active(cx),
            self.broadcasts.tour.as_ref(),
        ) else {
            return;
        };
        let round = if editing {
            let round = self.broadcasts.round.clone();
            let Some(round) = tour.rounds.iter().find(|r| r.id == round).cloned() else {
                return;
            };
            Some(round)
        } else {
            None
        };
        let page = cx.entity().downgrade();
        let tour = tour.id.clone();
        let title = if editing {
            text::watch::EDIT_ROUND
        } else {
            text::watch::ADD_ROUND
        };
        let dialog = cx.new(|cx| RoundDialog::new(page, account, tour, round, window, cx));
        widgets::open_dialog(window, cx, move |dialog_box, _, _| {
            dialog_box
                .title(title)
                .w(DialogSize::Small)
                .child(dialog.clone())
        });
    }

    fn send_games(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = kchess_ui_app::accounts::active(cx) else {
            return;
        };
        let round = self.broadcasts.round.clone();
        kchess_ui_board::broadcast_push::open(account, Some(round), None, window, cx);
    }

    fn reset_round(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(account), Some(tour)) = (
            kchess_ui_app::accounts::active(cx),
            self.broadcasts.tour.as_ref(),
        ) else {
            return;
        };
        let round = self.broadcasts.round.clone();
        let name = tour
            .rounds
            .iter()
            .find(|r| r.id == round)
            .map_or_else(String::new, |r| r.name.clone());
        let tour = tour.id.clone();
        let page = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::watch::RESET_ROUND_2,
            text::watch::every_game_of_is_removed_from(&name),
            text::watch::RESET,
            move |window, cx| {
                let reset = cx.global::<AppCore>().request(calls::build(|| {
                    Ok(calls::ResetBroadcastRound {
                        account: Username::new(account.clone())?,
                        round_id: LichessId::new(round.clone())?,
                    })
                }));
                let (page, tour, round) = (page.clone(), tour.clone(), round.clone());
                let account = account.clone();
                window
                    .spawn(cx, async move |cx| {
                        let answer = reset.await;
                        cx.update(|window, cx| match answer {
                            Ok(Reply::Done(_)) => {
                                window.push_notice(text::watch::ROUND_RESET, cx);
                                page.update(cx, |this, cx| {
                                    this.open_tour_at(tour, Some(round), String::new(), window, cx)
                                })
                                .ok();
                            }
                            Ok(Reply::NeedsReconnect) => kchess_ui_app::notifications::error(
                                Some(text::watch::LICHESS_NEEDS_A_NEW_PERMISSION.as_str()),
                                text::watch::connect_again_to_allow_running_broadcasts(&account),
                                window,
                                cx,
                            ),
                            Err(cause) => kchess_ui_app::notifications::error(
                                Some(text::watch::COULD_NOT_RESET_THE_ROUND.as_str()),
                                kchess_ui_app::loading::failure("watch", &cause),
                                window,
                                cx,
                            ),
                        })
                        .ok();
                    })
                    .detach();
            },
        );
    }

    fn adopt_tour(
        &mut self,
        tour: String,
        round: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.broadcasts.directory.owned.insert(tour.clone());
        if self.broadcasts.directory.owner.is_none() {
            self.broadcasts.directory.owner = kchess_ui_app::accounts::active(cx);
        }
        self.open_tour_at(tour, round, String::new(), window, cx);
    }
}

const KEEP_SOURCE: &str = "keep";
