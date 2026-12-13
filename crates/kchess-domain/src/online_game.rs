pub mod connection;
pub(crate) mod events;
pub mod model;
pub mod server;

use crate::js;
use crate::records::challenge::OnlineOptions;
use crate::said;
use connection::{ConnectionEpoch, OnlineConnection, OnlinePhase};
use model::{
    Call, ChatEntry, ChatHeard, ChatRoom, Ctx, GamePhase, Left, Model, Offer, OnlineAction, Op,
    Outcome, Pending, Reply, RequestGeneration, Run, View,
};
use server::ServerEvent;

impl Model {
    pub fn view(&self) -> View {
        let replayed = self.replayed();
        View {
            position: replayed.setup,
            history: replayed.played,
            own_moves: self.own_moves(),
            correspondence: self.correspondence(),
            rematch: self.rematch(),
        }
    }

    pub fn event(&mut self, event: &ServerEvent, ctx: &Ctx) -> Outcome {
        let mut run = Run::new(self, ctx);
        run.read_event(event);
        run.done()
    }

    pub fn connection(&mut self, report: &OnlineConnection, ctx: &Ctx) -> Outcome {
        let mut run = Run::new(self, ctx);
        run.read_connection(report);
        run.done()
    }

    pub fn checking(&mut self, ctx: &Ctx) -> Outcome {
        let mut run = Run::new(self, ctx);
        run.m.checking = true;
        run.checking();
        run.done()
    }

    pub fn reconnected(&mut self, ctx: &Ctx) -> Outcome {
        self.state_epoch = ConnectionEpoch::At(0);
        if matches!(
            self.online_phase,
            GamePhase::Playing | GamePhase::Seeking | GamePhase::Disconnected
        ) {
            return self.checking(ctx);
        }
        Run::new(self, ctx).done()
    }

    pub fn preparing(&mut self, account: &str, id: &str, status: crate::said::Said) {
        self.online_account = account.to_string();
        self.online_id = id.to_string();
        self.online_status = Some(status);
    }

    pub fn checked(&mut self, reply: Reply, ctx: &Ctx) -> Outcome {
        let run = Run::new(self, ctx);
        run.m.checking = false;
        match reply {
            Reply::Resumed(Some(resumed)) => {
                run.m.online_account = resumed.account;
                run.m.online_id = resumed.id;
                if run.m.online_phase != GamePhase::Playing {
                    run.m.online_phase = GamePhase::Disconnected;
                }
            }
            reply => {
                if reply == Reply::Failed
                    && let Some(connection) = run.m.online_connection.as_mut()
                    && connection.phase == OnlinePhase::Checking
                {
                    connection.phase = OnlinePhase::Disconnected;
                }
                if !matches!(run.m.online_phase, GamePhase::Playing | GamePhase::Seeking) {
                    run.m.online_phase = GamePhase::Idle;
                }
            }
        }
        match run.m.opening.take() {
            Some(Left { id, account }) => open(run, account, id),
            None => run.done(),
        }
    }

    pub fn begin(&mut self, op: Op, ctx: &Ctx) -> Outcome {
        let run = Run::new(self, ctx);
        match op {
            Op::Start(options) => start(run, options),
            Op::Stop => stop(run),
            Op::Reconnect => reconnect(run),
            Op::Open { account, id } => open(run, account, id),
            Op::Move(uci) => move_uci(run, uci),
            Op::Action(action) => act(run, action),
            Op::Chat(id) => chat(run, id),
        }
    }

    pub fn settle(&mut self, pending: &Pending, reply: Reply, ctx: &Ctx) -> Outcome {
        let run = Run::new(self, ctx);
        let ok = reply != Reply::Failed;
        match pending {
            Pending::Start {
                generation,
                correspondence,
                previous,
                left,
            } => {
                let current = *generation == run.m.generation;
                settle_start(run, *correspondence, *previous, left, &reply, current)
            }
            Pending::Stop if !ok => run.rethrow(),
            Pending::Stop => run.done(),
            Pending::Reconnect { generation } => {
                let current = *generation == run.m.generation;
                settle_reconnect(run, reply, current)
            }
            Pending::Open {
                generation,
                account,
                id,
            } => {
                let current = *generation == run.m.generation;
                settle_open(run, account, id, ok, current)
            }
            Pending::Move {
                generation,
                id,
                epoch,
                sent,
            } => {
                let current = reply_still_applies(&run, *generation, id, *epoch);
                settle_move(run, *sent, ok, current)
            }
            Pending::Action {
                generation,
                id,
                epoch,
                action,
            } => {
                let current = reply_still_applies(&run, *generation, id, *epoch);
                settle_action(run, *action, ok, current)
            }
            Pending::Chat { id, heard } => settle_chat(run, id, heard, reply),
        }
    }
}

fn start(mut run: Run, options: OnlineOptions) -> Outcome {
    let phase = run.m.online_phase;
    let check_in_progress = phase == GamePhase::Disconnected
        && run
            .m
            .online_connection
            .as_ref()
            .is_some_and(OnlineConnection::checking);
    let refused = (phase == GamePhase::Disconnected && !run.m.online_id.is_empty())
        || (phase == GamePhase::Playing && !run.m.correspondence())
        || phase == GamePhase::Seeking
        || check_in_progress;
    if refused {
        return run.answer(false);
    }
    let generation = run.next_generation();
    let correspondence = options.days.is_some();
    let game_to_return_to = (phase == GamePhase::Playing).then(|| Left {
        id: run.m.online_id.clone(),
        account: run.m.online_account.clone(),
    });
    if !correspondence {
        run.m.online_id.clear();
        run.m.online_account = options
            .account
            .clone()
            .unwrap_or_else(|| run.ctx.active_account.clone());
        run.m.online_phase = GamePhase::Seeking;
        run.m.online_status = Some(said::LOOKING_FOR_AN_OPPONENT);
    }
    let pending = Pending::Start {
        generation,
        correspondence,
        previous: phase,
        left: game_to_return_to,
    };
    run.call(Call::StartOnline(options), pending)
}

fn stop(mut run: Run) -> Outcome {
    run.next_generation();
    if !matches!(
        run.m.online_phase,
        GamePhase::Disconnected | GamePhase::Playing
    ) {
        run.m.online_phase = GamePhase::Idle;
        run.m.online_status = None;
    }
    run.call(Call::CancelOnline, Pending::Stop)
}

fn reconnect(mut run: Run) -> Outcome {
    let generation = run.next_generation();
    run.checking();
    run.call(Call::ResumeOnline, Pending::Reconnect { generation })
}

fn open(mut run: Run, account: String, id: String) -> Outcome {
    if run.m.checking {
        run.m.opening = Some(Left { id, account });
        return run.done();
    }
    let generation = run.next_generation();
    let call = Call::OpenGame {
        account: account.clone(),
        id: id.clone(),
    };
    run.call(
        call,
        Pending::Open {
            generation,
            account,
            id,
        },
    )
}

fn move_uci(run: Run, uci: String) -> Outcome {
    if run.m.online_id.is_empty() || run.m.online_phase != GamePhase::Playing {
        return run.done();
    }
    let id = run.m.online_id.clone();
    let pending = Pending::Move {
        generation: run.m.generation,
        id: id.clone(),
        epoch: run.m.state_epoch,
        sent: run.ctx.now,
    };
    let after = run.m.online_moves.len() as u32;
    run.call(Call::PlayOnline { id, uci, after }, pending)
}

fn act(run: Run, action: OnlineAction) -> Outcome {
    if run.m.online_id.is_empty() {
        return run.done();
    }
    let id = run.m.online_id.clone();
    let pending = Pending::Action {
        generation: run.m.generation,
        id: id.clone(),
        epoch: run.m.state_epoch,
        action,
    };
    run.call(Call::OnlineAction { id, action }, pending)
}

fn chat(run: Run, id: String) -> Outcome {
    if !run.ctx.chat_enabled {
        return run.done();
    }
    let pending = Pending::Chat {
        id: id.clone(),
        heard: run.m.chat_heard.clone(),
    };
    run.call(Call::OnlineChat { id }, pending)
}

fn reply_still_applies(
    run: &Run,
    generation: RequestGeneration,
    id: &str,
    epoch: ConnectionEpoch,
) -> bool {
    generation == run.m.generation
        && run.m.online_phase != GamePhase::Finished
        && id == run.m.online_id
        && epoch == run.m.state_epoch
}

fn settle_start(
    mut run: Run,
    correspondence: bool,
    previous: GamePhase,
    left: &Option<Left>,
    reply: &Reply,
    current: bool,
) -> Outcome {
    if *reply == Reply::Failed {
        run.warn("[onlineGame] starting game failed:");
        if !current {
            return run.answer(false);
        }
        if !correspondence && run.m.online_phase == GamePhase::Seeking {
            run.m.online_phase = match previous {
                GamePhase::Playing if left.is_some() => GamePhase::Playing,
                GamePhase::Finished => GamePhase::Finished,
                _ => GamePhase::Idle,
            };
            if let Some(left) = left {
                run.m.online_id = left.id.clone();
                run.m.online_account = left.account.clone();
            }
            run.m.online_status = None;
        }
        return run.rethrow();
    }
    if !current {
        return run.answer(false);
    }
    if !correspondence && run.m.online_phase == GamePhase::Seeking {
        run.m.online_status = Some(if *reply == (Reply::Started { challenge: true }) {
            said::CHALLENGE_SENT_WAITING_FOR_ACCEPTANCE
        } else {
            said::LOOKING_FOR_AN_OPPONENT
        });
    }
    run.answer(true)
}

fn settle_reconnect(run: Run, reply: Reply, current: bool) -> Outcome {
    let resumed = match reply {
        Reply::Failed => return run.rethrow(),
        Reply::Resumed(resumed) => resumed,
        _ => None,
    };
    if current {
        if let Some(resumed) = resumed {
            run.m.online_account = resumed.account;
            run.m.online_id = resumed.id;
            run.m.online_status = Some(said::RECONNECTING);
        } else {
            run.m.online_phase = GamePhase::Idle;
            run.m.online_id.clear();
            run.m.online_status = Some(said::NO_GAME_IN_PROGRESS_FIND_ANOTHER);
        }
    }
    run.done()
}

fn settle_open(mut run: Run, account: &str, id: &str, ok: bool, current: bool) -> Outcome {
    if !ok {
        return run.rethrow();
    }
    if current {
        if run.m.shown_game != id {
            run.reset_game();
        }
        run.m.shown_game.clear();
        run.m.online_account = account.to_string();
        run.m.online_id = id.to_string();
        run.m.online_status = Some(said::OPENING_GAME);
        if run.m.online_phase != GamePhase::Playing {
            run.m.online_phase = GamePhase::Disconnected;
        }
    }
    run.done()
}

fn settle_move(mut run: Run, sent: f64, ok: bool, current: bool) -> Outcome {
    if ok {
        if current {
            let ms = js::round(run.ctx.now - sent);
            run.effect(model::Effect::MoveAcknowledged { ms });
        }
        return run.done();
    }
    run.warn("[onlineGame] request failed:");
    if !current {
        return run.done();
    }
    run.m.online_phase = GamePhase::Disconnected;
    run.m.online_status = Some(said::THE_MOVE_COULD_NOT_BE_CONFIRMED);
    run.clock_pause();
    run.effect(model::Effect::Failed);
    run.done()
}

fn settle_action(mut run: Run, action: OnlineAction, ok: bool, current: bool) -> Outcome {
    if !ok {
        run.warn("[onlineGame] request failed:");
        run.effect(model::Effect::Failed);
        return run.done();
    }
    if current {
        match action {
            OnlineAction::OfferDraw => run.m.draw_offer = Offer::Mine,
            OnlineAction::DeclineDraw | OnlineAction::AcceptDraw => run.m.draw_offer = Offer::None,
            OnlineAction::Takeback => {
                run.m.takeback_offer = if run.m.takeback_offer == Offer::Theirs {
                    Offer::None
                } else {
                    Offer::Mine
                }
            }
            OnlineAction::DeclineTakeback => run.m.takeback_offer = Offer::None,
            OnlineAction::Berserk => run.m.berserked = true,
            _ => {}
        }
    }
    run.done()
}

fn settle_chat(mut run: Run, id: &str, heard: &ChatHeard, reply: Reply) -> Outcome {
    let answer = match reply {
        Reply::Failed => {
            run.warn("[onlineGame] request failed:");
            return run.done();
        }
        Reply::Chat(chat) => chat,
        _ => Vec::new(),
    };
    if run.m.online_id == id {
        let mut chat = Vec::new();
        let mut ahead = Vec::new();
        for room in [ChatRoom::Player, ChatRoom::Spectator] {
            let shown: Vec<&ChatEntry> =
                run.m.chat.iter().filter(|line| line.room == room).collect();
            let mut lines: Vec<ChatEntry> = answer
                .iter()
                .filter(|line| line.room == room)
                .cloned()
                .collect();
            if room == ChatRoom::Spectator && lines.is_empty() {
                chat.extend(shown.into_iter().cloned());
                ahead.extend(
                    run.m
                        .chat_ahead
                        .iter()
                        .filter(|line| line.room == room)
                        .cloned(),
                );
                continue;
            }
            let since = run.m.chat_heard.of(room).saturating_sub(heard.of(room));
            let since = usize::try_from(since).unwrap_or(usize::MAX);
            let newer = &shown[shown.len().saturating_sub(since)..];
            let (had, end) = (0..=newer.len().min(lines.len()))
                .rev()
                .find_map(|count| {
                    let ends = |end: &usize| {
                        lines[end - count..*end]
                            .iter()
                            .eq(newer[..count].iter().copied())
                    };
                    if count == newer.len() {
                        (count..=lines.len())
                            .rev()
                            .find(ends)
                            .map(|end| (count, end))
                    } else {
                        Some(lines.len()).filter(ends).map(|end| (count, end))
                    }
                })
                .unwrap_or((0, lines.len()));
            let end = match (newer.is_empty(), run.m.chat_heard.last(room)) {
                (true, Some(last)) => lines
                    .iter()
                    .rposition(|line| line == last)
                    .map_or(end, |at| at + 1),
                (true, None) => 0,
                (false, _) => end,
            };
            ahead.extend(lines[end..].iter().cloned());
            lines.extend(newer[had..].iter().map(|line| (*line).clone()));
            chat.extend(lines);
        }
        run.m.chat = chat;
        run.m.chat_ahead = ahead;
    }
    run.done()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::model::{ChatEntry, ChatRoom, Effect, Setup};
    use super::server::ServerEvent;
    use super::*;

    fn ctx(now: f64) -> Ctx {
        Ctx {
            now,
            active_account: "Alice".into(),
            chat_enabled: true,
        }
    }

    fn seek() -> Op {
        Op::Start(
            serde_json::from_value(
                json!({ "minutes": 5, "increment": 0, "color": "random", "rated": false }),
            )
            .unwrap(),
        )
    }

    fn playing() -> Model {
        let mut model = Model::idle();
        model.online_phase = GamePhase::Playing;
        model.online_id = "AbCd1234".into();
        model.online_setup = Setup::standard();
        model
    }

    #[test]
    fn a_seek_is_refused_while_a_game_is_played() {
        let mut model = playing();
        let result = model.begin(seek(), &ctx(0.0));
        assert_eq!(result.ret, Some(false));
        assert!(result.call.is_none());
    }

    #[test]
    fn a_reconnect_forgets_the_old_core_s_sessions_and_checks_a_game_in_progress() {
        let mut model = playing();
        model.state_epoch = ConnectionEpoch::At(7);
        model.reconnected(&ctx(0.0));
        assert_eq!(model.state_epoch, ConnectionEpoch::At(0));
        assert!(model.checking);
        assert_eq!(model.online_phase, GamePhase::Disconnected);
    }

    #[test]
    fn a_reconnect_with_no_game_starts_no_check() {
        let mut model = Model::idle();
        model.state_epoch = ConnectionEpoch::At(7);
        let outcome = model.reconnected(&ctx(0.0));
        assert_eq!(model.state_epoch, ConnectionEpoch::At(0));
        assert!(!model.checking);
        assert_eq!(model.online_phase, GamePhase::Idle);
        assert!(outcome.call.is_none());
    }

    #[test]
    fn a_seek_waits_for_the_check_for_a_game_in_progress() {
        let mut model = Model::idle();
        model.checking(&ctx(0.0));
        let phase = model.online_phase;
        let refused = model.begin(seek(), &ctx(0.0));
        assert_eq!(refused.ret, Some(false));
        assert!(refused.call.is_none());
        assert_eq!(model.online_phase, phase);
        model.connection(
            &serde_json::from_value(json!({
                "session": 0, "account": "Alice", "gameId": "", "lane": "game", "phase": "idle",
            }))
            .unwrap(),
            &ctx(0.0),
        );
        let begun = model.begin(seek(), &ctx(0.0));
        assert!(matches!(begun.call, Some(Call::StartOnline(_))));
        assert_eq!(model.online_phase, GamePhase::Seeking);
    }

    fn open_corr() -> Op {
        Op::Open {
            account: "Alice".into(),
            id: "Corr1234".into(),
        }
    }

    #[test]
    fn a_game_asked_for_during_the_check_opens_once_it_answers() {
        for answer in [Reply::Resumed(None), Reply::Failed] {
            let mut model = Model::idle();
            model.checking(&ctx(0.0));
            let asked = model.begin(open_corr(), &ctx(0.0));
            assert!(
                asked.call.is_none(),
                "{answer:?}: nothing goes out during the check"
            );
            assert!(!asked.rethrow);
            model.connection(
                &serde_json::from_value(json!({
                    "session": 0, "account": "Alice", "gameId": "", "lane": "game",
                    "phase": "idle",
                }))
                .unwrap(),
                &ctx(0.0),
            );
            let checked = model.checked(answer.clone(), &ctx(0.0));
            assert_eq!(
                checked.call,
                Some(Call::OpenGame {
                    account: "Alice".into(),
                    id: "Corr1234".into(),
                }),
                "{answer:?}"
            );
            let pending = checked.pending.expect("the opening settles");
            model.settle(&pending, Reply::Done, &ctx(0.0));
            assert_eq!(model.online_id, "Corr1234", "{answer:?}");
            assert_eq!(model.online_phase, GamePhase::Disconnected, "{answer:?}");
            assert!(model.opening.is_none());
            assert!(
                model
                    .checked(Reply::Resumed(None), &ctx(0.0))
                    .call
                    .is_none()
            );
        }
    }

    #[test]
    fn a_game_asked_for_during_a_check_that_found_one_leaves_the_found_game() {
        let mut model = Model::idle();
        model.checking(&ctx(0.0));
        model.begin(open_corr(), &ctx(0.0));
        let checked = model.checked(
            Reply::Resumed(Some(model::Resumed {
                id: "AbCd1234".into(),
                account: "Alice".into(),
            })),
            &ctx(0.0),
        );
        assert_eq!(model.online_id, "AbCd1234");
        let pending = checked.pending.expect("the opening is asked for");
        let refused = model.settle(&pending, Reply::Failed, &ctx(0.0));
        assert!(refused.rethrow);
        assert_eq!(model.online_id, "AbCd1234");
        assert_eq!(model.online_phase, GamePhase::Disconnected);
    }

    #[test]
    fn a_seek_reply_after_a_stop_is_ignored() {
        let mut model = Model::idle();
        let begun = model.begin(seek(), &ctx(0.0));
        assert!(matches!(begun.call, Some(Call::StartOnline(_))));
        model.begin(Op::Stop, &ctx(0.0));
        let late = model.settle(
            &begun.pending.unwrap(),
            Reply::Started { challenge: true },
            &ctx(0.0),
        );
        assert_eq!(late.ret, Some(false));
        assert_eq!(model.online_phase, GamePhase::Idle);
    }

    #[test]
    fn a_late_offer_reply_leaves_a_finished_game_alone() {
        let mut model = playing();
        let begun = model.begin(Op::Action(OnlineAction::OfferDraw), &ctx(10.0));
        model.online_phase = GamePhase::Finished;
        model.settle(&begun.pending.unwrap(), Reply::Done, &ctx(20.0));
        assert_eq!(model.draw_offer, Offer::None);
    }

    #[test]
    fn a_takeback_reply_sets_the_offer() {
        for (action, before, after) in [
            ("takeback", Offer::None, Offer::Mine),
            ("takeback", Offer::Theirs, Offer::None),
            ("declineTakeback", Offer::Theirs, Offer::None),
        ] {
            let mut model = playing();
            model.takeback_offer = before;
            let begun = model.begin(
                Op::Action(OnlineAction::from_key(action).unwrap()),
                &ctx(10.0),
            );
            model.settle(&begun.pending.unwrap(), Reply::Done, &ctx(20.0));
            assert_eq!(model.takeback_offer, after, "{action} after {before:?}");
        }
    }

    #[test]
    fn a_chat_reply_replaces_the_players_lines_and_keeps_the_spectators() {
        let line = |text: &str, room: ChatRoom| ChatEntry {
            user: Some("Bob".into()),
            text: Some(text.into()),
            room,
        };
        let mut model = playing();
        model.chat = vec![
            line("old", ChatRoom::Player),
            line("watching", ChatRoom::Spectator),
        ];
        let begun = model.begin(Op::Chat("AbCd1234".into()), &ctx(0.0));
        let reply = Reply::Chat(vec![ChatEntry {
            user: Some("Bob".into()),
            text: Some("new".into()),
            room: ChatRoom::Player,
        }]);
        model.settle(&begun.pending.unwrap(), reply, &ctx(1.0));
        assert_eq!(
            model.chat,
            [
                line("new", ChatRoom::Player),
                line("watching", ChatRoom::Spectator)
            ]
        );
    }

    #[test]
    fn every_full_game_reads_the_chat_again() {
        let mut model = Model::idle();
        let full = ServerEvent::read(&json!({
            "type": "gameFull", "id": "AbCd1234", "speed": "rapid",
            "white": { "id": "alice", "name": "Alice" }, "black": { "id": "bob", "name": "Bob" },
            "state": { "type": "gameState", "moves": "", "status": "started" },
        }));
        let loads = |outcome: Outcome| {
            outcome
                .effects
                .into_iter()
                .filter(|effect| matches!(effect, Effect::LoadChat { id } if id == "AbCd1234"))
                .count()
        };
        assert_eq!(loads(model.event(&full, &ctx(0.0))), 1);
        assert_eq!(
            loads(model.event(&full, &ctx(1.0))),
            1,
            "after the stream came back"
        );
    }

    #[test]
    fn a_chat_reply_keeps_the_lines_heard_after_it_was_asked_for() {
        let said = |user: &str, text: &str| {
            ServerEvent::read(&json!({
                "type": "chatLine", "room": "player", "username": user, "text": text,
            }))
            .for_game("AbCd1234")
        };
        let line = |user: &str, text: &str| ChatEntry {
            user: Some(user.into()),
            text: Some(text.into()),
            room: ChatRoom::Player,
        };
        let mut model = playing();
        model.event(&said("Bob", "hi"), &ctx(0.0));
        let begun = model.begin(Op::Chat("AbCd1234".into()), &ctx(1.0));
        model.event(&said("Alice", "hello"), &ctx(2.0));
        model.event(&said("Bob", "good luck"), &ctx(3.0));
        let reply = Reply::Chat(vec![line("Bob", "hi"), line("Alice", "hello")]);
        model.settle(&begun.pending.unwrap(), reply, &ctx(4.0));
        assert_eq!(
            model.chat,
            [
                line("Bob", "hi"),
                line("Alice", "hello"),
                line("Bob", "good luck")
            ]
        );
    }

    #[test]
    fn a_chat_reply_brings_the_spectators_lines_the_stream_missed() {
        let said = |text: &str| {
            ServerEvent::read(&json!({
                "type": "chatLine", "room": "spectator", "username": "Carol", "text": text,
            }))
            .for_game("AbCd1234")
        };
        let line = |text: &str| ChatEntry {
            user: Some("Carol".into()),
            text: Some(text.into()),
            room: ChatRoom::Spectator,
        };
        let mut model = playing();
        model.event(&said("first"), &ctx(0.0));
        let begun = model.begin(Op::Chat("AbCd1234".into()), &ctx(1.0));
        model.event(&said("after"), &ctx(2.0));
        let reply = Reply::Chat(vec![line("first"), line("missed")]);
        model.settle(&begun.pending.unwrap(), reply, &ctx(3.0));
        assert_eq!(model.chat, [line("first"), line("missed"), line("after")]);
    }

    #[test]
    fn a_chat_reply_ahead_of_the_stream_shows_each_line_once() {
        let said = |text: &str| {
            ServerEvent::read(&json!({
                "type": "chatLine", "room": "player", "username": "Bob", "text": text,
            }))
            .for_game("AbCd1234")
        };
        let line = |text: &str| ChatEntry {
            user: Some("Bob".into()),
            text: Some(text.into()),
            room: ChatRoom::Player,
        };
        for heard_meanwhile in [false, true] {
            let mut model = playing();
            model.event(&said("a"), &ctx(0.0));
            let begun = model.begin(Op::Chat("AbCd1234".into()), &ctx(1.0));
            if heard_meanwhile {
                model.event(&said("b"), &ctx(2.0));
            }
            let reply = Reply::Chat(vec![line("a"), line("b"), line("c")]);
            model.settle(&begun.pending.unwrap(), reply, &ctx(3.0));
            if !heard_meanwhile {
                model.event(&said("b"), &ctx(4.0));
            }
            model.event(&said("c"), &ctx(5.0));
            model.event(&said("d"), &ctx(6.0));
            assert_eq!(
                model.chat,
                [line("a"), line("b"), line("c"), line("d")],
                "heard meanwhile: {heard_meanwhile}"
            );
        }
    }

    #[test]
    fn a_first_chat_reply_shows_each_line_the_stream_brings_once() {
        let said = |text: &str| {
            ServerEvent::read(&json!({
                "type": "chatLine", "room": "player", "username": "Bob", "text": text,
            }))
            .for_game("AbCd1234")
        };
        let line = |text: &str| ChatEntry {
            user: Some("Bob".into()),
            text: Some(text.into()),
            room: ChatRoom::Player,
        };
        let mut model = playing();
        let begun = model.begin(Op::Chat("AbCd1234".into()), &ctx(0.0));
        let reply = Reply::Chat(vec![line("earlier"), line("hello")]);
        model.settle(&begun.pending.unwrap(), reply, &ctx(1.0));
        model.event(&said("hello"), &ctx(2.0));
        model.event(&said("next"), &ctx(3.0));
        assert_eq!(model.chat, [line("earlier"), line("hello"), line("next")]);
    }

    #[test]
    fn a_busy_spectators_room_keeps_the_players_lines() {
        let said = |room: &str, text: String| {
            ServerEvent::read(&json!({
                "type": "chatLine", "room": room, "username": "Carol", "text": text,
            }))
            .for_game("AbCd1234")
        };
        let mut model = playing();
        model.event(&said("player", "good luck".into()), &ctx(0.0));
        for count in 0..400 {
            model.event(&said("spectator", format!("watching {count}")), &ctx(1.0));
        }
        let players = model.chat.iter().filter(|line| line.players()).count();
        assert_eq!(players, 1);
        assert_eq!(model.chat.len(), 1 + events::CHAT_KEPT);
    }

    #[test]
    fn a_late_failed_move_leaves_a_finished_game_alone() {
        let mut model = playing();
        let begun = model.begin(Op::Move("e2e4".into()), &ctx(10.0));
        model.online_phase = GamePhase::Finished;
        model.settle(&begun.pending.unwrap(), Reply::Failed, &ctx(20.0));
        assert_eq!(model.online_phase, GamePhase::Finished);
    }

    #[test]
    fn a_failed_seek_goes_back_to_the_correspondence_game() {
        let mut model = playing();
        model.online_days_per_turn = Some(3.0);
        model.online_account = "Alice".into();
        let begun = model.begin(seek(), &ctx(0.0));
        assert_eq!(model.online_phase, GamePhase::Seeking);
        model.settle(&begun.pending.unwrap(), Reply::Failed, &ctx(1.0));
        assert_eq!(model.online_phase, GamePhase::Playing);
        assert_eq!(model.online_id, "AbCd1234");
        assert_eq!(model.online_account, "Alice");
    }

    #[test]
    fn an_unconfirmed_move_fails_and_is_not_retried() {
        let mut model = playing();
        let begun = model.begin(Op::Move("e2e4".into()), &ctx(10.0));
        assert_eq!(
            begun.call,
            Some(Call::PlayOnline {
                id: "AbCd1234".into(),
                uci: "e2e4".into(),
                after: 0
            })
        );
        let failed = model.settle(&begun.pending.unwrap(), Reply::Failed, &ctx(20.0));
        assert_eq!(model.online_phase, GamePhase::Disconnected);
        assert_eq!(
            failed.effects,
            vec![
                Effect::Warn {
                    message: "[onlineGame] request failed:"
                },
                Effect::ClockPause,
                Effect::Failed
            ]
        );
        let again = model.begin(Op::Move("e2e4".into()), &ctx(30.0));
        assert!(again.call.is_none());
    }

    #[test]
    fn the_clocks_start_once_both_sides_have_moved() {
        let mut model = playing();
        model.online_account = "Alice".into();
        model.online_color = crate::color::Color::White;
        let mut ticking_after = |moves: &str| {
            let result = model.event(
                &ServerEvent::read(&json!({
                    "type": "gameState",
                    "moves": moves,
                    "wtime": 300_000,
                    "btime": 300_000,
                    "status": "started",
                })),
                &ctx(0.0),
            );
            result
                .effects
                .into_iter()
                .find_map(|effect| match effect {
                    Effect::ClockSet { ticking, .. } => Some(ticking),
                    _ => None,
                })
                .expect("the clocks are set")
        };
        assert_eq!(ticking_after(""), None, "before White's first move");
        assert_eq!(ticking_after("e2e4"), None, "before Black's first move");
        assert_eq!(ticking_after("e2e4 e7e5"), Some("white"));
    }

    #[test]
    fn an_opponent_move_without_a_san_still_says_it_is_your_move() {
        let mut model = playing();
        model.online_account = "Alice".into();
        model.online_opponent = crate::said::Said::data("Bob");
        model.online_color = shakmaty::Color::White;
        model.online_moves = vec!["z9z9".into()];
        let result = model.event(
            &ServerEvent::read(&json!({
                "type": "gameState",
                "moves": "z9z9 e7e5",
                "wtime": 300_000,
                "btime": 300_000,
                "status": "started",
            })),
            &ctx(0.0),
        );
        let bodies: Vec<String> = result
            .effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Notify { title, body, .. } if title.english() == "Bob moved" => {
                    Some(body.english())
                }
                _ => None,
            })
            .collect();
        assert_eq!(bodies, ["Your move."]);
    }
}
