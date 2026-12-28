#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;

use kchess_ui::theme;
use kchess_ui_app::{accounts, core, loading};
use kchess_ui_board::widgets;

mod dialogs;
mod team;

use crate::loading::Loading;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, TeamQuery, Username};
use kchess_contracts::types::{LichessTeam, Reply, TeamList, TeamUpdate, TeamUpdatePage};
use kchess_ui_nav::page::{LoadAgain, Page, PageView};

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::direction::h_flex;

use crate::core::AppCore;
use crate::theme::{Palette, radii};
use crate::widgets::KeyboardFocus as _;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{PAGE_BOTTOM, PAGE_TOP, side_padding};
use team::TeamView;

pub struct TeamsPage {
    search: Entity<InputState>,
    searched: String,
    found_page: usize,
    found: Option<TeamList>,
    found_loading: Loading,
    loaded_for: Option<Option<String>>,
    mine: Option<Vec<LichessTeam>>,
    mine_loading: Loading,
    updates: Option<TeamUpdatePage>,
    updates_page: usize,
    updates_loading: Loading,
    view: TeamView,
    redo: Option<String>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for TeamsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn members(count: u64) -> String {
    text::teams::members_count(text::Count::of(count as f64))
}

fn team_row(
    id: impl Into<ElementId>,
    team: &LichessTeam,
    page: &WeakEntity<TeamsPage>,
    palette: &Palette,
) -> AnyElement {
    let count = members(team.nb_members);
    let (page, team_id) = (page.clone(), team.id.clone());
    h_flex()
        .id(id)
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(format!("{}, {count}", team.name))
        .gap(space::M_NUDGE)
        .px(space::S)
        .py(space::S_NUDGE)
        .rounded(radii::BOX)
        .cursor_pointer()
        .hover(|row| row.bg(palette.elevated))
        .on_click(move |_, _, cx| {
            page.update(cx, |page, cx| page.show_team(&team_id, cx))
                .ok();
        })
        .child(icon("people-team").size(icon_size::LARGE).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_label()
                .truncate()
                .child(team.name.clone()),
        )
        .child(
            div()
                .flex_none()
                .text_size(font::BODY)
                .text_color(palette.text_muted)
                .child(count),
        )
        .test_support()
        .into_any_element()
}

fn update_row(id: impl Into<ElementId>, update: &TeamUpdate, palette: &Palette) -> AnyElement {
    let mut about = vec![format!("@{}", update.sender)];
    if let Some(team) = &update.team {
        about.push(team.name.clone());
    }
    about.push(widgets::time_since(update.date as f64));
    v_flex()
        .id(id)
        .test_support()
        .aria_label(format!("{}: {}", about.join(", "), update.text))
        .gap(space::XXS)
        .py(space::S_NUDGE)
        .child(
            div()
                .text_size(font::SMALL)
                .text_color(palette.text_muted)
                .truncate()
                .child(about.join(" · ")),
        )
        .child(
            div()
                .text_size(font::BODY)
                .text_color(palette.highlighted)
                .child(update.text.clone()),
        )
        .into_any_element()
}

impl TeamsPage {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> TeamsPage {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::teams::SEARCH_TEAMS,
                window,
                cx,
            )
        });
        let accounts = crate::accounts::handle(cx);
        let subscriptions = vec![
            cx.subscribe_in(
                &search,
                window,
                |this, search, event: &InputEvent, _, cx| match event {
                    InputEvent::PressEnter { .. } => this.find(0, cx),
                    InputEvent::Change
                        if search.read(cx).value().trim().is_empty()
                            && !this.searched.is_empty() =>
                    {
                        this.find(0, cx)
                    }
                    _ => {}
                },
            ),
            cx.observe(&accounts, |this, _, cx| {
                this.follow_account(cx);
                cx.notify();
            }),
            kchess_ui_app::accounts::on_sign_in(cx, Self::signed_in),
        ];
        TeamsPage {
            search,
            searched: String::new(),
            found_page: 0,
            found: None,
            found_loading: Loading::default(),
            loaded_for: None,
            mine: None,
            mine_loading: Loading::default(),
            updates: None,
            updates_page: 0,
            updates_loading: Loading::default(),
            view: TeamView::default(),
            redo: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        }
    }

    fn shown(&mut self, cx: &mut Context<Self>) {
        self.load_account(cx);
        if self.found.is_none() && !self.found_loading.busy() {
            self.find(0, cx);
        }
        if let Some(id) = self.view.id.clone() {
            self.load_team(&id, cx);
        }
    }

    fn signed_in(&mut self, cx: &mut Context<Self>) {
        if self.updates_loading.needs_reconnect() {
            self.load_updates(self.updates_page, cx);
        }
        if self.view.needs_reconnect()
            && let Some(id) = self.view.id.clone()
        {
            self.load_team(&id, cx);
        }
    }

    fn follow_account(&mut self, cx: &mut Context<Self>) {
        let account = kchess_ui_app::accounts::active(cx);
        if self
            .loaded_for
            .as_ref()
            .is_none_or(|loaded| *loaded == account)
        {
            return;
        }
        self.mine = None;
        self.updates = None;
        self.load_account(cx);
        if let Some(id) = self.view.id.clone() {
            self.view.reset(Some(id.clone()));
            self.load_team(&id, cx);
        }
    }

    fn load_account(&mut self, cx: &mut Context<Self>) {
        let account = kchess_ui_app::accounts::active(cx);
        self.loaded_for = Some(account.clone());
        let Some(account) = account else {
            self.mine_loading.stop();
            self.updates_loading.stop();
            self.mine = None;
            self.updates = None;
            return;
        };
        self.load_mine(account, cx);
        self.load_updates(0, cx);
    }

    fn load_mine(&mut self, account: String, cx: &mut Context<Self>) {
        let teams = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TeamsOf {
                username: Username::new(account)?,
            })
        }));
        self.mine_loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.mine_loading,
            teams,
            |this, answer, _| this.mine = answer.ok(),
        );
    }

    fn load_updates(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(account) = kchess_ui_app::accounts::active(cx) else {
            return;
        };
        self.updates_page = page;
        let updates = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::TeamUpdates {
                account: Username::new(account)?,
                team: None,
                page: Some(Bounded::new(page as u64 + 1)?),
            })
        }));
        self.updates_loading.load_reply(
            cx,
            "teams",
            |this: &mut Self| &mut this.updates_loading,
            updates,
            |this, answer, _| {
                this.updates = match answer {
                    Ok(Reply::Done(updates)) => Some(updates),
                    _ => None,
                };
            },
        );
    }

    fn find(&mut self, page: usize, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_string();
        if text != self.searched {
            self.found = None;
        }
        self.searched = text.clone();
        self.found_page = page;
        let found = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::SearchTeams {
                text: (!text.is_empty())
                    .then(|| TeamQuery::new(text))
                    .transpose()?,
                page: Some(Bounded::new(page as u64 + 1)?),
            })
        }));
        self.found_loading.load(
            cx,
            "teams",
            |this: &mut Self| &mut this.found_loading,
            found,
            |this, answer, _| {
                if let Ok(found) = answer {
                    this.found = Some(found);
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn show_team(&mut self, id: &str, cx: &mut Context<Self>) {
        self.redo = None;
        if self.view.id.as_deref() != Some(id) {
            self.view.reset(Some(id.to_string()));
        }
        self.load_team(id, cx);
        cx.notify();
    }

    fn close_team(&mut self, cx: &mut Context<Self>) {
        self.view.reset(None);
        self.load_account(cx);
        cx.notify();
    }

    fn mine_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Option<Div> {
        kchess_ui_app::accounts::active(cx)?;
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::teams::YOUR_TEAMS, palette));
        let page = cx.entity().downgrade();
        Some(widgets::loaded_list(
            card,
            (self.mine.as_ref(), self.mine_loading.error()),
            (
                "teams-mine-retry",
                cx.listener(|this, _, _, cx| this.load_account(cx)),
            ),
            Some(
                widgets::loading(text::teams::LOADING, palette)
                    .id("teams-mine-loading")
                    .test_support()
                    .role(Role::Status),
            ),
            (text::teams::YOU_ARE_NOT_IN_A_TEAM_YET.as_str(), |teams| {
                teams.is_empty()
            }),
            |card, teams| {
                card.child(
                    v_flex().children(teams.iter().enumerate().map(|(index, team)| {
                        team_row(("teams-mine", index), team, &page, palette)
                    })),
                )
            },
            palette,
        ))
    }

    fn updates_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Option<Div> {
        let account = kchess_ui_app::accounts::active(cx)?;
        let card = widgets::card(palette)
            .gap(space::S)
            .child(widgets::heading(text::teams::MESSAGES_HEADING, palette));
        if self.updates_loading.needs_reconnect() {
            return Some(card.child(crate::widgets::reconnect_banner(
                "teams-updates-reconnect",
                text::teams::connect_again_to_allow_reading_your(&account),
                false,
            )));
        }
        Some(widgets::loaded_list(
            card,
            (self.updates.as_ref(), self.updates_loading.error()),
            (
                "teams-updates-retry",
                cx.listener(|this, _, _, cx| this.load_updates(this.updates_page, cx)),
            ),
            Some(widgets::loading_rows(
                "teams-updates-loading",
                text::teams::LOADING,
                2,
                palette,
            )),
            (text::NO_MESSAGES.as_str(), |updates| {
                updates.updates.is_empty()
            }),
            |card, updates| {
                card.child(v_flex().children(
                    updates.updates.iter().enumerate().map(|(index, update)| {
                        update_row(("teams-update", index), update, palette)
                    }),
                ))
                .when(updates.pages > 1, |card| {
                    card.child(widgets::pager(
                        "teams-updates",
                        self.updates_page,
                        updates.pages as usize,
                        cx.listener(|this, page: &usize, _, cx| this.load_updates(*page, cx)),
                    ))
                })
            },
            palette,
        ))
    }

    fn found_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let card = widgets::card(palette).gap(space::S).child(widgets::heading(
            if self.searched.is_empty() {
                text::teams::POPULAR_TEAMS
            } else {
                text::teams::TEAMS_FOUND
            },
            palette,
        ));
        let page = cx.entity().downgrade();
        widgets::loaded_list(
            card,
            (self.found.as_ref(), self.found_loading.error()),
            (
                "teams-found-retry",
                cx.listener(|this, _, _, cx| this.find(this.found_page, cx)),
            ),
            Some(widgets::loading_rows(
                "teams-found-loading",
                text::teams::LOADING,
                4,
                palette,
            )),
            (text::teams::NO_TEAMS_FOUND.as_str(), |found| {
                found.teams.is_empty()
            }),
            |card, found| {
                card.child(v_flex().children(
                    found.teams.iter().enumerate().map(|(index, team)| {
                        team_row(("teams-found", index), team, &page, palette)
                    }),
                ))
                .when(found.pages > 1, |card| {
                    card.child(widgets::pager(
                        "teams-found",
                        self.found_page,
                        found.pages as usize,
                        cx.listener(|this, page: &usize, _, cx| this.find(*page, cx)),
                    ))
                })
            },
            palette,
        )
    }
}

impl Render for TeamsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let body = if self.view.id.is_some() {
            self.team_view(cx, &palette)
        } else {
            let search = widgets::search_input(&self.search, text::teams::SEARCH_TEAMS);
            v_flex()
                .gap(space::L)
                .child(kchess_ui_data::player_search::centred_search(search))
                .children(self.mine_card(cx, &palette))
                .children(self.updates_card(cx, &palette))
                .child(self.found_card(cx, &palette))
                .into_any_element()
        };
        div()
            .id("teams-page")
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if this.view.id.is_some()
                    && kchess_ui::keys::page_has_keys(&this.focus, window, cx)
                    && widgets::is_escape(event)
                {
                    this.close_team(cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .gap(space::L)
                    .px(side_padding(window))
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .child(body),
            )
    }
}

impl PageView for TeamsPage {
    const PAGE: Page = Page::Teams;

    type Action = std::convert::Infallible;

    fn can_step(&self, direction: kchess_ui_nav::swipe::Direction, _cx: &App) -> bool {
        let open = self.view.id.is_some();
        if direction < 0 {
            open
        } else {
            !open && self.redo.is_some()
        }
    }

    fn step(
        &mut self,
        direction: kchess_ui_nav::swipe::Direction,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_step(direction, cx) {
            return;
        }
        if direction < 0 {
            self.redo = self.view.id.clone();
            self.close_team(cx);
        } else if let Some(saved) = self.redo.take() {
            self.show_team(&saved, cx);
        }
    }

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        TeamsPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, again: bool, _window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |page, cx| page.shown(cx));
        }
    }

    fn unanswered(&self, cx: &App) -> Vec<LoadAgain<Self>> {
        if self.view.id.is_some() {
            return self.view.unanswered();
        }
        let mut again: Vec<LoadAgain<Self>> = Vec::new();
        if self.mine_loading.unanswered() {
            again.push(|this, _, cx| {
                if let Some(account) = kchess_ui_app::accounts::active(cx) {
                    this.load_mine(account, cx);
                }
            });
        }
        if self.updates_loading.unanswered() {
            again.push(|this, _, cx| this.load_updates(this.updates_page, cx));
        }
        let same_search = self.search.read(cx).value().trim() == self.searched;
        if same_search && self.found_loading.unanswered() {
            again.push(|this, _, cx| this.find(this.found_page, cx));
        }
        again
    }

    fn search_fields(&self) -> Vec<Entity<InputState>> {
        vec![self.search.clone()]
    }
}

#[cfg(test)]
mod tests;
