use super::*;

impl TournamentsPage {
    pub(super) fn may_join(&self, cx: &App) -> bool {
        let Some(detail) = self.open.as_ref().and_then(|open| open.detail.as_ref()) else {
            return false;
        };
        !self.acting.busy()
            && detail.summary.status != TournamentStatus::Finished
            && !self.joined_now(detail, cx)
            && open_to_join(detail)
    }

    pub(super) fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.open.as_ref().and_then(|open| open.detail.clone()) else {
            return;
        };
        let Some(account) = kchess_ui_app::accounts::active(cx) else {
            Self::ask_connect(window, cx);
            return;
        };
        let password = self.password.read(cx).value().trim().to_string();
        let chosen = self.open.as_ref().map_or(0, |open| open.battle_team);
        let team = battle_team(&detail, chosen);
        let summary = &detail.summary;
        let join = calls::build(|| {
            Ok(calls::JoinTournament {
                system: summary.system,
                id: TournamentId::new(summary.id.clone())?,
                account: Username::new(account)?,
                password: (!password.is_empty())
                    .then(|| TournamentPassword::new(password))
                    .transpose()?,
                team: team.map(TeamId::new).transpose()?,
            })
        });
        self.act(
            join,
            Some(if summary.system == TournamentSystem::Arena {
                text::tournaments::joined_games_open_here_automatically_when(&summary.name)
            } else {
                text::tournaments::joined_each_rounds_game_opens_here(&summary.name)
            }),
            window,
            cx,
        );
    }

    pub(super) fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = self.open.as_ref().and_then(|open| open.detail.clone()) else {
            return;
        };
        let Some(account) = kchess_ui_app::accounts::active(cx) else {
            return;
        };
        self.act(
            calls::build(|| {
                Ok(calls::LeaveTournament {
                    system: detail.summary.system,
                    id: TournamentId::new(detail.summary.id.clone())?,
                    account: Username::new(account)?,
                })
            }),
            None,
            window,
            cx,
        );
    }

    pub(super) fn act<C: CoreCall<Answer = Reply<bool>> + Send + 'static>(
        &mut self,
        call: C,
        done: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.acting.busy() {
            return;
        }
        let turn = self.acting.start();
        cx.notify();
        let call = cx.global::<AppCore>().request(call);
        cx.spawn_in(window, async move |this, cx| {
            let answer = call.await;
            this.update_in(cx, |this, window, cx| {
                if !this.acting.settle_reply(turn, "tournaments", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::Done(_)) => {
                        this.password
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        if let Some(done) = done {
                            window.push_notice(done, cx);
                        }
                        this.reload_joined(cx);
                        this.load_event(cx);
                    }
                    Ok(_) => {}
                    Err(_) => {
                        if let Some(error) = this.acting.error() {
                            window.push_notice(error.to_string(), cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn ask_connect(window: &mut Window, cx: &mut App) {
        kchess_ui_board::widgets::ask_connect(
            window,
            cx,
            text::tournaments::CONNECT_LICHESS_TO_JOIN,
            text::tournaments::CONNECT_YOUR_LICHESS_ACCOUNT_TO_JOIN,
            (
                text::CONNECT_LICHESS,
                text::tournaments::KEEP_BROWSING.as_str(),
            ),
        );
    }

    pub(super) fn event_actions(&self, detail: Option<&TournamentDetail>, cx: &App) -> Vec<Action> {
        let Some(detail) = detail else {
            return Vec::new();
        };
        if detail.summary.status == TournamentStatus::Finished || self.acting.busy() {
            return Vec::new();
        }
        if !self.joined_now(detail, cx) {
            return if open_to_join(detail) {
                vec![Action::Join]
            } else {
                Vec::new()
            };
        }
        let mut actions = Vec::new();
        if detail.me.as_ref().is_some_and(|me| me.game_id.is_some()) {
            actions.push(Action::Game);
        }
        actions.push(if detail.summary.system == TournamentSystem::Arena {
            Action::Pause
        } else {
            Action::Withdraw
        });
        actions
    }

    pub(super) fn run(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if !self.actions(cx).contains(&action) {
            return;
        }
        match action {
            Action::Refresh => self.refresh(cx),
            Action::Create => self.start_create(window, cx),
            Action::Back => self.close_event(cx),
            Action::Join => self.join(window, cx),
            Action::Game => {
                let game = self
                    .open
                    .as_ref()
                    .and_then(|open| open.detail.as_ref())
                    .and_then(|detail| detail.me.as_ref()?.game_id.clone());
                if let Some(id) = game {
                    follow(Link::OnlineGame(id), window, cx);
                }
            }
            Action::Pause | Action::Withdraw => self.leave(window, cx),
            Action::CreateSwiss => self.start_create_swiss(window, cx),
            Action::Download => self.download_games(window, cx),
            Action::SaveTrf => self.save_trf(window, cx),
            Action::Edit => self.edit(window, cx),
            Action::TeamBattle => self.edit_team_battle(window, cx),
            Action::NextRound => self.schedule_round(window, cx),
            Action::End => self.end(window, cx),
            Action::Pairings => self.open_pairings(window, cx),
        }
    }

    pub(super) fn start_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = kchess_ui_app::accounts::active(cx) else {
            Self::ask_connect(window, cx);
            return;
        };
        let page = cx.entity().downgrade();
        create::CreateArena::open(account, page, window, cx);
    }

    pub(super) fn can_pair(cx: &App) -> bool {
        kchess_ui_app::accounts::handle(cx)
            .read(cx)
            .connected()
            .len()
            >= 2
    }

    pub(super) fn open_pairings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(account) = kchess_ui_app::accounts::active(cx) else {
            Self::ask_connect(window, cx);
            return;
        };
        pairings::BulkPairings::open(account, window, cx);
    }

    pub(super) fn created(
        &mut self,
        created: &TournamentSummary,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.push_notice(text::tournaments::created(&created.name), cx);
        self.refresh(cx);
        self.show_event(created.system, &created.id, cx);
    }

    pub(super) fn edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.push_notice(text::tournaments::SAVED, cx);
        self.load_event(cx);
    }

    pub(super) fn reconnect_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.acting.needs_reconnect() {
            return None;
        }
        let account = kchess_ui_app::accounts::active(cx).unwrap_or_default();
        Some(
            widgets::reconnect_banner(
                "tournaments-reconnect",
                text::tournaments::connect_again_to_allow_joining_and(&account),
                false,
            )
            .into_any_element(),
        )
    }

    pub(super) fn header_controls(
        &self,
        showing_event: bool,
        failed: bool,
        cx: &Context<Self>,
        palette: &Palette,
    ) -> Div {
        let page = cx.entity().downgrade();
        let choose = move |index: usize, _: &mut Window, cx: &mut App| {
            page.update(cx, |page, cx| {
                page.playable_only = index == 0;
                page.open_on_now();
                cx.notify();
            })
            .ok();
        };
        h_flex()
            .flex_wrap()
            .gap(space::S)
            .items_center()
            .when(!showing_event && !failed, |row| {
                row.child(
                    Button::new("tournaments-refresh")
                        .outline()
                        .icon(icon("refresh-cw"))
                        .label(text::tournaments::REFRESH)
                        .loading(self.loading.busy())
                        .disabled(self.loading.busy())
                        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                )
            })
            .when(!showing_event, |row| {
                row.child(div().flex_none().child(widgets::pills(
                    "tournaments-filter",
                    vec![
                        Pill {
                            icon: None,
                            label: text::tournaments::PLAYABLE_HERE.into(),
                            badge: None,
                            disabled: false,
                        },
                        Pill {
                            icon: None,
                            label: text::tournaments::ALL.into(),
                            badge: None,
                            disabled: false,
                        },
                    ],
                    usize::from(!self.playable_only),
                    choose,
                    true,
                    palette,
                )))
            })
            .when(self.leads_teams(), |row| {
                row.child(
                    Button::new("tournaments-create-swiss")
                        .outline()
                        .icon(icon("plus"))
                        .label(text::tournaments::CREATE_SWISS)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.start_create_swiss(window, cx)),
                        ),
                )
            })
            .when(Self::can_pair(cx), |row| {
                row.child(
                    Button::new("tournaments-pairings")
                        .outline()
                        .icon(icon("users"))
                        .label(text::tournaments::BULK_PAIRINGS)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.open_pairings(window, cx)),
                        ),
                )
            })
            .child(
                Button::new("tournaments-create")
                    .primary()
                    .icon(icon("plus"))
                    .label(text::tournaments::CREATE_ARENA)
                    .on_click(cx.listener(|this, _, window, cx| this.start_create(window, cx))),
            )
    }
}
