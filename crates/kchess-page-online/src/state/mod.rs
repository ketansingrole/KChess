use crate::loading::{Epoch, Loading};
use kchess_contracts::calls;
use kchess_contracts::check::OptionalAccount;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use futures::FutureExt as _;
use gpui_kit::{App, AppContext as _, Context, Entity, Global, Task};
use kchess_contracts::check::{GameId, OnlineGameOptions, PresenceUsers, Uci, Username};
use kchess_contracts::subscription::{Follow, Followed};
use kchess_contracts::types::{Assistance, Lane, OnlineConnection, OnlinePhase, Resumed};
use kchess_contracts::types::{ChallengeColor, OnlineAction};
use kchess_contracts::types::{
    ChallengeInfo, ChallengeTimeControl, ChatRoom, DeclineReason, LobbyState, NotificationKind,
    OngoingGame, PresenceReport,
};
use kchess_contracts::{CoreError, ErrorKind, Level};
use kchess_domain::online_game::model::{
    Call, ChatEntry, Ctx, Effect, GamePhase, Model, Op, Outcome, Rematch, Reply, View,
};
use kchess_domain::online_game::server::ServerEvent;
use kchess_domain::result::GameResult;
use kchess_domain::training::clock::{ClockState, SetData, format_clock};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_app::log::ResultExt as _;

use kchess_ui_app::core::{AppCore, ClientEvent, CoreEvent};
use kchess_ui_board::game::surface::Faces;

mod assistance;
mod challenges;
pub use assistance::*;
pub use challenges::*;

pub(crate) const PRESENCE_EVERY: Duration = Duration::from_secs(5);
const LATENCY_KEPT: usize = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Checking,
    Idle,
    Seeking,
    Playing,
    Finished,
    Disconnected,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub minutes: f64,
    pub increment: f64,
    pub target: String,
    pub color: ChallengeColor,
    pub rated: bool,
    pub variant: Variant,
    pub correspondence: bool,
    pub days: f64,
    pub computer: bool,
    pub level: u8,
}

impl Default for Form {
    fn default() -> Form {
        Form {
            minutes: 15.,
            increment: 10.,
            target: String::new(),
            color: ChallengeColor::Random,
            rated: false,
            variant: Variant::Standard,
            correspondence: false,
            days: 3.,
            computer: false,
            level: 3,
        }
    }
}

pub(crate) fn now() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.
}

fn log(message: &str) {
    crate::log::write(Level::Warn, "online-game", message);
}

pub fn notice(cx: &mut App, text: impl Into<gpui_kit::SharedString>) {
    let text = text.into();
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) {
            window
                .update(cx, |_, window, cx| window.push_notice(text, cx))
                .ok();
        }
    });
}

pub struct OnlineState {
    phase: Phase,
    model: Model,
    clock: ClockState,
    pub view_ply: Option<usize>,
    pub flipped: bool,
    pub form: Form,
    pub presence: Option<PresenceReport>,
    pub latency: Vec<f64>,
    pub move_ack: Option<f64>,
    presence_epoch: Epoch,
    presence_pending: bool,
    pub busy: bool,
    pub challenges: Vec<ChallengeInfo>,
    challenge_reads: Epoch,
    opened_challenges: Vec<ChallengeInfo>,
    stay_connected_turns: Epoch,
    pub lobby: Option<LobbyState>,
    pub ongoing: Vec<OngoingGame>,
    pub ongoing_loaded: bool,
    pub ongoing_loading: Loading,
    pub failure: Option<ErrorKind>,
    failed_state: Option<OnlineConnection>,
    lost: Option<String>,
    alerted: Option<String>,
    pub busy_challenge: String,
    turns: std::collections::HashMap<String, bool>,
    _ticker: Option<Task<()>>,
    ticked: Faces<([String; 2], [Option<i64>; 2])>,
    _presence: Option<Task<()>>,
    _ongoing_poll: Option<Task<()>>,
    resumes: u64,
    pub assistance: Assistance,
    assistance_reports: u64,
    reports: Reports,
}

pub const LEGACY: &str = "KCHESS_ONLINE_LEGACY";

enum Reports {
    Each,
    Followed(Follow<Option<OnlineConnection>>),
}

impl OnlineState {
    #[cfg(any(test, feature = "test-support"))]
    pub fn state_epoch(&self) -> kchess_domain::online_game::connection::ConnectionEpoch {
        self.model.state_epoch
    }

    pub(crate) fn busy_with_game(&self) -> bool {
        match self.phase {
            Phase::Playing | Phase::Seeking => true,
            Phase::Disconnected => !self.id().is_empty(),
            _ => false,
        }
    }

    #[doc(hidden)]
    pub fn model(&self) -> &Model {
        &self.model
    }

    fn alert_if_lost(&mut self, report: &OnlineConnection, cx: &mut Context<Self>) {
        let lost = matches!(
            report.phase,
            OnlinePhase::Disconnected | OnlinePhase::AuthRequired
        );
        if !lost {
            self.alerted = None;
            self.lost = None;
            return;
        }
        let game = report.game_id.as_str();
        if game.is_empty() || game != self.id() || self.alerted.as_deref() == Some(game) {
            return;
        }
        self.lost = Some(game.to_string());
        cx.defer(|cx| {
            if let Some(window) = cx.active_window().or_else(|| cx.windows().first().copied()) {
                window
                    .update(cx, |_, window, cx| crate::game::connection_lost(window, cx))
                    .ok();
            }
        });
    }

    #[doc(hidden)]
    pub fn id(&self) -> &str {
        &self.model.online_id
    }

    pub(crate) fn mark_alerted(&mut self) -> bool {
        if self.id().is_empty()
            || self.lost.as_deref() != Some(self.id())
            || self.alerted.as_deref() == Some(self.id())
        {
            return false;
        }
        self.alerted = Some(self.id().to_string());
        true
    }

    #[doc(hidden)]
    pub fn account(&self) -> &str {
        &self.model.online_account
    }

    pub fn moves(&self) -> Vec<String> {
        self.model.online_moves.clone()
    }

    pub fn setup(&self) -> &Setup {
        &self.model.online_setup
    }

    pub fn color(&self) -> shakmaty::Color {
        self.model.online_color
    }

    pub(crate) fn orientation(&self) -> shakmaty::Color {
        if self.flipped {
            !self.color()
        } else {
            self.color()
        }
    }

    pub(crate) fn ply(&self) -> usize {
        let count = self.moves().len();
        self.view_ply.unwrap_or(count).min(count)
    }

    pub(crate) fn view_ply(&mut self, ply: usize, cx: &mut Context<Self>) {
        let count = self.moves().len();
        let ply = ply.min(count);
        self.view_ply = (ply < count).then_some(ply);
        cx.notify();
    }

    pub fn live_game_on(&self) -> bool {
        let on = match self.phase {
            Phase::Playing => true,
            Phase::Disconnected => !self.id().is_empty(),
            _ => false,
        };
        on && !self.correspondence()
    }

    pub(crate) fn view(&self) -> View {
        self.model.view()
    }

    #[doc(hidden)]
    pub fn correspondence(&self) -> bool {
        self.model.correspondence()
    }

    pub(crate) fn remaining(&self, color: &str) -> f64 {
        self.clock.remaining(color, now())
    }

    pub(crate) fn clock_running(&self) -> Option<&str> {
        self.clock.ticking.as_deref()
    }

    pub(crate) fn clock_text(&self, color: &str) -> String {
        format_clock(self.remaining(color))
    }

    fn context(cx: &App) -> Ctx {
        let accounts = crate::accounts::handle(cx).read(cx);
        let chat = !accounts.kid_mode(cx)
            && cx
                .try_global::<crate::settings::SettingsHandle>()
                .is_none_or(|settings| settings.0.read(cx).settings.core.online_chat);
        Ctx {
            now: now(),
            active_account: accounts.active(cx).unwrap_or_default(),
            chat_enabled: chat,
        }
    }

    fn transition(
        &mut self,
        step: impl FnOnce(&mut Model, &Ctx) -> Outcome,
        cause: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Outcome {
        let ctx = Self::context(cx);
        let berserked = self.model.berserked;
        let outcome = step(&mut self.model, &ctx);
        if !berserked && self.model.berserked {
            crate::sound::play(crate::sound::Sound::Berserk, cx);
        }
        self.sync_phase(cx);
        for effect in &outcome.effects {
            self.run(effect, cause, cx);
        }
        cx.notify();
        outcome
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    fn sync_phase(&mut self, cx: &mut Context<Self>) {
        let before = self.phase;
        self.phase = match self.model.online_phase {
            GamePhase::Seeking => Phase::Seeking,
            GamePhase::Playing => Phase::Playing,
            GamePhase::Finished => Phase::Finished,
            GamePhase::Disconnected => Phase::Disconnected,
            GamePhase::Idle if self.model.checking => Phase::Checking,
            GamePhase::Idle => Phase::Idle,
        };
        if before == self.phase {
            return;
        }
        self.presence_epoch.invalidate();
        if self.phase == Phase::Playing {
            self.start_ticking(cx);
            self.poll_presence(cx);
        } else {
            self._ticker = None;
            self._presence = None;
            self.presence = None;
            self.latency.clear();
            self.move_ack = None;
        }
        if before == Phase::Playing && self.phase == Phase::Finished {
            let sound = (self.model.online_result)
                .and_then(GameResult::outcome)
                .map_or(crate::sound::Sound::GenericNotify, |outcome| {
                    crate::sound::Sound::ending(outcome, Some(self.model.online_color))
                });
            crate::sound::play(sound, cx);
        }
    }

    fn run(&mut self, effect: &Effect, cause: Option<&str>, cx: &mut Context<Self>) {
        match effect {
            Effect::Warn { message } => log(&format!("{message} {}", cause.unwrap_or_default())),
            Effect::Notify { kind, title, body } => {
                crate::host::desktop(*kind, &text::said(title), &text::said(body), cx);
            }
            Effect::Moved { san } => crate::sound::move_sound_in(
                san.as_deref().unwrap_or_default(),
                self.model.online_setup.variant,
                cx,
            ),
            Effect::ResetView => {
                self.view_ply = None;
                self.flipped = false;
                self.presence = None;
            }
            Effect::ConnectionChanged => self.presence_epoch.invalidate(),
            Effect::MoveAcknowledged { ms } => self.move_ack = Some(*ms),
            Effect::Failed => {
                if let Some(cause) = cause {
                    notice(cx, cause.to_string());
                }
            }
            Effect::ClockPause => self.clock.pause(now()),
            Effect::ClockSet {
                white,
                black,
                ticking,
                initial_seconds,
            } => {
                let data = SetData {
                    white: *white,
                    black: *black,
                    ticking: ticking.map(str::to_string),
                    initial_seconds: *initial_seconds,
                    delay_centis: None,
                };
                self.clock.set(&data, now());
            }
            Effect::LoadChat { id } => self.perform(Op::Chat(id.clone()), cx).detach(),
        }
    }

    pub(crate) fn perform(&mut self, op: Op, cx: &mut Context<Self>) -> Task<Option<bool>> {
        let begun = self.transition(|model, ctx| model.begin(op, ctx), None, cx);
        self.make_call(begun, cx)
    }

    fn make_call(&mut self, outcome: Outcome, cx: &mut Context<Self>) -> Task<Option<bool>> {
        let (Some(call), Some(pending)) = (outcome.call, outcome.pending) else {
            return Task::ready(outcome.ret);
        };
        let core = cx.global::<AppCore>();
        let done = |_| Reply::Done;
        let call = match call {
            Call::StartOnline(options) => {
                let request = OnlineGameOptions::new(options)
                    .map(|options| core.request(calls::StartOnline { options }));
                reply(async move { request?.await }, |started| Reply::Started {
                    challenge: started.url.is_some_and(|url| !url.is_empty()),
                })
            }
            Call::CancelOnline => reply(core.request(calls::CancelOnline {}), done),
            Call::ResumeOnline => reply(core.request(calls::ResumeOnline {}), Reply::Resumed),
            Call::OpenGame { account, id } => reply(
                core.request(calls::build(|| {
                    Ok(calls::OpenGame {
                        account: Username::new(account)?,
                        id: GameId::new(id)?,
                    })
                })),
                done,
            ),
            Call::PlayOnline { id, uci, after } => reply(
                core.request(calls::build(|| {
                    Ok(calls::PlayOnline {
                        id: GameId::new(id)?,
                        r#move: Uci::new(uci)?,
                        after: Some(after),
                    })
                })),
                done,
            ),
            Call::OnlineAction { id, action } => reply(
                core.request(calls::build(|| {
                    Ok(calls::OnlineAction {
                        id: GameId::new(id)?,
                        action,
                    })
                })),
                done,
            ),
            Call::OnlineChat { id } => reply(
                core.request(calls::build(|| {
                    Ok(calls::OnlineChat {
                        id: GameId::new(id)?,
                    })
                })),
                |lines| {
                    Reply::Chat(
                        lines
                            .into_iter()
                            .map(|line| ChatEntry {
                                user: Some(line.user),
                                text: Some(line.text),
                                room: line.room,
                            })
                            .collect(),
                    )
                },
            ),
        };
        cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                let (reply, cause) = match answer {
                    Ok(reply) => (reply, None),
                    Err(error) => (
                        Reply::Failed,
                        Some(kchess_ui_app::loading::failure("online-game", &error)),
                    ),
                };
                let settled = this.transition(
                    |model, ctx| model.settle(&pending, reply, ctx),
                    cause.as_deref(),
                    cx,
                );
                if settled.rethrow
                    && let Some(cause) = cause
                {
                    notice(cx, cause);
                }
                settled.ret
            })
            .unwrap_or(None)
        })
    }

    fn run_busy(&mut self, op: Op, cx: &mut Context<Self>) -> Task<Option<bool>> {
        self.busy = true;
        cx.notify();
        let task = self.perform(op, cx);
        cx.spawn(async move |this, cx| {
            let value = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                cx.notify();
            })
            .ok();
            value
        })
    }

    pub(crate) fn seek(
        &mut self,
        minutes: f64,
        increment: f64,
        rated: bool,
        cx: &mut Context<Self>,
    ) {
        let form = &mut self.form;
        form.minutes = minutes;
        form.increment = increment;
        form.rated = rated;
        form.color = ChallengeColor::Random;
        form.target.clear();
        form.computer = false;
        form.correspondence = false;
        self.start(None, cx);
    }

    pub(crate) fn start(&mut self, rematch: Option<Rematch>, cx: &mut Context<Self>) {
        let form = self.form.clone();
        let correspondence = match &rematch {
            Some(rematch) => rematch.days.is_some(),
            None => form.correspondence,
        };
        let account = if rematch.is_some() && !self.account().is_empty() {
            self.account().to_string()
        } else {
            crate::accounts::handle(cx)
                .read(cx)
                .active(cx)
                .unwrap_or_default()
        };
        let mut wanted = Wanted {
            minutes: form.minutes,
            increment: form.increment,
            color: form.color,
            rated: form.rated,
            days: None,
            variant: None,
            fen: None,
            target: None,
            account: None,
            ai_level: None,
        };
        if form.computer && rematch.is_none() {
            wanted.ai_level = Some(form.level);
            wanted.rated = false;
        } else if !form.target.trim().is_empty() {
            wanted.target = Some(form.target.trim().to_string());
        }
        if !account.is_empty() {
            wanted.account = Some(account);
        }
        if form.variant != Variant::Standard {
            wanted.variant = Some(form.variant);
        }
        if correspondence && rematch.is_none() {
            wanted.days = Some(form.days);
        }
        if let Some(rematch) = rematch {
            wanted.rematch(rematch);
        }
        let options = match typed::<OnlineGameOptions>(&wanted) {
            Ok(options) => options.into_options(),
            Err(refused) => {
                notice(cx, kchess_ui_app::loading::failure("online-game", &refused));
                return;
            }
        };
        let target = options.target.clone();
        let computer = options.ai_level.is_some();
        let started = self.run_busy(Op::Start(options), cx);
        cx.spawn(async move |_, cx| {
            let started = started.await;
            if started == Some(true) && correspondence {
                cx.update(|cx| notice(cx, correspondence_started(target, computer)));
            }
        })
        .detach();
    }

    pub(crate) fn stop(&mut self, cx: &mut Context<Self>) {
        self.view_ply = None;
        self.perform(Op::Stop, cx).detach();
    }

    pub(crate) fn rematch(&mut self, cx: &mut Context<Self>) {
        if let Some(options) = self.view().rematch {
            self.start(Some(options), cx);
        }
    }

    pub(crate) fn new_opponent_form(&self) -> Option<Form> {
        let options = self.view().rematch?;
        if options.days.is_some() || options.fen.is_some() {
            return None;
        }
        Some(Form {
            minutes: options.minutes?,
            increment: options.increment.unwrap_or_default(),
            target: String::new(),
            color: ChallengeColor::Random,
            rated: options.rated,
            variant: options.variant.unwrap_or_default(),
            correspondence: false,
            days: self.form.days,
            computer: false,
            level: self.form.level,
        })
    }

    pub(crate) fn new_opponent(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.new_opponent_form() else {
            return;
        };
        let kept = std::mem::replace(&mut self.form, form);
        self.start(None, cx);
        self.form = kept;
    }

    pub(crate) fn reconnect(&mut self, cx: &mut Context<Self>) {
        self.run_busy(Op::Reconnect, cx).detach();
    }

    pub fn open(&mut self, account: &str, id: &str, cx: &mut Context<Self>) {
        let op = Op::Open {
            account: account.to_string(),
            id: id.to_string(),
        };
        self.run_busy(op, cx).detach();
    }

    pub(crate) fn play(&mut self, uci: String, cx: &mut Context<Self>) {
        self.perform(Op::Move(uci), cx).detach();
    }

    pub(crate) fn action(&mut self, action: OnlineAction, cx: &mut Context<Self>) {
        self.perform(Op::Action(action), cx).detach();
    }

    pub(crate) fn send_chat(
        &mut self,
        text: String,
        room: ChatRoom,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let id = self.id().to_string();
        if id.is_empty() || text.trim().is_empty() {
            return Task::ready(false);
        }
        let call = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::SendChat {
                id: GameId::new(id)?,
                room,
                text: kchess_contracts::check::ChatText::new(text.trim().to_string())?,
            })
        }));
        cx.spawn(async move |_, cx| match call.await {
            Ok(_) => true,
            Err(cause) => {
                cx.update(|cx| notice(cx, kchess_ui_app::loading::failure("online-game", &cause)));
                false
            }
        })
    }

    fn prepare_for_game(&mut self, account: &str, id: &str) {
        self.model
            .preparing(account, id, text::online::STARTING_THE_GAME.into());
    }

    fn start_ticking(&mut self, cx: &mut Context<Self>) {
        self._ticker = Some(crate::timer::every(crate::timer::TICK, cx, |this, cx| {
            this.tick(cx);
            true
        }));
        self._presence = Some(crate::timer::every(PRESENCE_EVERY, cx, |this, cx| {
            this.poll_presence(cx);
            true
        }));
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        if self.phase != Phase::Playing {
            return;
        }
        if self.model.online_clock_config.is_some()
            && let Some(turn) = self.clock_running().map(str::to_string)
            && self.clock.low_time_alert(&turn, now())
        {
            crate::sound::play(crate::sound::Sound::LowTime, cx);
            let mine = kchess_domain::color::name(self.model.online_color) == turn;
            if mine {
                let left = self.clock_text(&turn);
                let opponent = &text::said(&self.model.online_opponent);
                crate::host::desktop(
                    NotificationKind::LowTime,
                    text::online::LOW_ON_TIME.as_str(),
                    &text::online::left_against(&left, opponent),
                    cx,
                );
            }
        }
        let now = now();
        let seconds_until =
            |at: Option<f64>| at.map(|at| ((at - now) / 1000.).ceil().max(0.) as i64);
        let shown = (
            [self.clock_text("white"), self.clock_text("black")],
            [
                seconds_until(self.model.first_move_by),
                seconds_until(self.model.claim_at),
            ],
        );
        if self.ticked.changed(shown) {
            cx.notify();
        }
    }

    fn poll_presence(&mut self, cx: &mut Context<Self>) {
        let me = if self.account().is_empty() {
            crate::accounts::handle(cx)
                .read(cx)
                .active(cx)
                .unwrap_or_default()
        } else {
            self.account().to_string()
        };
        if self.presence_pending
            || self.phase != Phase::Playing
            || me.is_empty()
            || self.correspondence()
        {
            return;
        }
        let opponent = self.model.opponent_id.clone();
        let ids = if opponent.is_empty() {
            PresenceUsers::new([me])
        } else {
            PresenceUsers::new([me, opponent])
        };
        let epoch = self.presence_epoch.current();
        self.presence_pending = true;
        let call = cx
            .global::<AppCore>()
            .request(ids.map(|usernames| calls::Presence { usernames }));
        cx.spawn(async move |this, cx| {
            let answer = call.await;
            this.update(cx, |this, cx| {
                this.presence_pending = false;
                if !this.presence_epoch.is_current(epoch) || this.phase != Phase::Playing {
                    return;
                }
                // gpui-lints: allow(dropped_failure) a missed poll keeps the last reading and a later one recovers; logging each would fill the log while offline
                if let Ok(report) = answer {
                    this.latency.push(report.latency_ms as f64);
                    if this.latency.len() > LATENCY_KEPT {
                        this.latency.remove(0);
                    }
                    this.presence = Some(report);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    #[doc(hidden)]
    pub fn receive(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        match event {
            CoreEvent::OnlineEvent(event) => {
                let started = match event {
                    ServerEvent::GameStart { game } => Some(game.clone().unwrap_or_default()),
                    _ => None,
                };
                self.transition(|model, ctx| model.event(event, ctx), None, cx);
                let Some(game) = started else {
                    return;
                };
                if let Some(failed) = self.failed_state.clone()
                    && game.game_id.as_ref() == Some(&failed.game_id)
                {
                    self.transition(|model, ctx| model.connection(&failed, ctx), None, cx);
                }
                if !game.correspondence() && game.board_compatible() {
                    cx.defer(|cx| {
                        if let Some(window) =
                            cx.active_window().or_else(|| cx.windows().first().copied())
                        {
                            window
                                .update(cx, |_, window, cx| {
                                    kchess_ui_nav::shell::open(
                                        kchess_ui_nav::page::Page::Online,
                                        window,
                                        cx,
                                    )
                                })
                                .ok();
                        }
                    });
                }
            }
            CoreEvent::OnlineState(report) if matches!(self.reports, Reports::Each) => {
                self.reported(report, cx)
            }
            CoreEvent::OnlineRevised(revised) => {
                let revised = revised.clone();
                self.followed(|follow| follow.revised(revised), cx)
            }
            CoreEvent::Assistance(assistance) => {
                self.assistance_reports += 1;
                self.assistance = *assistance;
                cx.notify();
            }
            CoreEvent::OnlineRechecked(found) => self.checked(Ok(found.clone()), cx),
            CoreEvent::OnlineError(message) => notice(cx, text::said(message)),
            CoreEvent::OnlineLobby(lobby) => {
                self.lobby = Some(lobby.clone());
                cx.notify();
            }
            CoreEvent::OngoingChanged(()) => self.refresh_ongoing(cx),
            CoreEvent::ChallengesUpdate(challenges) => {
                self.challenge_reads.invalidate();
                self.set_challenges(challenges.clone());
                cx.notify();
            }
            CoreEvent::ChallengeReceived(challenge) => {
                let challenge = ChallengeInfo::clone(challenge);
                if challenge.direction != kchess_contracts::types::ChallengeDirection::In {
                    return;
                }
                let (title, body) = challenge_alert(&challenge);
                let id = challenge.id.clone();
                if !self.challenges.iter().any(|known| known.id == challenge.id) {
                    self.challenge_reads.invalidate();
                    self.challenges.push(challenge);
                    cx.notify();
                }
                crate::host::challenge(&id, &title, &body, cx);
            }
            _ => {}
        }
    }
}

#[derive(Clone)]
pub struct OnlineHandle(pub Entity<OnlineState>);

impl Global for OnlineHandle {}

pub fn handle(cx: &App) -> Entity<OnlineState> {
    cx.global::<OnlineHandle>().0.clone()
}

pub fn live_game_on(cx: &App) -> bool {
    match kchess_ui_app::online_game::facts(cx) {
        Some(facts) => facts.live(),
        None => handle(cx).read(cx).live_game_on(),
    }
}

pub fn my_move(cx: &App) -> bool {
    match kchess_ui_app::online_game::facts(cx) {
        Some(facts) => facts.my_move(),
        None => {
            let online = handle(cx).read(cx);
            online.phase() == Phase::Playing
                && kchess_ui_board::game::view::turn(
                    kchess_ui_board::game::view::position_at(
                        online.setup(),
                        &online.moves(),
                        usize::MAX,
                    )
                    .as_ref(),
                ) == online.color()
        }
    }
}

pub use crate::accounts::set_active_account;

fn tell_live_game(state: &Entity<OnlineState>, cx: &mut App) {
    let state = state.read(cx);
    let (pause, busy) = (state.pause(), state.busy_with_game());
    kchess_ui_board::live_game::handle(cx).update(cx, |live, cx| live.set(pause, busy, cx));
}

pub fn init(cx: &mut App) {
    let state = cx.new(|cx| {
        let mut state = OnlineState {
            phase: Phase::Checking,
            model: Model::starting(),
            clock: ClockState::initial(),
            view_ply: None,
            flipped: false,
            form: Form::default(),
            presence: None,
            latency: Vec::new(),
            move_ack: None,
            presence_epoch: Epoch::default(),
            presence_pending: false,
            busy: false,
            challenges: Vec::new(),
            challenge_reads: Epoch::default(),
            opened_challenges: Vec::new(),
            stay_connected_turns: Epoch::default(),
            lobby: None,
            ongoing: Vec::new(),
            ongoing_loaded: false,
            ongoing_loading: Loading::default(),
            failure: None,
            failed_state: None,
            lost: None,
            alerted: None,
            busy_challenge: String::new(),
            turns: std::collections::HashMap::new(),
            _ticker: None,
            ticked: Faces::default(),
            _presence: None,
            _ongoing_poll: None,
            resumes: 0,
            assistance: Assistance::Unverified,
            assistance_reports: 0,
            reports: if kchess_host::env::var_os(LEGACY).is_some() {
                Reports::Each
            } else {
                Reports::Followed(Follow::new())
            },
        };
        state.watch(cx);
        state.read_assistance(cx);
        state.transition(Model::checking, None, cx);
        state
    });
    cx.set_global(OnlineHandle(state.clone()));
    kchess_ui_board::live_game::init(cx);
    tell_live_game(&state, cx);
    cx.observe(&state, |state, cx| tell_live_game(&state, cx))
        .detach();
    cx.subscribe(
        &kchess_ui_board::live_game::handle(cx),
        |_, _: &kchess_ui_board::live_game::CheckAgain, cx| check_again(cx),
    )
    .detach();
    let events = cx.global::<AppCore>().events.clone();
    cx.subscribe(&events, {
        let state = state.clone();
        move |_, event: &ClientEvent, cx| {
            if let Some(event) = event.core() {
                state.update(cx, |state, cx| state.receive(event, cx));
            }
        }
    })
    .detach();
    cx.subscribe(&events, {
        let state = state.clone();
        move |_, event: &ClientEvent, cx| {
            if *event != ClientEvent::Reconnected {
                return;
            }
            state.update(cx, |state, cx| {
                if let Reports::Followed(follow) = &mut state.reports {
                    follow.reset();
                }
                state.watch(cx);
                state.transition(Model::reconnected, None, cx);
                state.read_assistance(cx);
            });
            resume(state.clone(), cx);
        }
    })
    .detach();
    resume(state, cx);
}

pub fn account_connected(cx: &mut App) {
    let state = handle(cx);
    let phase = state.read(cx).model.online_phase;
    if !matches!(phase, GamePhase::Playing | GamePhase::Seeking) {
        state.update(cx, |state, cx| {
            state.transition(Model::checking, None, cx);
        });
        resume_quietly(state, true, cx);
    }
}

fn resume(state: Entity<OnlineState>, cx: &mut App) {
    resume_quietly(state, false, cx);
}

fn resume_quietly(state: Entity<OnlineState>, quiet_first: bool, cx: &mut App) {
    let attempt = state.update(cx, |state, _| {
        state.resumes += 1;
        state.resumes
    });
    let core = cx.global::<AppCore>().clone();
    let resume = async move {
        if quiet_first {
            core.request(calls::build(|| {
                Ok(calls::StayConnected {
                    account: OptionalAccount::new(String::new())?,
                })
            }))
            .await
            .warn_on_err();
        }
        core.request(calls::ResumeOnline {}).await
    };
    cx.spawn(async move |cx| {
        let resumed = resume.await;
        state.update(cx, |state, cx| {
            if state.resumes == attempt {
                state.checked(resumed, cx);
            }
        });
    })
    .detach();
}

impl OnlineState {
    fn reported(&mut self, report: &OnlineConnection, cx: &mut Context<Self>) {
        let kind = report.kind;
        if report.lane == Lane::Game {
            self.failed_state = kind.is_some().then(|| report.clone());
            self.failure = kind;
        } else if kind.is_some() {
            self.failure = kind;
        }
        self.transition(|model, ctx| model.connection(report, ctx), None, cx);
        if report.lane == Lane::Game {
            self.alert_if_lost(report, cx);
        }
    }

    fn followed(
        &mut self,
        step: impl FnOnce(&mut Follow<Option<OnlineConnection>>) -> Followed,
        cx: &mut Context<Self>,
    ) {
        let Reports::Followed(follow) = &mut self.reports else {
            return;
        };
        match step(follow) {
            Followed::Changed => {
                if let Some(Some(report)) = follow.value().cloned() {
                    self.reported(&report, cx);
                }
            }
            Followed::Resync => self.watch(cx),
            Followed::Unchanged => {}
        }
    }

    fn watch(&mut self, cx: &mut Context<Self>) {
        let Reports::Followed(follow) = &mut self.reports else {
            return;
        };
        follow.subscribing();
        let asked = cx.global::<AppCore>().request(calls::WatchOnline {});
        cx.spawn(async move |this, cx| {
            if let Some(snapshot) = asked.await.warn_on_err() {
                this.update(cx, |state, cx| {
                    state.followed(|follow| follow.snapshot(snapshot), cx)
                })
                .ok();
            }
        })
        .detach();
    }

    fn checked(&mut self, resumed: Result<Option<Resumed>, CoreError>, cx: &mut Context<Self>) {
        let reply = match resumed {
            Ok(found) => {
                if let Some(game) = &found {
                    set_active_account(&game.account, cx);
                }
                Reply::Resumed(found)
            }
            Err(cause) => {
                log(&format!("resuming online game failed: {cause:#}"));
                Reply::Failed
            }
        };
        let checked = self.transition(|model, ctx| model.checked(reply, ctx), None, cx);
        self.make_call(checked, cx).detach();
        self.load_challenges(cx);
        self.stay_connected(cx);
        self.refresh_ongoing(cx);
        self.start_polling_ongoing(cx);
        cx.notify();
    }
}

fn typed<T: serde::de::DeserializeOwned>(sent: &impl serde::Serialize) -> Result<T, CoreError> {
    let sent = serde_json::to_value(sent)
        .map_err(|cause| CoreError::wrap(text::online::COULD_NOT_CHECK_THE_GAME, cause))?;
    kchess_contracts::check::check(sent).map_err(CoreError::new)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Wanted {
    minutes: f64,
    increment: f64,
    color: ChallengeColor,
    rated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    days: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    variant: Option<Variant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fen: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ai_level: Option<u8>,
}

impl Wanted {
    fn rematch(&mut self, rematch: Rematch) {
        self.target = Some(rematch.target);
        self.account = Some(rematch.account);
        self.color = match rematch.color {
            shakmaty::Color::White => ChallengeColor::White,
            shakmaty::Color::Black => ChallengeColor::Black,
        };
        self.rated = rematch.rated;
        self.minutes = rematch.minutes.unwrap_or(self.minutes);
        self.increment = rematch.increment.unwrap_or(self.increment);
        self.days = rematch.days.or(self.days);
        self.variant = rematch.variant.or(self.variant);
        self.fen = rematch.fen.or(self.fen.take());
    }
}

fn is_your_move_now(game: &OngoingGame, before: Option<bool>, playing: &str) -> bool {
    game.correspondence() && game.is_my_turn && before == Some(false) && game.game_id != playing
}

fn reply<T: 'static>(
    call: impl Future<Output = Result<T, CoreError>> + 'static,
    read: impl FnOnce(T) -> Reply + 'static,
) -> futures::future::LocalBoxFuture<'static, Result<Reply, CoreError>> {
    call.map(|answer| answer.map(read)).boxed_local()
}

fn correspondence_started(target: Option<String>, computer: bool) -> String {
    match target {
        _ if computer => text::online::CORRESPONDENCE_GAME_AGAINST_LICHESS_AI_STARTED.into(),
        Some(target) => text::online::correspondence_challenge_sent_to_it_appears(&target),
        None => text::online::CORRESPONDENCE_SEEK_CREATED_ON_LICHESS_IT.into(),
    }
}

#[cfg(test)]
mod tests;
