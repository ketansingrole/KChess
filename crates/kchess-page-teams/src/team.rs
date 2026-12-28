use kchess_ui::dialog_size::DialogSize;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use std::collections::HashSet;
use std::future::Future;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::CoreError;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, OptionalAccount, TeamId, Username};
use kchess_contracts::types::{
    LichessTeam, Reply, TeamJoinRequest, TeamMember, TeamUpdatePage, TournamentSummary,
};
use kchess_ui::direction::h_flex;

use super::dialogs::{JoinDialog, MessageMembersDialog};
use super::{TeamsPage, members, update_row};
use crate::core::AppCore;
use crate::loading::Loading;
use crate::theme::Palette;
use crate::widgets::{self, KeyboardFocus as _, Look, Pressable as _};
use kchess_ui::icon;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::LoadAgain;

pub(super) const MEMBERS_PAGE: usize = 20;
const DESCRIPTION_SHOWN: usize = 1200;

#[derive(Default)]
pub(super) struct TeamView {
    pub(super) id: Option<String>,
    pub(super) team: Option<LichessTeam>,
    loading: Loading,
    events: Option<Vec<TournamentSummary>>,
    events_loading: Loading,
    members: Option<Vec<TeamMember>>,
    members_loading: Loading,
    pub(super) members_page: usize,
    updates: Option<TeamUpdatePage>,
    updates_loading: Loading,
    updates_page: usize,
    requests: Option<Vec<TeamJoinRequest>>,
    requests_loading: Loading,
    pending: HashSet<String>,
}

impl TeamView {
    pub(super) fn reset(&mut self, id: Option<String>) {
        self.id = id;
        self.team = None;
        self.events = None;
        self.members = None;
        self.members_page = 0;
        self.updates = None;
        self.updates_page = 0;
        self.requests = None;
        self.pending.clear();
        for loading in [
            &mut self.loading,
            &mut self.events_loading,
            &mut self.members_loading,
            &mut self.updates_loading,
            &mut self.requests_loading,
        ] {
            loading.stop();
        }
    }

    pub(super) fn unanswered(&self) -> Vec<LoadAgain<TeamsPage>> {
        if self.loading.unanswered() {
            return vec![|this, _, cx| {
                if let Some(id) = this.view.id.clone() {
                    this.load_team(&id, cx);
                }
            }];
        }
        let mut again: Vec<LoadAgain<TeamsPage>> = Vec::new();
        if self.requests_loading.unanswered() {
            again.push(|this, _, cx| this.load_member_parts(cx));
        } else if self.updates_loading.unanswered() {
            again.push(|this, _, cx| this.load_team_updates(this.view.updates_page, cx));
        }
        if self.events_loading.unanswered() {
            again.push(|this, _, cx| this.load_events(cx));
        }
        if self.members_loading.unanswered() {
            again.push(|this, _, cx| this.load_members(cx));
        }
        again
    }

    pub(super) fn needs_reconnect(&self) -> bool {
        self.loading.needs_reconnect()
            || self.requests_loading.needs_reconnect()
            || self.updates_loading.needs_reconnect()
    }
}

fn leads(team: &LichessTeam, account: Option<&str>) -> bool {
    account.is_some_and(|account| {
        team.leaders
            .iter()
            .any(|leader| leader.eq_ignore_ascii_case(account))
    })
}

fn shown_description(text: &str) -> String {
    match text.char_indices().nth(DESCRIPTION_SHOWN) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_string(),
    }
}

impl TeamsPage {
    pub(super) fn load_team(&mut self, id: &str, cx: &mut Context<Self>) {
        self.view.events_loading.stop();
        self.view.members_loading.stop();
        let team = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::Team {
                id: TeamId::new(id.to_string())?,
                account: OptionalAccount::new(
                    kchess_ui_app::accounts::active(cx).unwrap_or_default(),
                )?,
            })
        }));
        self.view.loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.loading,
            team,
            |this, answer, cx| {
                if let Ok(team) = answer {
                    this.view.team = Some(team);
                    this.load_member_parts(cx);
                }
                this.load_events(cx);
                this.load_members(cx);
            },
        );
    }

    fn load_events(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.view.id.clone() else {
            return;
        };
        let events = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TeamTournaments {
                id: TeamId::new(id)?,
            })
        }));
        self.view.events_loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.events_loading,
            events,
            |this, answer, _| this.view.events = answer.ok(),
        );
    }

    fn load_members(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.view.id.clone() else {
            return;
        };
        let members = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TeamMembers {
                id: TeamId::new(id)?,
                account: OptionalAccount::new(
                    kchess_ui_app::accounts::active(cx).unwrap_or_default(),
                )?,
            })
        }));
        self.view.members_loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.members_loading,
            members,
            |this, answer, _| {
                if let Ok(members) = answer {
                    this.view.members = Some(members);
                }
            },
        );
    }

    fn load_member_parts(&mut self, cx: &mut Context<Self>) {
        let (Some(team), Some(account)) =
            (self.view.team.clone(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        if team.joined == Some(true) {
            self.load_team_updates(self.view.updates_page, cx);
        } else {
            self.view.updates_loading.stop();
            self.view.updates = None;
        }
        if !leads(&team, Some(&account)) {
            self.view.requests_loading.stop();
            self.view.requests = None;
            return;
        }
        let requests = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TeamRequests {
                account: Username::new(account)?,
                id: TeamId::new(team.id)?,
            })
        }));
        self.view.requests_loading.load_reply(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.requests_loading,
            requests,
            |this, answer, _| match answer {
                Ok(Reply::Done(requests)) => this.view.requests = Some(requests),
                Ok(_) => {}
                Err(_) => this.view.requests = None,
            },
        );
    }

    fn load_team_updates(&mut self, page: usize, cx: &mut Context<Self>) {
        let (Some(id), Some(account)) = (self.view.id.clone(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        self.view.updates_page = page;
        let updates = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TeamUpdates {
                account: Username::new(account)?,
                team: Some(TeamId::new(id)?),
                page: Some(Bounded::new(page as u64 + 1)?),
            })
        }));
        self.view.updates_loading.load_reply(
            cx,
            "teams",
            |this: &mut Self| &mut this.view.updates_loading,
            updates,
            |this, answer, _| match answer {
                Ok(Reply::Done(updates)) => this.view.updates = Some(updates),
                Ok(_) => {}
                Err(_) => this.view.updates = None,
            },
        );
    }

    fn write<T: 'static>(
        &mut self,
        key: String,
        request: impl Future<Output = Result<Reply<T>, CoreError>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(id) = self.view.id.clone() else {
            return;
        };
        if !self.view.pending.insert(key.clone()) {
            return;
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            this.update_in(cx, |this, window, cx| {
                let current = this.view.id.as_deref() == Some(id.as_str());
                if current {
                    this.view.pending.remove(&key);
                }
                if current && crate::loading::needs_reconnect(&answer) {
                    this.view.loading.show_reconnect();
                }
                match answer {
                    Ok(Reply::Done(value)) if current => done(this, value, window, cx),
                    Ok(_) => {}
                    Err(cause) => {
                        let message = crate::loading::failure("teams", &cause);
                        kchess_ui_app::notifications::error(None, message, window, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(team), Some(account)) =
            (self.view.team.clone(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        if !team.open {
            self.open_join(team, account, None, window, cx);
            return;
        }
        let join = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::JoinTeam {
                account: Username::new(account.clone())?,
                id: TeamId::new(team.id.clone())?,
                message: None,
                password: None,
            })
        }));
        let id = team.id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = join.await;
            this.update_in(cx, |this, window, cx| {
                if this.view.id.as_deref() != Some(id.as_str()) {
                    return;
                }
                this.view.pending.remove("join");
                if crate::loading::needs_reconnect(&answer) {
                    this.view.loading.show_reconnect();
                }
                match answer {
                    Ok(Reply::Done(_)) => this.joined(false, window, cx),
                    Ok(_) => {}
                    Err(cause) => {
                        let error = crate::loading::failed("teams", &cause);
                        this.open_join(team, account, Some(error), window, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        self.view.pending.insert("join".into());
        cx.notify();
    }

    fn open_join(
        &mut self,
        team: LichessTeam,
        account: String,
        error: Option<kchess_contracts::said::Said>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = cx.entity().downgrade();
        let name = team.name.clone();
        let dialog = cx.new(|cx| JoinDialog::new(page, account, team, error, window, cx));
        crate::widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title(text::teams::join_3(&name))
                .w(DialogSize::Small)
                .child(dialog.clone())
        });
    }

    pub(super) fn joined(&mut self, requested: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(team) = &mut self.view.team else {
            return;
        };
        let note = if requested {
            team.requested = Some(true);
            text::teams::request_sent_to(&team.name)
        } else {
            team.joined = Some(true);
            text::teams::you_joined(&team.name)
        };
        window.push_notice(note, cx);
        if let Some(id) = self.view.id.clone() {
            self.load_team(&id, cx);
        }
        cx.notify();
    }

    fn ask_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(team), Some(account)) =
            (self.view.team.clone(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let page = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::teams::leave(&team.name),
            text::teams::leaves_the_team_on_lichess(&account),
            text::teams::LEAVE_2,
            move |window, cx| {
                page.update(cx, |page, cx| page.leave(window, cx)).ok();
            },
        );
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(account)) = (self.view.id.clone(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let leave = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::LeaveTeam {
                account: Username::new(account)?,
                id: TeamId::new(id.clone())?,
            })
        }));
        self.write(
            "leave".into(),
            leave,
            window,
            cx,
            move |this, _, window, cx| {
                if let Some(team) = &mut this.view.team {
                    team.joined = Some(false);
                    window.push_notice(text::teams::you_left(&team.name), cx);
                }
                this.load_team(&id, cx);
            },
        );
    }

    fn answer_request(
        &mut self,
        name: String,
        accept: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(id), Some(account)) = (self.view.id.clone(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let answer = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::AnswerTeamRequest {
                account: Username::new(account)?,
                id: TeamId::new(id)?,
                username: Username::new(name.clone())?,
                accept,
            })
        }));
        let key = format!("request:{}", name.to_lowercase());
        self.write(key, answer, window, cx, move |this, _, _, cx| {
            if let Some(requests) = &mut this.view.requests {
                requests.retain(|request| !request.name.eq_ignore_ascii_case(&name));
            }
            if accept {
                this.load_members(cx);
            }
        });
    }

    fn ask_kick(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(team) = self.view.team.clone() else {
            return;
        };
        let page = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::teams::remove(&name),
            text::teams::leaves_on_lichess(&name, &team.name),
            text::teams::REMOVE_2,
            move |window, cx| {
                let name = name.clone();
                page.update(cx, |page, cx| page.kick(name, window, cx)).ok();
            },
        );
    }

    fn kick(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(account)) = (self.view.id.clone(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let kick = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::KickTeamMember {
                account: Username::new(account)?,
                id: TeamId::new(id)?,
                username: Username::new(name.clone())?,
            })
        }));
        let key = format!("kick:{}", name.to_lowercase());
        self.write(key, kick, window, cx, move |this, _, _, _| {
            if let Some(members) = &mut this.view.members {
                members.retain(|member| !member.name.eq_ignore_ascii_case(&name));
            }
            if let Some(team) = &mut this.view.team {
                team.nb_members = team.nb_members.saturating_sub(1);
            }
        });
    }

    fn open_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(team), Some(account)) =
            (self.view.team.clone(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let dialog = cx.new(|cx| MessageMembersDialog::new(account, team, window, cx));
        let field = dialog.read(cx).text.clone();
        crate::widgets::open_dialog(window, cx, move |modal, _, _| {
            modal
                .title(text::teams::MESSAGE_MEMBERS)
                .w(DialogSize::Small)
                .child(dialog.clone())
        });
        window.defer(cx, move |window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx));
        });
    }

    pub(super) fn team_view(&mut self, cx: &mut Context<Self>, palette: &Palette) -> AnyElement {
        let account = kchess_ui_app::accounts::active(cx);
        let reconnect = self.view.needs_reconnect().then(|| {
            crate::widgets::reconnect_banner(
                "teams-reconnect",
                text::teams::connect_again_to_allow_taking_part(
                    account.as_deref().unwrap_or_default(),
                ),
                false,
            )
        });
        let Some(team) = self.view.team.clone() else {
            let body = match self.view.loading.error() {
                Some(error) => widgets::card(palette)
                    .child(widgets::retry_line(
                        "teams-team-retry",
                        error.clone(),
                        palette.error,
                        cx.listener(|this, _, _, cx| {
                            if let Some(id) = this.view.id.clone() {
                                this.load_team(&id, cx);
                            }
                        }),
                    ))
                    .into_any_element(),
                None => widgets::card(palette)
                    .child(widgets::loading_rows(
                        "teams-team-loading",
                        text::teams::LOADING,
                        4,
                        palette,
                    ))
                    .into_any_element(),
            };
            return body;
        };
        let leader = leads(&team, account.as_deref());
        v_flex()
            .gap(space::L)
            .children(reconnect)
            .child(self.header_card(&team, account.as_deref(), leader, cx, palette))
            .when(leader, |view| view.child(self.requests_card(cx, palette)))
            .when(team.joined == Some(true), |view| {
                view.child(self.team_updates_card(cx, palette))
            })
            .child(self.events_card(cx, palette))
            .child(self.members_card(account.as_deref(), leader, cx, palette))
            .into_any_element()
    }

    fn header_card(
        &self,
        team: &LichessTeam,
        account: Option<&str>,
        leader: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let mut facts = vec![members(team.nb_members)];
        if !team.leaders.is_empty() {
            let names: Vec<String> = team.leaders.iter().map(|name| format!("@{name}")).collect();
            facts.push(text::teams::led_by(names.join(", ")));
        }
        let mut actions = Vec::new();
        if account.is_some() {
            if team.joined == Some(true) {
                actions.push(
                    Button::new("teams-leave")
                        .outline()
                        .icon(icon("log-out"))
                        .label(text::teams::LEAVE_2)
                        .loading(self.view.pending.contains("leave"))
                        .on_click(cx.listener(|this, _, window, cx| this.ask_leave(window, cx)))
                        .into_any_element(),
                );
            } else if team.requested == Some(true) {
                actions.push(
                    div()
                        .id("teams-requested")
                        .test_support()
                        .aria_label(text::teams::REQUEST_SENT)
                        .child(widgets::badge(
                            text::teams::REQUEST_SENT,
                            Look::Primary,
                            palette,
                        ))
                        .into_any_element(),
                );
            } else {
                actions.push(
                    Button::new("teams-join")
                        .primary()
                        .icon(icon("log-in"))
                        .label(text::teams::JOIN)
                        .loading(self.view.pending.contains("join"))
                        .disabled(self.view.pending.contains("join"))
                        .on_click(cx.listener(|this, _, window, cx| this.join(window, cx)))
                        .into_any_element(),
                );
            }
        }
        if leader {
            actions.push(
                Button::new("teams-message")
                    .outline()
                    .icon(icon("send"))
                    .label(text::teams::MESSAGE_MEMBERS)
                    .on_click(cx.listener(|this, _, window, cx| this.open_message(window, cx)))
                    .into_any_element(),
            );
        }
        widgets::card(palette)
            .gap(space::S)
            .child(
                div()
                    .text_heading()
                    .text_color(palette.highlighted)
                    .child(team.name.clone()),
            )
            .child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(facts.join(" · ")),
            )
            .children(team.description.as_deref().map(|text| {
                div()
                    .text_size(font::BODY)
                    .line_height(relative(1.5))
                    .child(shown_description(text))
            }))
            .when(!actions.is_empty(), |card| {
                card.child(
                    h_flex()
                        .flex_wrap()
                        .gap(space::S)
                        .pt(space::XS)
                        .children(actions),
                )
            })
    }

    fn requests_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::teams::JOIN_REQUESTS, palette));
        widgets::loaded_list(
            card,
            (
                self.view.requests.as_ref(),
                self.view.requests_loading.error(),
            ),
            (
                "teams-requests-retry",
                cx.listener(|this, _, _, cx| this.load_member_parts(cx)),
            ),
            self.view.requests_loading.busy().then(|| {
                widgets::loading_rows("teams-requests-loading", text::teams::LOADING, 2, palette)
            }),
            (text::teams::NO_REQUESTS.as_str(), |requests| {
                requests.is_empty()
            }),
            |card, requests| {
                card.child(
                    v_flex().gap(space::XS).children(
                        requests
                            .iter()
                            .enumerate()
                            .map(|(index, request)| self.request_row(index, request, cx, palette)),
                    ),
                )
            },
            palette,
        )
    }

    fn request_row(
        &self,
        index: usize,
        request: &TeamJoinRequest,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let name = request.name.clone();
        let waiting = self
            .view
            .pending
            .contains(&format!("request:{}", name.to_lowercase()));
        let (accept, decline) = (name.clone(), name.clone());
        v_flex()
            .gap(space::XXS)
            .py(space::S_NUDGE)
            .child(
                h_flex()
                    .gap(space::S)
                    .child(player_link(("teams-request-name", index), &name, palette))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(font::SMALL)
                            .text_color(palette.text_muted)
                            .truncate()
                            .child(widgets::time_since(request.date as f64)),
                    )
                    .child(
                        Button::new(("teams-accept", index))
                            .small()
                            .primary()
                            .icon(icon("check"))
                            .label(text::teams::ACCEPT)
                            .disabled(waiting)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.answer_request(accept.clone(), true, window, cx)
                            })),
                    )
                    .child(
                        Button::new(("teams-decline", index))
                            .small()
                            .ghost()
                            .icon(icon("x"))
                            .label(text::teams::DECLINE)
                            .disabled(waiting)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.answer_request(decline.clone(), false, window, cx)
                            })),
                    ),
            )
            .children(request.message.clone().map(|message| {
                div()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(message)
            }))
            .into_any_element()
    }

    fn team_updates_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::teams::MESSAGES_HEADING, palette));
        widgets::loaded_list(
            card,
            (
                self.view.updates.as_ref(),
                self.view.updates_loading.error(),
            ),
            (
                "teams-team-updates-retry",
                cx.listener(|this, _, _, cx| this.load_team_updates(this.view.updates_page, cx)),
            ),
            self.view.updates_loading.busy().then(|| {
                widgets::loading_rows(
                    "teams-team-updates-loading",
                    text::teams::LOADING,
                    2,
                    palette,
                )
            }),
            (text::NO_MESSAGES.as_str(), |updates| {
                updates.updates.is_empty()
            }),
            |card, updates| {
                card.child(v_flex().children(updates.updates.iter().enumerate().map(
                    |(index, update)| update_row(("teams-team-update", index), update, palette),
                )))
                .when(updates.pages > 1, |card| {
                    card.child(widgets::pager(
                        "teams-team-updates",
                        self.view.updates_page,
                        updates.pages as usize,
                        cx.listener(|this, page: &usize, _, cx| this.load_team_updates(*page, cx)),
                    ))
                })
            },
            palette,
        )
    }

    fn events_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::PAGE_TOURNAMENTS, palette));
        widgets::loaded_list(
            card,
            (self.view.events.as_ref(), self.view.events_loading.error()),
            (
                "teams-events-retry",
                cx.listener(|this, _, _, cx| this.load_events(cx)),
            ),
            Some(widgets::loading_rows(
                "teams-events-loading",
                text::teams::LOADING,
                2,
                palette,
            )),
            (text::teams::NO_TOURNAMENTS.as_str(), |events| {
                events.is_empty()
            }),
            |card, events| {
                card.child(
                    v_flex().children(events.iter().enumerate().map(|(index, event)| {
                        let (system, id) = (event.system, event.id.clone());
                        kchess_ui_data::event_rows::event_row(
                            ("teams-event", index),
                            event,
                            None,
                            move |window, cx| {
                                let id = id.clone();
                                follow(Link::Tournament { system, id }, window, cx)
                            },
                            palette,
                        )
                    })),
                )
            },
            palette,
        )
    }

    fn members_card(
        &self,
        account: Option<&str>,
        leader: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::teams::MEMBERS, palette));
        widgets::loaded_list(
            card,
            (
                self.view.members.as_ref(),
                self.view.members_loading.error(),
            ),
            (
                "teams-members-retry",
                cx.listener(|this, _, _, cx| this.load_members(cx)),
            ),
            Some(widgets::loading_rows(
                "teams-members-loading",
                text::teams::LOADING,
                4,
                palette,
            )),
            (text::teams::NO_MEMBERS_TO_SHOW.as_str(), |list| {
                list.is_empty()
            }),
            |card, list| {
                let pages = list.len().div_ceil(MEMBERS_PAGE);
                let page = self.view.members_page.min(pages.saturating_sub(1));
                let shown = list.iter().skip(page * MEMBERS_PAGE).take(MEMBERS_PAGE);
                card.child(v_flex().children(shown.enumerate().map(|(index, member)| {
                    let removable =
                        leader && account.is_some_and(|me| !me.eq_ignore_ascii_case(&member.name));
                    self.member_row(index, member, removable, cx, palette)
                })))
                .when(pages > 1, |card| {
                    card.child(widgets::pager(
                        "teams-members",
                        page,
                        pages,
                        cx.listener(|this, page: &usize, _, cx| {
                            this.view.members_page = *page;
                            cx.notify();
                        }),
                    ))
                })
            },
            palette,
        )
    }

    fn member_row(
        &self,
        index: usize,
        member: &TeamMember,
        removable: bool,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        let name = member.name.clone();
        let waiting = self
            .view
            .pending
            .contains(&format!("kick:{}", name.to_lowercase()));
        h_flex()
            .id(("teams-member", index))
            .test_support()
            .gap(space::S)
            .py(space::XS)
            .child(player_link(("teams-member-name", index), &name, palette))
            .children(
                member
                    .title
                    .clone()
                    .map(|title| widgets::badge(title, Look::Primary, palette)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(font::SMALL)
                    .text_color(palette.text_muted)
                    .truncate()
                    .children(
                        member
                            .joined_at
                            .map(|at| text::teams::joined(widgets::time_since(at as f64))),
                    ),
            )
            .when(removable, |row| {
                row.child(
                    Button::new(("teams-kick", index))
                        .small()
                        .size(kchess_ui::widgets::ICON_TARGET)
                        .ghost()
                        .icon(icon("user-x"))
                        .accessibility_label(text::teams::remove_3(&name))
                        .disabled(waiting)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.ask_kick(name.clone(), window, cx)
                        })),
                )
            })
            .into_any_element()
    }
}

fn player_link(id: (&'static str, usize), name: &str, palette: &Palette) -> AnyElement {
    let shown = format!("@{name}");
    let name = name.to_string();
    div()
        .id(id)
        .test_support()
        .role(Role::Link)
        .keyboard_focus(palette.primary)
        .aria_label(shown.clone())
        .min_w_0()
        .flex_shrink_0()
        .text_size(font::BODY)
        .font_weight(FontWeight::MEDIUM)
        .truncate()
        .cursor_pointer()
        .pressable_link()
        .on_click(move |_, window, cx| {
            kchess_ui_data::player_search::open_player(&name, window, cx)
        })
        .child(shown)
        .into_any_element()
}
