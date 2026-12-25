use crate::loading::{Epoch, Loading};
use kchess_contracts::calls;
use kchess_contracts::check::OptionalAccount;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui_kit::{App, AppContext as _, Context, Entity, Global, Task};
use kchess_contracts::check::{GameId, OnlineGameOptions, PresenceUsers, Uci, Username};
use kchess_contracts::types::{Assistance, OnlineConnection, Resumed};
use kchess_contracts::types::{ChallengeColor, OnlineAction, OnlineOptions};
use kchess_contracts::types::{
    ChallengeInfo, ChallengeTimeControl, ChatRoom, DeclineReason, LobbyState, NotificationKind,
    OngoingGame, PresenceReport,
};
use kchess_contracts::{CoreError, Level};
use kchess_domain::online_game::chat::{Chat, ChatEntry};
use kchess_domain::online_game::facts::Watched;
use kchess_domain::online_game::model::{
    Call, Effect, GameFacts, GamePhase, Left, Op, Rematch, Reply,
};
use kchess_domain::result::GameResult;
use kchess_domain::training::clock::{ClockState, SetData, format_clock};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_app::log::ResultExt as _;

use kchess_ui_app::core::{AppCore, ClientEvent, CoreEvent};
use kchess_ui_board::game::surface::Faces;

mod asking;
mod assistance;
mod challenges;
mod following;
mod legacy;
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

impl Form {
    fn asked(options: &OnlineOptions) -> Form {
        let own = Form::default();
        Form {
            minutes: options.minutes.into(),
            increment: options.increment.into(),
            target: options.target.clone().unwrap_or_default(),
            color: options.color,
            rated: options.rated,
            variant: options.variant.unwrap_or_default(),
            correspondence: options.days.is_some(),
            days: options.days.map_or(own.days, f64::from),
            computer: options.ai_level.is_some(),
            level: options.ai_level.unwrap_or(own.level),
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
        if let Some(window) = kchess_ui_app::main_window::active_or_main(cx) {
            window
                .update(cx, |_, window, cx| window.push_notice(text, cx))
                .ok();
        }
    });
}

pub struct OnlineState {
    phase: Phase,
    watched: Watched,
    synced: Option<u64>,
    legacy: Option<legacy::OwnModel>,
    chat: Chat,
    clock: ClockState,
    pub(crate) first_move_by: Option<f64>,
    pub(crate) claim_at: Option<f64>,
    asks: Epoch,
    opening: Option<Left>,
    sought: Option<Form>,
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
}

impl OnlineState {
    pub(crate) fn busy_with_game(&self) -> bool {
        match self.phase {
            Phase::Playing | Phase::Seeking => true,
            Phase::Disconnected => !self.id().is_empty(),
            _ => false,
        }
    }

    #[doc(hidden)]
    pub fn game(&self) -> &GameFacts {
        self.watched.facts()
    }

    pub(crate) fn chat(&self) -> &[ChatEntry] {
        &self.chat
    }

    pub(crate) fn sought(&self) -> Option<&Form> {
        self.sought.as_ref()
    }

    fn alert_if_lost(&mut self, cx: &mut Context<Self>) {
        if !self.game().lost {
            self.alerted = None;
            self.lost = None;
            return;
        }
        let game = self.id().to_string();
        if self.alerted.as_ref() == Some(&game) {
            return;
        }
        self.lost = Some(game);
        cx.defer(|cx| {
            if let Some(window) = kchess_ui_app::main_window::active_or_main(cx) {
                window
                    .update(cx, |_, window, cx| crate::game::connection_lost(window, cx))
                    .ok();
            }
        });
    }

    #[doc(hidden)]
    pub fn id(&self) -> &str {
        &self.game().id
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
        &self.game().account
    }

    pub fn moves(&self) -> Vec<String> {
        self.game().moves.clone()
    }

    pub fn setup(&self) -> &Setup {
        &self.game().setup
    }

    pub fn color(&self) -> shakmaty::Color {
        self.game().color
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
        self.game().live()
    }

    #[doc(hidden)]
    pub fn correspondence(&self) -> bool {
        self.game().correspondence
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
        form.variant = Variant::Standard;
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
        if let Some(options) = self.game().rematch() {
            self.start(Some(options), cx);
        }
    }

    pub(crate) fn new_opponent_form(&self) -> Option<Form> {
        let options = self.game().rematch()?;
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
        if self.game().clock_config.is_some()
            && let Some(turn) = self.clock_running().map(str::to_string)
            && self.clock.low_time_alert(&turn, now())
        {
            crate::sound::play(crate::sound::Sound::LowTime, cx);
            let mine = kchess_domain::color::name(self.color()) == turn;
            if mine {
                let left = self.clock_text(&turn);
                let opponent = &text::said(&self.game().opponent);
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
                seconds_until(self.first_move_by),
                seconds_until(self.claim_at),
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
        let opponent = self.game().opponent_id.clone();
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
            CoreEvent::OnlineEvent(_)
            | CoreEvent::OnlineRevised(_)
            | CoreEvent::OnlineGameRevised(_) => self.follow(event, cx),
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
            watched: Watched::starting(),
            synced: None,
            legacy: kchess_ui_app::online_game::handle(cx)
                .is_none()
                .then(legacy::OwnModel::new),
            chat: Chat::default(),
            clock: ClockState::initial(),
            first_move_by: None,
            claim_at: None,
            asks: Epoch::default(),
            opening: None,
            sought: None,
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
        };
        state.read_assistance(cx);
        state.begin_following(cx);
        state
    });
    cx.set_global(OnlineHandle(state.clone()));
    if let Some(game) = kchess_ui_app::online_game::handle(cx) {
        let state = state.clone();
        cx.observe(&game, move |_, cx| {
            state.update(cx, |state, cx| state.sync(cx));
        })
        .detach();
    }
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
                state.cut_off(cx);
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
    let phase = state.read(cx).game().phase;
    if !matches!(phase, GamePhase::Playing | GamePhase::Seeking) {
        state.update(cx, |state, cx| state.check_begun(cx));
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
        self.check_answered(reply, cx);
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
        self.variant = rematch.variant;
        self.fen = rematch.fen.or(self.fen.take());
    }
}

fn is_your_move_now(game: &OngoingGame, before: Option<bool>, playing: &str) -> bool {
    game.correspondence() && game.is_my_turn && before == Some(false) && game.game_id != playing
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
