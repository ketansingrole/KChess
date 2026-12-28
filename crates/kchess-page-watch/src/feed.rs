use super::*;
use kchess_ui_app::log::ResultExt as _;

const PRESENCE_NAMES_PER_REQUEST: usize = 50;

#[derive(Clone, PartialEq)]
pub(crate) enum Target {
    Channel(String),
    Game(String),
}

impl Target {
    fn contract(&self) -> Result<WatchTarget, kchess_contracts::CoreError> {
        WatchTarget::new(match self {
            Target::Channel(channel) => WatchTargetFields::Channel(channel.clone()),
            Target::Game(id) => WatchTargetFields::Game(id.clone()),
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pending {
    Watch,
    Round,
}

impl WatchPage {
    pub(crate) fn load_channels(&mut self, cx: &mut Context<Self>) {
        let read = self.channel_reads.start();
        self.channels_unanswered = false;
        let channels = cx.global::<AppCore>().lookup(calls::TvChannels {});
        let task = cx.spawn(async move |this, cx| {
            let answer = channels.await;
            this.update(cx, |this, cx| {
                if !this.channel_reads.is_current(read) {
                    return;
                }
                match answer {
                    Ok(channels) => {
                        this.channels_error = None;
                        this.channels = channels
                    }
                    Err(cause) => {
                        this.channels_unanswered = cause.is_unanswered();
                        this.channels_error = Some(kchess_ui_app::loading::failed("watch", &cause))
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.channel_reads.hold(task);
    }

    pub(crate) fn feed_unanswered(&self) -> bool {
        self.target.is_some()
            && self.live.game.frame().is_none()
            && self.live.game.phase() == Some(WatchPhase::Error)
            && matches!(self.failure, Some(ErrorKind::Offline | ErrorKind::TimedOut))
    }

    pub(crate) fn watch_channel(&mut self, channel: String, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::WatchChannel(Some(channel.clone())));
        self.load_more_games(&channel, cx);
        self.watch(Target::Channel(channel), cx);
    }

    pub(crate) fn watch(&mut self, target: Target, cx: &mut Context<Self>) {
        self.forget_player_lookup();
        if self.target.as_ref() != Some(&target) {
            self.games.expanded = false;
        }
        self.target = Some(target.clone());
        self.start_feed(
            Pending::Watch,
            move |core| {
                core.request(calls::build(|| {
                    Ok(calls::Watch {
                        target: target.contract()?,
                    })
                }))
            },
            |_, _| {},
            |this| this.target = None,
            cx,
        );
    }

    pub(crate) fn start_feed<F>(
        &mut self,
        pending: Pending,
        call: impl FnOnce(&AppCore) -> F + 'static,
        started: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        failed: impl FnOnce(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) where
        F: std::future::Future<Output = Result<u64, kchess_contracts::CoreError>> + 'static,
    {
        let epoch = self.epoch.start();
        self.watching.stop();
        self.watching_round.stop();
        self.feed(pending).start();
        self.error = None;
        self.reconnecting = None;
        self.live.game.clear();
        cx.notify();
        let (before, answered) = self.next_feed();
        cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let Ok(asked) = this.update(cx, |_, cx| call(cx.global::<AppCore>())) else {
                return;
            };
            let answer = asked.await;
            drop(answered);
            this.update(cx, |this, cx| {
                if !this.epoch.is_current(epoch) {
                    // gpui-lints: allow(dropped_failure) a superseded start's failure is nobody's
                    if let Ok(session) = answer {
                        stop_watching(Some(session), cx);
                    }
                    return;
                }
                match answer {
                    Ok(session) => {
                        for event in this.feed(pending).follow(session) {
                            this.take(event, cx);
                        }
                        started(this, cx);
                    }
                    Err(cause) => {
                        this.feed(pending).stop();
                        this.error = Some(kchess_ui_app::loading::failed("watch", &cause));
                        failed(this);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn next_feed(&mut self) -> (Option<FeedStarted>, futures::channel::oneshot::Sender<()>) {
        use futures::FutureExt as _;
        let (started, answered) = futures::channel::oneshot::channel::<()>();
        let before = self
            .feed_started
            .replace(answered.map(|_| ()).boxed().shared());
        (before, started)
    }

    pub(crate) fn stop(&mut self, cx: &mut Context<Self>) {
        self.epoch.invalidate();
        stop_watching(self.watching.stop(), cx);
        stop_watching(self.watching_round.stop(), cx);
        self.target = None;
        self.reconnecting = None;
        self.live.game.clear();
        self.clear_chat();
        self.broadcasts.pause_clocks();
        cx.notify();
    }

    fn feed(&mut self, pending: Pending) -> &mut Feed<CoreEvent> {
        match pending {
            Pending::Watch => &mut self.watching,
            Pending::Round => &mut self.watching_round,
        }
    }

    pub(crate) fn receive(&mut self, event: CoreEvent, cx: &mut Context<Self>) {
        let (feed, session) = match &event {
            CoreEvent::WatchFrame(frame) => (&mut self.watching, frame.session),
            CoreEvent::WatchState(state) => (&mut self.watching, state.session),
            CoreEvent::WatchBroadcast(update) => (&mut self.watching_round, update.session),
            _ => return,
        };
        if let Some(event) = feed.admit(session, event) {
            self.take(event, cx);
            cx.notify();
        }
    }

    fn take(&mut self, event: CoreEvent, cx: &mut Context<Self>) {
        match event {
            CoreEvent::WatchFrame(frame) => {
                self.live.set_frame(*frame, cx);
                self.read_chat(cx);
            }
            CoreEvent::WatchState(state) => {
                self.live.game.connection(state.phase, Instant::now());
                self.reconnecting = None;
                if state.phase == WatchPhase::Connecting {
                    self.reconnecting = state.message;
                } else if let Some(message) = state.message {
                    self.error = Some(message);
                }
                self.failure = state.kind;
            }
            CoreEvent::WatchBroadcast(update) => {
                self.reconnecting.clone_from(&update.reconnecting);
                if let Some(error) = self.broadcasts.update(&update)
                    && self.broadcasts.tour.is_some()
                {
                    self.error = Some(error);
                }
                self.engine_games_changed(cx);
            }
            _ => {}
        }
    }

    pub(crate) fn refresh_presence(&mut self, cx: &mut Context<Self>) {
        let names: Vec<String> = crate::accounts::handle(cx)
            .read(cx)
            .tracked()
            .into_iter()
            .map(|friend| friend.username)
            .collect();
        let core = cx.global::<AppCore>().clone();
        self.presence_error = None;
        let turn = self.presence_polls.start();
        for chunk in names.chunks(PRESENCE_NAMES_PER_REQUEST) {
            let presence = core.lookup(calls::build(|| {
                Ok(calls::Presence {
                    usernames: PresenceUsers::new(chunk.to_vec())?,
                })
            }));
            let task = cx.spawn(async move |this, cx| {
                let answer = presence.await;
                this.update(cx, |this, cx| {
                    if !this.presence_polls.is_current(turn) {
                        return;
                    }
                    match answer {
                        Ok(report) => {
                            for (name, entry) in report.users {
                                this.presence.insert(name.to_lowercase(), entry);
                            }
                        }
                        Err(cause) => {
                            this.presence_error =
                                Some(kchess_ui_app::loading::failed("watch", &cause))
                        }
                    }
                    cx.notify();
                })
                .ok();
            });
            self.presence_polls.hold(task);
        }
    }
}

pub(crate) type FeedStarted = futures::future::Shared<futures::future::BoxFuture<'static, ()>>;

pub(crate) fn stop_watching(session: Option<u64>, cx: &mut App) {
    let Some(session) = session else {
        return;
    };
    let stopping = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::StopWatching {
            session: Some(Bounded::new(session)?),
        })
    }));
    cx.background_spawn(async move {
        stopping.await.warn_on_err();
    })
    .detach();
}
