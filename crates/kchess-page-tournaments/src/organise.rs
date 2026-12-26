use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{Bounded, TeamIds, TournamentId, Username};
use kchess_contracts::types::{Reply, TournamentDetail, TournamentStatus, TournamentSystem};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;

use super::{Action, TournamentsPage};
use kchess_ui::icon;
use kchess_ui::theme::Palette;
use kchess_ui_app::core::AppCore;
use kchess_ui_board::widgets::{self, Choice};
use kchess_ui_data::game_db::GameDbHandle;

const LICHESS_LEADER_CHOICES: [u64; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 15, 20];

impl TournamentsPage {
    pub(super) fn made_here(detail: &TournamentDetail, cx: &App) -> bool {
        match (&detail.created_by, kchess_ui_app::accounts::active(cx)) {
            (Some(maker), Some(account)) => maker.eq_ignore_ascii_case(&account),
            _ => false,
        }
    }

    pub(super) fn leads_teams(&self) -> bool {
        self.list
            .as_ref()
            .is_some_and(|list| !list.led_teams.is_empty())
    }

    pub(super) fn tool_actions(&self, detail: Option<&TournamentDetail>, cx: &App) -> Vec<Action> {
        let Some(detail) = detail else {
            return Vec::new();
        };
        let summary = &detail.summary;
        let swiss = summary.system == TournamentSystem::Swiss;
        let mut actions = Vec::new();
        if summary.status != TournamentStatus::Created {
            actions.push(Action::Download);
            if swiss {
                actions.push(Action::SaveTrf);
            }
        }
        if summary.status != TournamentStatus::Finished && Self::made_here(detail, cx) {
            actions.push(Action::Edit);
            if detail.team_battle.is_some() {
                actions.push(Action::TeamBattle);
            }
            if swiss {
                actions.push(Action::NextRound);
            }
            actions.push(Action::End);
        }
        actions
    }

    pub(super) fn tools(&self, detail: &TournamentDetail, cx: &mut Context<Self>) -> Option<Div> {
        let actions = self.tool_actions(Some(detail), cx);
        if actions.is_empty() {
            return None;
        }
        let downloading = cx.global::<GameDbHandle>().0.read(cx).busy(cx);
        Some(
            h_flex()
                .gap(space::S)
                .flex_wrap()
                .children(actions.into_iter().map(|action| {
                    let (id, label, glyph) = match action {
                        Action::Download => (
                            "tournament-download",
                            text::tournaments::DOWNLOAD_GAMES,
                            "download",
                        ),
                        Action::SaveTrf => {
                            ("tournament-trf", text::tournaments::SAVE_TRF, "file-text")
                        }
                        Action::Edit => ("tournament-edit", text::tournaments::EDIT, "pencil"),
                        Action::TeamBattle => ("tournament-teams", text::PAGE_TEAMS, "people-team"),
                        Action::NextRound => (
                            "tournament-next-round",
                            text::tournaments::NEXT_ROUND,
                            "skip-forward",
                        ),
                        _ => (
                            "tournament-end",
                            text::tournaments::CANCEL_EVENT,
                            "circle-x",
                        ),
                    };
                    let busy = match action {
                        Action::Download => downloading,
                        Action::SaveTrf => self.saving_trf,
                        Action::End => self.acting.busy(),
                        _ => false,
                    };
                    Button::new(id)
                        .small()
                        .outline()
                        .when(action == Action::End, |button| button.danger())
                        .icon(icon(glyph))
                        .label(label)
                        .when(action == Action::SaveTrf, |button| {
                            button.tooltip(text::tournaments::A_TOURNAMENT_REPORT_FILE_THE_RESULTS)
                        })
                        .loading(busy)
                        .disabled(busy)
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.run(action, window, cx)),
                        )
                })),
        )
    }

    fn open_detail(&self) -> Option<TournamentDetail> {
        self.open.as_ref().and_then(|open| open.detail.clone())
    }

    pub(super) fn download_games(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.open_detail() else {
            return;
        };
        let (system, id) = (detail.summary.system, detail.summary.id.clone());
        let ask = kchess_ui_data::database_target::Ask {
            title: text::tournaments::DOWNLOAD_GAMES.as_str(),
            choices: kchess_ui_data::database_target::targets(
                cx.global::<GameDbHandle>().0.read(cx).databases(cx),
                None,
            ),
            kind: text::PAGE_DATABASE_SHORT.as_str(),
            first: None,
            name: detail.summary.name.clone(),
            confirm: text::tournaments::DOWNLOAD.to_string(),
            glyph: "download",
        };
        kchess_ui_data::database_target::open(ask, window, cx, move |into, name, _, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            db.update(cx, |db, cx| {
                db.install_tournament(system, id.clone(), into.clone(), name.clone(), cx)
            });
        });
    }

    pub(super) fn save_trf(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.open_detail() else {
            return;
        };
        if self.saving_trf {
            return;
        }
        self.saving_trf = true;
        cx.notify();
        let name = format!(
            "{}.trf",
            kchess_ui_board::export::file_name(&detail.summary.name)
        );
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::SwissTrf {
                id: TournamentId::new(detail.summary.id.clone())?,
            })
        }));
        cx.spawn_in(window, async move |this, cx| {
            let saved = match call.await {
                Ok(text) => {
                    match cx.update(|_, cx| kchess_ui_board::export::save_text(&name, text, cx)) {
                        Ok(saving) => saving.await,
                        Err(_) => None,
                    }
                }
                Err(cause) => Some(Err(kchess_ui_app::loading::failure("tournaments", &cause))),
            };
            this.update_in(cx, |this, window, cx| {
                this.saving_trf = false;
                match saved {
                    Some(Ok(path)) => window.push_notice(
                        kchess_ui_board::export::saved_notice(
                            text::tournaments::SAVED_THE_TRF,
                            path,
                        ),
                        cx,
                    ),
                    Some(Err(cause)) => kchess_ui_app::notifications::error(
                        Some(text::tournaments::COULD_NOT_SAVE_THE_TRF.as_str()),
                        cause,
                        window,
                        cx,
                    ),
                    None => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(detail), Some(account)) =
            (self.open_detail(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let page = cx.entity().downgrade();
        if detail.summary.system == TournamentSystem::Arena {
            super::create::CreateArena::edit(account, page, &detail, window, cx);
        } else {
            super::swiss::SwissForm::edit(account, page, &detail, window, cx);
        }
    }

    pub(super) fn start_create_swiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = kchess_ui_app::accounts::active(cx) else {
            Self::ask_connect(window, cx);
            return;
        };
        let teams = self
            .list
            .as_ref()
            .map(|list| list.led_teams.clone())
            .unwrap_or_default();
        if teams.is_empty() {
            return;
        }
        let page = cx.entity().downgrade();
        super::swiss::SwissForm::create(account, teams, page, window, cx);
    }

    pub(super) fn edit_team_battle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(detail), Some(account)) =
            (self.open_detail(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let Some(battle) = detail.team_battle.clone() else {
            return;
        };
        let page = cx.entity().downgrade();
        let id = detail.summary.id.clone();
        let view = cx.new(|cx| TeamBattleForm::new(account, id, &battle, page, window, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::PAGE_TEAMS)
                .w(DialogSize::Small)
                .child(view.clone())
        });
    }

    pub(super) fn schedule_round(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(detail), Some(account)) =
            (self.open_detail(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let page = cx.entity().downgrade();
        let id = detail.summary.id.clone();
        let view = cx.new(|cx| NextRound::new(account, id, page, window, cx));
        widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::tournaments::NEXT_ROUND)
                .w(DialogSize::Small)
                .child(view.clone())
        });
    }

    pub(super) fn end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(detail), Some(account)) =
            (self.open_detail(), kchess_ui_app::accounts::active(cx))
        else {
            return;
        };
        let page = cx.entity().downgrade();
        let summary = detail.summary.clone();
        widgets::confirm(
            window,
            cx,
            gpui_kit::component::button::ButtonVariant::Danger,
            text::tournaments::cancel(&summary.name),
            text::tournaments::IT_ENDS_FOR_EVERY_PLAYER_NOW,
            (
                text::tournaments::CANCEL_EVENT,
                text::tournaments::KEEP_EVENT,
            ),
            move |window, cx| {
                let call = calls::build(|| {
                    Ok(calls::TerminateTournament {
                        system: summary.system,
                        id: TournamentId::new(summary.id.clone())?,
                        account: Username::new(account.clone())?,
                    })
                });
                page.update(cx, |page, cx| {
                    page.act(
                        call,
                        Some(text::tournaments::cancelled(&summary.name)),
                        window,
                        cx,
                    )
                })
                .ok();
            },
        );
    }
}

pub(crate) struct TeamBattleForm {
    account: String,
    id: String,
    page: WeakEntity<TournamentsPage>,
    teams: Entity<TextareaState>,
    leaders: Entity<SelectState<Vec<Choice>>>,
    saving: kchess_ui_app::loading::Loading,
}

impl TeamBattleForm {
    fn new(
        account: String,
        id: String,
        battle: &kchess_contracts::types::TeamBattle,
        page: WeakEntity<TournamentsPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TeamBattleForm {
        let listed: Vec<String> = battle.teams.iter().map(|team| team.id.clone()).collect();
        let teams = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(5)
                .default_value(listed.join("\n"))
        });
        let leaders = cx.new(|cx| {
            SelectState::new(
                LICHESS_LEADER_CHOICES
                    .iter()
                    .map(|n| Choice::new(n.to_string(), n.to_string()))
                    .collect::<Vec<_>>(),
                None,
                window,
                cx,
            )
        });
        let chosen = battle
            .nb_leaders
            .as_ref()
            .and_then(serde_json::Number::as_u64)
            .unwrap_or(5);
        leaders.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(chosen.to_string()), window, cx)
        });
        TeamBattleForm {
            account,
            id,
            page,
            teams,
            leaders,
            saving: Default::default(),
        }
    }

    fn team_ids(&self, cx: &App) -> Vec<String> {
        self.teams
            .read(cx)
            .value()
            .split(['\n', ','])
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving.busy() {
            return;
        }
        let teams = match kchess_contracts::check::check::<TeamIds>(self.team_ids(cx).into()) {
            Ok(teams) => teams,
            Err(refusal) => {
                self.saving.refuse(refusal);
                cx.notify();
                return;
            }
        };
        let leaders = self
            .leaders
            .read(cx)
            .selected_value()
            .and_then(|value| value.parse().ok())
            .unwrap_or(5);
        let turn = self.saving.start();
        cx.notify();
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::UpdateTeamBattle {
                account: Username::new(self.account.clone())?,
                id: TournamentId::new(self.id.clone())?,
                teams,
                leaders: Bounded::new(leaders)?,
            })
        }));
        let page = self.page.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle_reply(turn, "tournaments", &answer) {
                    return;
                }
                if let Ok(Reply::Done(_)) = answer {
                    window.close_dialog(cx);
                    page.update(cx, |page, cx| page.edited(window, cx)).ok();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for TeamBattleForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        v_flex()
            .gap(space::M)
            .child(widgets::field(
                text::tournaments::TEAM_IDS.as_str(),
                Textarea::new(&self.teams).aria_label(text::tournaments::TEAM_IDS),
                None,
                &palette,
            ))
            .child(widgets::field(
                text::tournaments::LEADERS_WHO_SCORE.as_str(),
                Select::new(&self.leaders)
                    .accessibility_label(text::tournaments::LEADERS_WHO_SCORE),
                None,
                &palette,
            ))
            .when(self.saving.needs_reconnect(), |form| {
                form.child(widgets::reconnect_banner(
                    "team-battle-reconnect",
                    text::tournaments::connect_again_to_allow_organising_tournaments(&self.account),
                    true,
                ))
            })
            .child(dialog_buttons(
                "team-battle",
                (text::tournaments::SAVE.as_str(), "check"),
                self.saving.error(),
                self.saving.busy(),
                false,
                cx.listener(|this, _, window, cx| this.submit(window, cx)),
                &palette,
            ))
    }
}

pub(super) fn dialog_buttons(
    id: &'static str,
    (confirm, glyph): (&'static str, &'static str),
    error: Option<SharedString>,
    busy: bool,
    disabled: bool,
    submit: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    palette: &Palette,
) -> impl IntoElement {
    widgets::dialog_footer(
        error.map(|error| (id, error)),
        None,
        [
            Button::new((id, 1usize))
                .ghost()
                .label(text::CANCEL)
                .on_click(|_, window, cx| window.close_dialog(cx))
                .into_any_element(),
            Button::new((id, 2usize))
                .primary()
                .icon(icon(glyph))
                .label(confirm)
                .loading(busy)
                .disabled(busy || disabled)
                .on_click(submit)
                .into_any_element(),
        ],
        palette,
    )
}

pub(crate) struct NextRound {
    account: String,
    id: String,
    page: WeakEntity<TournamentsPage>,
    at: Entity<InputState>,
    saving: kchess_ui_app::loading::Loading,
    _subscriptions: Vec<Subscription>,
}

impl NextRound {
    fn new(
        account: String,
        id: String,
        page: WeakEntity<TournamentsPage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> NextRound {
        let next_hour = super::create::next_round_hour(&jiff::ZonedDateTime::now());
        let at = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder_in_language(text::tournaments::YYYY_MM_DD_HH_MM, window, cx)
                .default_value(next_hour)
        });
        let subscriptions = vec![cx.observe(&at, |_, _, cx| cx.notify())];
        NextRound {
            account,
            id,
            page,
            at,
            saving: Default::default(),
            _subscriptions: subscriptions,
        }
    }

    fn date(&self, cx: &App) -> Option<f64> {
        let soon = kchess_games::now_ms() as f64 + 60_000.;
        kchess_ui::dates::parse_start(&self.at.read(cx).value()).filter(|at| *at >= soon)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(date) = self.date(cx) else {
            return;
        };
        if self.saving.busy() {
            return;
        }
        let turn = self.saving.start();
        cx.notify();
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::ScheduleSwissRound {
                account: Username::new(self.account.clone())?,
                id: TournamentId::new(self.id.clone())?,
                date: Bounded::new(date as u64)?,
            })
        }));
        let page = self.page.clone();
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle_reply(turn, "tournaments", &answer) {
                    return;
                }
                if let Ok(Reply::Done(_)) = answer {
                    window.close_dialog(cx);
                    page.update(cx, |page, cx| page.edited(window, cx)).ok();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for NextRound {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let problem = self
            .date(cx)
            .is_none()
            .then_some(text::tournaments::PICK_A_TIME_IN_THE_FUTURE.text());
        let invalid = problem.is_some();
        v_flex()
            .gap(space::M)
            .child(widgets::field(
                text::tournaments::STARTS.as_str(),
                Input::new(&self.at).aria_label(text::tournaments::NEXT_ROUND_STARTS),
                problem,
                &palette,
            ))
            .when(self.saving.needs_reconnect(), |form| {
                form.child(widgets::reconnect_banner(
                    "next-round-reconnect",
                    text::tournaments::connect_again_to_allow_organising_tournaments(&self.account),
                    true,
                ))
            })
            .child(dialog_buttons(
                "next-round",
                (text::tournaments::SCHEDULE.as_str(), "check"),
                self.saving.error(),
                self.saving.busy(),
                invalid,
                cx.listener(|this, _, window, cx| this.submit(window, cx)),
                &palette,
            ))
    }
}
