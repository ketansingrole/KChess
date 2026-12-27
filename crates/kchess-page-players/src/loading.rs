use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ActivityLoad {
    First,
    Retry,
}

impl PlayersPage {
    pub(super) fn lookup(
        &mut self,
        name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = name.unwrap_or_else(|| self.input.read(cx).value().trim().to_string());
        if self.site == GameSite::Chesscom {
            return self.lookup_chesscom(name, window, cx);
        }
        if !kchess_ui_board::game::is_username(&name) {
            if self.profile_loading.busy() {
                self.profile_loading.stop();
                self.profile = None;
            }
            self.profile_loading.show_error(if name.is_empty() {
                text::players::ENTER_A_LICHESS_USERNAME
            } else {
                text::players::LICHESS_USERNAMES_ARE_230_LETTERS_DIGITS
            });
            cx.notify();
            return;
        }
        self.redo = None;
        self.looked_up = name.clone();
        let turn = self.profile_loading.start();
        self.fide_loading.stop();
        self.fide = None;
        self.stats_loading.stop();
        self.stats = None;
        self.record = None;
        self.status = None;
        self.extras_failed.clear();
        self.games = None;
        self.games_error = false;
        self.games_unanswered = false;
        self.events = tournaments::PlayerEvents::default();
        self.days = None;
        self.days_error = false;
        self.relation = None;
        self.account_epoch.invalidate();
        self.names.clear();
        self.history.update(cx, |history, cx| history.clear(cx));
        cx.notify();
        let profile = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::Profile {
                username: Username::new(name.clone())?,
            })
        }));
        let task = cx.spawn_in(window, async move |this, cx| {
            let found = profile.await;
            this.update_in(cx, |this, window, cx| {
                if !this.profile_loading.settle(turn, "players", &found) {
                    return;
                }
                match found {
                    Ok(found) => this.found(found, window, cx),
                    Err(_) => this.profile = None,
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    pub(super) fn asks_for_the_same_name(&self, cx: &App) -> bool {
        self.input.read(cx).value().trim() == self.looked_up
    }

    pub(super) fn found(
        &mut self,
        found: LichessUser,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let username = found.username.clone();
        if self.asks_for_the_same_name(cx) {
            self.input.update(cx, |input, cx| {
                input.set_value(username.clone(), window, cx)
            });
        }
        player_search::remember(GameSite::Lichess, &username, cx);
        let current = found.perfs.clone();
        self.history
            .update(cx, |history, cx| history.set_current(current, cx));
        let perfs = played_perfs(&found);
        self.perf = perfs.first().map_or("blitz", |(key, _)| key).to_string();
        let perf = SharedString::from(self.perf.clone());
        self.perf_select.update(cx, |select, cx| {
            select.set_items(Choice::list(&perfs), window, cx);
            select.set_selected_value(&perf, window, cx);
        });
        self.profile = Some(found);
        self.load_activity(ActivityLoad::First, cx);
        self.load_stats(cx);
        self.load_extras(&username, cx);
    }

    pub(super) fn load_days(&mut self, username: &str, cx: &mut Context<Self>) {
        let epoch = self.profile_loading.current();
        let days = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::Activity {
                username: Username::new(username.to_string())?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = days.await;
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(days) => this.days = Some(days),
                    Err(cause) => {
                        kchess_ui_app::loading::failure("players", &cause);
                        this.days_error = true;
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    pub(super) fn toggle_block(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(username), Some(relation)) = (self.username(), self.relation) else {
            return;
        };
        let blocking = !relation.blocking;
        let account_epoch = self.account_epoch.current();
        let page = cx.entity().downgrade();
        let apply = move |window: &mut Window, cx: &mut App| {
            let page = page.clone();
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| {
                accounts.set_relation(
                    username.clone(),
                    if blocking {
                        RelationAction::Block
                    } else {
                        RelationAction::Unblock
                    },
                    window,
                    cx,
                    move |took, _, cx| {
                        if took {
                            page.update(cx, |page, cx| {
                                if !page.account_epoch.is_current(account_epoch) {
                                    return;
                                }
                                let following = !blocking && relation.following;
                                page.relation = Some(LichessRelation {
                                    following,
                                    blocking,
                                });
                                cx.notify();
                            })
                            .ok();
                        }
                    },
                )
            });
        };
        if !blocking {
            apply(window, cx);
            return;
        }
        let name = self.username().unwrap_or_default();
        let account = kchess_ui_app::accounts::active(cx).unwrap_or_default();
        kchess_ui_board::widgets::confirm_danger(
            window,
            cx,
            text::players::block_2(&name),
            text::players::stops_seeing_their_messages_challenges_and(&account),
            text::players::BLOCK,
            apply,
        );
    }

    pub(super) fn load_extras(&mut self, username: &str, cx: &mut Context<Self>) {
        let epoch = self.profile_loading.current();
        let core = cx.global::<AppCore>().clone();
        self.load_account_extras(username, cx);
        let presence = core.lookup(calls::build(|| {
            Ok(calls::Presence {
                usernames: PresenceUsers::new(vec![username.to_string()])?,
            })
        }));
        let key = username.to_lowercase();
        let task = cx.spawn(async move |this, cx| {
            let answer = presence.await;
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(report) => this.status = report.users.get(&key).cloned(),
                    Err(cause) => {
                        kchess_ui_app::loading::failure("players", &cause);
                        this.extras_failed.push(text::players::ONLINE_STATUS);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    pub(super) fn account_changed(&mut self, cx: &mut Context<Self>) {
        let Some(username) = self.username() else {
            return;
        };
        let now = kchess_ui_app::accounts::active(cx);
        let same = match (&now, &self.extras_account) {
            (Some(now), Some(before)) => now.eq_ignore_ascii_case(before),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.load_account_extras(&username, cx);
        }
    }

    pub(super) fn load_account_extras(&mut self, username: &str, cx: &mut Context<Self>) {
        let account_epoch = self.account_epoch.start();
        self.record = None;
        self.relation = None;
        self.extras_failed
            .retain(|failed| *failed != text::players::YOUR_RECORD);
        self.extras_account = kchess_ui_app::accounts::active(cx);
        self.notes = None;
        self.notes_loading.stop();
        let Some(me) = self
            .extras_account
            .clone()
            .filter(|me| !me.eq_ignore_ascii_case(username))
        else {
            return;
        };
        if !kchess_ui_app::accounts::handle(cx).read(cx).kid_mode(cx) {
            self.load_notes(me.clone(), username, cx);
        }
        let core = cx.global::<AppCore>().clone();
        let relation = core.lookup(calls::build(|| {
            Ok(calls::Relation {
                account: Username::new(me.clone())?,
                username: Username::new(username.to_string())?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = relation.await.warn_on_err();
            this.update(cx, |this, cx| {
                if this.account_epoch.is_current(account_epoch)
                    && let Some(Reply::Done(relation)) = answer
                {
                    this.relation = Some(relation);
                    cx.notify();
                }
            })
            .ok();
        });
        self.account_epoch.hold(task);
        let crosstable = core.lookup(calls::build(|| {
            Ok(calls::Crosstable {
                a: Username::new(me)?,
                b: Username::new(username.to_string())?,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = crosstable.await;
            this.update(cx, |this, cx| {
                if !this.account_epoch.is_current(account_epoch) {
                    return;
                }
                match answer {
                    Ok(record) => this.record = Some(record),
                    Err(cause) => {
                        kchess_ui_app::loading::failure("players", &cause);
                        this.extras_failed.push(text::players::YOUR_RECORD);
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.account_epoch.hold(task);
    }

    pub(super) fn load_stats(&mut self, cx: &mut Context<Self>) {
        let Some(username) = self.username() else {
            return;
        };
        self.stats = None;
        let stats = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PlayerPerf {
                username: Username::new(username)?,
                perf: Perf::from_key(&self.perf).unwrap_or(Perf::Speed(Speed::Blitz)),
            })
        }));
        self.stats_loading.load(
            cx,
            "players",
            |this: &mut Self| &mut this.stats_loading,
            stats,
            |this, answer, _| this.stats = answer.ok(),
        );
        cx.notify();
    }

    pub(super) fn load_activity(&mut self, load: ActivityLoad, cx: &mut Context<Self>) {
        let Some(username) = self.username() else {
            return;
        };
        let epoch = self.profile_loading.current();
        self.games = None;
        self.games_error = false;
        self.games_unanswered = false;
        let core = cx.global::<AppCore>().clone();
        let official = core.lookup(calls::build(|| {
            Ok(calls::RatingHistory {
                username: Username::new(username.clone())?,
            })
        }));
        let games = core.lookup(calls::build(|| {
            Ok(calls::RecentGames {
                username: Username::new(username.clone())?,
                rated: None,
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = games.await;
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(games) => this.games = Some(games),
                    Err(cause) => {
                        kchess_ui_app::loading::failure("players", &cause);
                        this.games_error = true;
                        this.games_unanswered = cause.is_unanswered();
                    }
                }
                if load == ActivityLoad::First {
                    this.load_events(cx);
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
        let task = cx.spawn(async move |this, cx| {
            let official = official.await.warn_on_err().unwrap_or_default();
            if load == ActivityLoad::First {
                this.update(cx, |this, cx| {
                    if this.profile_loading.is_current(epoch) {
                        this.load_days(&username, cx);
                    }
                })
                .ok();
            }
            let rebuilt = if has_points(&official) {
                None
            } else {
                let rated = core.lookup(calls::build(|| {
                    Ok(calls::RecentGames {
                        username: Username::new(username)?,
                        rated: Some(true),
                    })
                }));
                let rated = rated.await.warn_on_err().unwrap_or_default();
                Some(kchess_domain::records::ratings::rating_series(
                    rated.iter().filter_map(LichessGame::rated_game),
                ))
            };
            this.update(cx, |this, cx| {
                if !this.profile_loading.is_current(epoch) {
                    return;
                }
                let withheld = this.withheld(cx);
                this.history.update(cx, |history, cx| {
                    history.set(official, rebuilt.unwrap_or_default(), cx);
                    history.set_withheld(withheld, cx);
                });
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    pub(super) fn withheld(&self, cx: &mut Context<Self>) -> Option<(SharedString, Retry)> {
        let played = self
            .profile
            .as_ref()
            .is_some_and(|profile| !played_perfs(profile).is_empty());
        let page = cx.entity().downgrade();
        played.then(|| {
            let retry: Retry = Rc::new(move |_, cx| {
                page.update(cx, |page, cx| page.load_activity(ActivityLoad::Retry, cx))
                    .ok();
            });
            (
                SharedString::from(text::players::LICHESS_ISNT_SENDING_THIS_PLAYERS_RATING),
                retry,
            )
        })
    }
}
