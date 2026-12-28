use super::*;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;

const TICK: Duration = Duration::from_millis(500);

impl WatchPage {
    fn subscribe(window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        let events = cx.global::<AppCore>().events.clone();
        let online = cx.global::<LiveGameHandle>().0.clone();
        let accounts = crate::accounts::handle(cx);
        let covers = crate::remote_image::handle(cx);
        let databases = cx
            .global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .clone();
        vec![
            cx.subscribe_in(
                &databases,
                window,
                |_, _, event: &kchess_ui_data::game_db::GameDbEvent, window, cx| {
                    if let kchess_ui_data::game_db::GameDbEvent::BroadcastDownloaded {
                        database,
                        added,
                    } = event
                    {
                        window.push_notice(
                            kchess_ui::notice::Notice::success(text::watch::saved_to(
                                text::games_count(text::Count::of(*added as f64)),
                                &database.name,
                            )),
                            cx,
                        );
                    }
                },
            ),
            cx.subscribe_in(
                &events,
                window,
                |this, _, event: &ClientEvent, window, cx| match event {
                    ClientEvent::Event(
                        event @ (CoreEvent::WatchFrame(_)
                        | CoreEvent::WatchState(_)
                        | CoreEvent::WatchBroadcast(_)),
                    ) => this.receive(event.clone(), cx),
                    ClientEvent::Event(CoreEvent::WatchGames(update)) => {
                        this.receive_games(update.clone(), cx)
                    }
                    ClientEvent::Event(CoreEvent::Analysis(update)) => {
                        this.engine_update(update, cx)
                    }
                    ClientEvent::Event(CoreEvent::BroadcastRoundStarted(_)) => this.load_alerts(cx),
                    ClientEvent::Reconnected => this.reconnected(window, cx),
                    _ => {}
                },
            ),
            cx.observe(&online, |this, online, cx| {
                if !online.read(cx).assistance_allowed() {
                    this.broadcasts.return_to_game();
                }
                this.engine_changed(cx);
                cx.notify();
            }),
            cx.observe(&accounts, |_, _, cx| cx.notify()),
            kchess_ui_app::accounts::on_sign_in(cx, Self::signed_in),
            cx.observe(&covers, |_, _, cx| cx.notify()),
        ]
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> WatchPage {
        let subscriptions = Self::subscribe(window, cx);
        crate::prefs::observe(cx, |prefs| {
            (
                prefs.broadcast_engine,
                prefs.broadcast_engine_lines,
                prefs.broadcast_engine_infinite,
                prefs.broadcast_engine_arrows,
                prefs.broadcast_engine_bar,
                prefs.broadcast_grid_evaluations,
            )
        });
        let tab = Tab::stored(cx);
        WatchPage {
            tab,
            channels: Vec::new(),
            target: None,
            failure: None,
            error: None,
            reconnecting: None,
            channels_error: None,
            channels_unanswered: false,
            channel_reads: Epoch::default(),
            watching: Feed::default(),
            watching_round: Feed::default(),
            epoch: Epoch::default(),
            feed_started: None,
            live: Live::new(cx),
            broadcasts: Broadcasts::new(window, cx),
            games: games::Games::default(),
            presence: std::collections::HashMap::new(),
            presence_error: None,
            presence_polls: Epoch::default(),
            live_panel: kchess_ui_nav::part::Part::panel(
                |this, window, cx| this.render_live_panel(window, cx),
                cx,
            ),
            live_list: kchess_ui_nav::part::Part::new(
                |this, window, cx| this.render_live_list(window, cx),
                cx,
            ),
            live_faces: [
                kchess_ui_nav::part::Part::new(
                    |this, _, cx| this.render_live_face(Color::White, cx),
                    cx,
                ),
                kchess_ui_nav::part::Part::new(
                    |this, _, cx| this.render_live_face(Color::Black, cx),
                    cx,
                ),
            ],
            live_faces_shown: Faces::default(),
            live_clocks: Faces::default(),
            layout: PlayLayout::new(cx),
            players_in_view: widgets::LongRows::default(),
            shown: false,
            focus: cx.focus_handle(),
            wheel: Default::default(),
            _tick: None,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn playing_own_game(cx: &App) -> bool {
        cx.global::<LiveGameHandle>().0.read(cx).busy_with_game()
    }

    pub(crate) fn shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shown = true;
        self.load_channels(cx);
        self.refresh_presence(cx);
        self.load_broadcasts(cx);
        self.load_alerts(cx);
        self.resume(window, cx);
        self.start_boards(cx);
        self.start_ticking(cx);
        self.read_engine_status(cx);
    }

    pub(crate) fn hidden(&mut self, cx: &mut Context<Self>) {
        self.shown = false;
        self.players_in_view.to_top();
        self.presence_polls.invalidate();
        self._tick = None;
        self.stop(cx);
        self.stop_following(cx);
        self.stop_boards(cx);
        self.engine_changed(cx);
    }

    fn start_ticking(&mut self, cx: &mut Context<Self>) {
        self._tick = Some(crate::timer::every(TICK, cx, |this, cx| {
            if this.broadcasts.current().is_some() && this.broadcasts.ticking() {
                cx.notify();
            } else if this.live.game.frame().is_some() {
                this.redraw_faces_if_ticked(cx);
            }
            true
        }));
    }

    fn redraw_faces_if_ticked(&mut self, cx: &mut Context<Self>) {
        let shown = [Color::White, Color::Black].map(|color| self.live.clock(color));
        let clocks = shown.each_ref().map(Option::is_some);
        let changed = self.live_faces_shown.each_changed(shown);
        if self.live_clocks.changed(clocks) {
            cx.notify();
            return;
        }
        for (face, changed) in self.live_faces.iter().zip(changed) {
            if changed {
                face.update(cx, |_, cx| cx.notify());
            }
        }
    }

    fn reconnected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shown {
            return;
        }
        self.broadcasts.engine.engine.retry(
            |page: &mut WatchPage| &mut page.broadcasts.engine.engine,
            cx,
        );
        if self.tab == Tab::Friends {
            self.follow_players_games(cx);
        }
        self.start_boards(cx);
        if let (Some(target), Some(_)) = (self.target.clone(), self.watching.session()) {
            self.watch(target, cx);
        } else if self.watching_round.session().is_some()
            && let Some(round) = self.broadcasts.resumable()
        {
            let game = self.broadcasts.selected.clone();
            self.open_round(round, game, window, cx);
        }
    }

    pub(crate) fn resume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tab == Tab::Streamers {
            self.load_streamers(cx);
        }
        if self.tab == Tab::Simuls {
            self.load_simuls(cx);
        }
        if Self::playing_own_game(cx) {
            return;
        }
        match self.tab {
            Tab::Friends => self.follow_players_games(cx),
            Tab::Tv if self.target.is_none() => {
                let channel = crate::prefs::get(cx)
                    .watch_channel
                    .clone()
                    .unwrap_or_else(|| "best".into());
                let known = self.channels.is_empty()
                    || channel == kchess_contracts::types::FEATURED_CHANNEL
                    || self.channels.iter().any(|c| c.key == channel);
                self.watch_channel(if known { channel } else { "best".into() }, cx);
            }
            Tab::Broadcasts => {
                if let Some(round) = self.broadcasts.resumable() {
                    let game = self.broadcasts.selected.clone();
                    self.open_round(round, game, window, cx);
                }
            }
            _ => {}
        }
    }

    fn turn_to(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        crate::prefs::set(cx, ViewPreference::WatchTab(Some(tab)));
        if tab == Tab::Boards {
            self.start_boards(cx);
        } else {
            self.stop_boards(cx);
        }
        if tab == Tab::Broadcasts {
            self.broadcasts.want_listed_covers(cx);
        }
    }

    pub(crate) fn choose_tab(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if tab == self.tab {
            return;
        }
        if self.tab == Tab::Friends {
            self.stop_following(cx);
        }
        self.turn_to(tab, cx);
        self.error = None;
        self.stop(cx);
        self.resume(window, cx);
        self.engine_changed(cx);
        cx.notify();
    }

    #[doc(hidden)]
    pub fn open_broadcast(
        &mut self,
        link: crate::game::BroadcastLink,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab != Tab::Broadcasts {
            self.stop_following(cx);
            self.turn_to(Tab::Broadcasts, cx);
            self.engine_changed(cx);
        }
        let (round, game) = match link {
            crate::game::BroadcastLink::Tour(tour) => {
                return self.open_tour_at(tour, None, String::new(), window, cx);
            }
            crate::game::BroadcastLink::Round { round, game } => (round, game),
        };
        self.stop(cx);
        self.error = None;
        let epoch = self.epoch.current();
        let found = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::BroadcastRound {
                id: LichessId::new(round.clone())?,
            })
        }));
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = found.await;
            this.update_in(cx, |this, window, cx| {
                if !this.epoch.is_current(epoch) {
                    return;
                }
                match answer {
                    Ok(found) => {
                        this.open_tour_at(found.tour_id, Some(round), game, window, cx);
                    }
                    Err(cause) => {
                        this.error = Some(kchess_ui_app::loading::failed("watch", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.epoch.hold(task);
    }

    pub(crate) fn open_channel(
        &mut self,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::prefs::set(cx, ViewPreference::WatchChannel(Some(channel.clone())));
        if self.tab != Tab::Tv {
            self.choose_tab(Tab::Tv, window, cx);
        } else if !Self::playing_own_game(cx) {
            self.watch_channel(channel, cx);
        }
    }

    pub(crate) fn watch_game(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.tab != Tab::Friends {
            self.turn_to_friends(cx);
        }
        self.watch(Target::Game(id.to_string()), cx);
    }

    pub(crate) fn turn_to_friends(&mut self, cx: &mut Context<Self>) {
        self.turn_to(Tab::Friends, cx);
        self.refresh_presence(cx);
        self.follow_players_games(cx);
        self.engine_changed(cx);
    }

    pub(crate) fn other_channels(&self, cx: &App) -> Vec<(String, String)> {
        if Self::playing_own_game(cx) {
            return Vec::new();
        }
        let current = match (&self.target, self.tab) {
            (Some(Target::Channel(channel)), Tab::Tv) => Some(channel.as_str()),
            _ => None,
        };
        self.channels
            .iter()
            .filter(|channel| current != Some(channel.key.as_str()))
            .map(|channel| (channel.key.clone(), text::said(&channel.label)))
            .collect()
    }

    pub(crate) fn key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "escape"
            && self.tab == Tab::Broadcasts
            && self.broadcasts.tour.is_some()
            && crate::board::page_has_keys(&self.focus, window, cx)
        {
            if self.broadcasts.current().is_some() {
                self.all_boards(cx);
            } else {
                self.leave_tour(cx);
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.tab == Tab::Broadcasts && key == "l" && self.toggle_broadcast_engine(cx) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn load_broadcasts(&mut self, cx: &mut Context<Self>) {
        self.broadcasts.load(cx);
    }
}
