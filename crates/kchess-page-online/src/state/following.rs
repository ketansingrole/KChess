use kchess_domain::online_game::server::{ChatLine, ServerEvent};

use super::*;

impl OnlineState {
    pub(super) fn begin_following(&mut self, cx: &mut Context<Self>) {
        if self.legacy.is_some() {
            self.watch(cx);
            self.check_begun(cx);
        } else {
            self.sync(cx);
        }
    }

    pub(super) fn follow(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        if self.legacy.is_some() {
            self.follow_on_own_model(event, cx);
        } else {
            self.sync(cx);
        }
        if let CoreEvent::OnlineEvent(ServerEvent::ChatLine(line)) = event {
            self.hear(line, cx);
        }
    }

    fn hear(&mut self, line: &ChatLine, cx: &mut Context<Self>) {
        let other_game = line.id.as_deref().is_some_and(|id| id != self.id());
        if other_game || !Self::chat_enabled(cx) {
            return;
        }
        let line = ChatEntry {
            user: line.username.clone(),
            text: line.text.clone(),
            room: line.room.unwrap_or(ChatRoom::Player),
        };
        self.chat.line(line, now());
        cx.notify();
    }

    pub(super) fn sync(&mut self, cx: &mut Context<Self>) {
        let Some(told) = kchess_ui_app::online_game::revised(cx) else {
            return;
        };
        if self.synced == Some(told.revision) {
            return;
        }
        self.synced = Some(told.revision);
        let facts = told.value.clone();
        self.adopt(facts, cx);
    }

    pub(super) fn adopt(&mut self, facts: GameFacts, cx: &mut Context<Self>) {
        let (shown, berserked) = (self.game().shown.clone(), self.game().berserked);
        let effects = self.watched.told(facts);
        if self.game().berserked && !berserked && self.game().shown == shown {
            crate::sound::play(crate::sound::Sound::Berserk, cx);
        }
        self.sync_phase(cx);
        for effect in &effects {
            self.run(effect, cx);
        }
        self.alert_if_lost(cx);
        self.open_once_checked(cx);
        cx.notify();
    }

    fn open_once_checked(&mut self, cx: &mut Context<Self>) {
        if !self.watched.checking()
            && let Some(Left { id, account }) = self.opening.take()
        {
            self.run_busy(Op::Open { account, id }, cx).detach();
        }
    }

    pub(super) fn check_begun(&mut self, cx: &mut Context<Self>) {
        if self.legacy.is_some() {
            self.check_on_own_model(cx);
            return;
        }
        self.watched.asked();
        self.sync_phase(cx);
        cx.notify();
    }

    pub(super) fn check_answered(&mut self, reply: Reply, cx: &mut Context<Self>) {
        if self.legacy.is_some() {
            self.checked_on_own_model(reply, cx);
            return;
        }
        self.watched.answered();
        self.synced = None;
        self.sync(cx);
        self.sync_phase(cx);
        self.open_once_checked(cx);
    }

    pub(super) fn cut_off(&mut self, cx: &mut Context<Self>) {
        if self.legacy.is_some() {
            self.reconnect_own_model(cx);
            return;
        }
        self.synced = None;
        self.watched.cut_off();
        self.sync_phase(cx);
        cx.notify();
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub(super) fn sync_phase(&mut self, cx: &mut Context<Self>) {
        let before = self.phase;
        self.phase = match self.game().phase {
            GamePhase::Seeking => Phase::Seeking,
            GamePhase::Playing => Phase::Playing,
            GamePhase::Finished => Phase::Finished,
            GamePhase::Disconnected => Phase::Disconnected,
            GamePhase::Idle if self.watched.checking() => Phase::Checking,
            GamePhase::Idle => Phase::Idle,
        };
        if before == self.phase {
            return;
        }
        if matches!(self.phase, Phase::Playing | Phase::Idle) {
            self.sought = false;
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
            match self.game().result.and_then(GameResult::outcome) {
                Some(outcome) => crate::sound::end_sound(outcome, Some(self.color()), cx),
                None => crate::sound::play(crate::sound::Sound::GenericNotify, cx),
            }
        }
    }

    fn run(&mut self, effect: &Effect, cx: &mut Context<Self>) {
        match effect {
            Effect::Notify { kind, title, body } => {
                crate::host::desktop(*kind, &text::said(title), &text::said(body), cx);
            }
            Effect::Moved { san, opponent } => crate::sound::move_sound_in(
                san.as_deref().unwrap_or_default(),
                self.setup().variant,
                if *opponent {
                    crate::sound::By::Opponent
                } else {
                    crate::sound::By::Player
                },
                cx,
            ),
            Effect::ResetView => {
                self.view_ply = None;
                self.flipped = false;
                self.presence = None;
                self.chat.clear();
            }
            Effect::Started => open_the_page(cx),
            Effect::ConnectionChanged => self.presence_epoch.invalidate(),
            Effect::ClockPause => {
                self.clock.pause(now());
                self.count_down();
            }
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
                self.count_down();
            }
            Effect::LoadChat { id } => self.load_chat(id.clone(), cx),
            Effect::Warn { .. } | Effect::MoveAcknowledged { .. } | Effect::Failed => {}
        }
    }

    fn count_down(&mut self) {
        let now = now();
        let timing = &self.game().timing;
        let at = |left: Option<f64>| left.map(|left| now + left);
        (self.first_move_by, self.claim_at) = (at(timing.first_move_in), at(timing.claim_in));
    }
}

fn open_the_page(cx: &mut App) {
    cx.defer(|cx| {
        if let Some(window) = kchess_ui_app::main_window::active_or_main(cx) {
            window
                .update(cx, |_, window, cx| {
                    kchess_ui_nav::shell::open(kchess_ui_nav::page::Page::Online, window, cx)
                })
                .ok();
        }
    });
}
