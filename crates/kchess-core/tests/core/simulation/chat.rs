use futures_util::future::join;
use kchess_contracts::CoreEvent;
use kchess_contracts::types::ChatLine;
use kchess_domain::online_game::chat::{Chat, ChatEntry};
use kchess_domain::online_game::facts::Watched;
use kchess_domain::online_game::model::{ChatRoom, Effect, GamePhase};
use kchess_domain::online_game::server::ServerEvent;
use kchess_testkit::random::{self, Rng};
use serde_json::json;
use std::time::Duration;
use tokio::time::Instant;

use super::{check_live, open, paused, play_live, resume, settles, tracing};
use crate::lichess_sim::{SimLichess, Speed, chat};
use crate::signed_in::Profile;

const GAME: &str = "Chat1234";
const LEGALS_MATE: [&str; 13] = [
    "e2e4", "e7e5", "g1f3", "d7d6", "f1c4", "c8g4", "b1c3", "g7g6", "f3e5", "g4d1", "c4f7", "e8e7",
    "c3d5",
];

const SAID_BEFORE_KCHESS_OPENED: [(&str, &str, &str); 3] = [
    (chat::PLAYER, "Bob", "Good luck"),
    (chat::PLAYER, "Alice", "You too"),
    (chat::SPECTATOR, "Carol", "Following this one"),
];

struct Panel<'a> {
    profile: &'a Profile,
    window: Watched,
    chat: Chat,
    events_read: usize,
    load_failures: Vec<Option<String>>,
    dropped: Vec<(usize, usize)>,
    kibitzed: Vec<usize>,
}

impl<'a> Panel<'a> {
    fn new(profile: &'a Profile) -> Panel<'a> {
        Panel {
            profile,
            window: Watched::starting(),
            chat: Chat::default(),
            events_read: 0,
            load_failures: Vec::new(),
            dropped: Vec::new(),
            kibitzed: Vec::new(),
        }
    }

    fn players_shown(&self) -> usize {
        self.chat.iter().filter(|line| line.players()).count()
    }

    fn note_change(&mut self, before: usize) {
        let after = self.players_shown();
        if after < before.min(chat::KEPT) {
            self.dropped.push((before, after));
        }
        let watching = self.chat.len() - after;
        if self.window.facts().phase == GamePhase::Playing && watching > 0 {
            self.kibitzed.push(watching);
        }
    }

    fn hear(&mut self) -> Vec<String> {
        let profile = self.profile;
        let events = profile.host.events.lock().unwrap();
        let mut loads = Vec::new();
        for (name, payload) in &events[self.events_read..] {
            let before = self.players_shown();
            match CoreEvent::from_wire(name, payload.clone()) {
                Some(CoreEvent::OnlineGameRevised(told)) => {
                    for effect in self.window.told(told.value) {
                        match effect {
                            Effect::ResetView => self.chat.clear(),
                            Effect::LoadChat { id } => loads.push(id),
                            _ => {}
                        }
                    }
                }
                Some(CoreEvent::OnlineEvent(ServerEvent::ChatLine(line)))
                    if line
                        .id
                        .as_ref()
                        .is_none_or(|id| *id == self.window.facts().id) =>
                {
                    self.chat.line(
                        ChatEntry {
                            user: line.username,
                            text: line.text,
                            room: line.room.unwrap_or(ChatRoom::Player),
                        },
                        0.0,
                    );
                }
                _ => continue,
            }
            self.note_change(before);
        }
        self.events_read = events.len();
        loads
    }

    async fn load(&mut self, id: String) -> Vec<String> {
        let asked = self.chat.heard();
        let answer = self
            .profile
            .core
            .call("onlineChat", vec![json!(&id)])
            .await
            .map(|lines| serde_json::from_value::<Vec<ChatLine>>(lines).expect("chat lines"));
        let more = self.hear();
        self.load_failures
            .push(answer.as_ref().err().map(|cause| cause.message.clone()));
        let Ok(lines) = answer else {
            return more;
        };
        let lines: Vec<ChatEntry> = lines
            .into_iter()
            .map(|line| ChatEntry {
                user: Some(line.user),
                text: Some(line.text),
                room: line.room,
            })
            .collect();
        if id == self.window.facts().id {
            let before = self.players_shown();
            self.chat.read(&asked, &lines, 0.0);
            self.note_change(before);
        }
        more
    }

    async fn follow(&mut self) {
        let mut queue = self.hear();
        while let Some(id) = queue.pop() {
            let more = self.load(id).await;
            queue.extend(more);
        }
    }

    fn shown(&self, room: ChatRoom) -> Vec<(String, String)> {
        self.chat
            .iter()
            .filter(|line| line.room == room)
            .map(|line| {
                (
                    line.user.clone().unwrap_or_default(),
                    line.text.clone().unwrap_or_default(),
                )
            })
            .collect()
    }
}

#[derive(Debug, Default)]
struct Said {
    sends: Vec<(String, &'static str, bool)>,
    good_game: Option<Option<String>>,
}

const GOOD_GAME: &str = "Good game";

fn may_have_sent(cause: &kchess_contracts::CoreError) -> bool {
    cause.message.starts_with("Lichess may have sent")
}

async fn talk(panel: &mut Panel<'_>, sim: &SimLichess, rng: &mut Rng) -> Said {
    let mut said = Said::default();
    let mut retry: Option<(String, &'static str)> = None;
    let mut count = 0;
    while !sim.over(GAME) {
        panel.follow().await;
        if rng.chance(20) {
            let (text, room) = retry.take().unwrap_or_else(|| {
                count += 1;
                let room = if rng.chance(20) {
                    chat::SPECTATOR
                } else {
                    chat::PLAYER
                };
                (format!("Alice {count}"), room)
            });
            let sent = panel
                .profile
                .core
                .call("sendChat", vec![json!(GAME), json!(room), json!(text)])
                .await;
            if sent.as_ref().is_err_and(|cause| !may_have_sent(cause)) && rng.chance(50) {
                retry = Some((text.clone(), room));
            }
            said.sends.push((text, room, sent.is_err()));
        }
        tokio::time::sleep(Duration::from_millis(100 + rng.below(2_000) as u64)).await;
    }
    if rng.chance(50) {
        for _ in 0..5 {
            let sent = panel
                .profile
                .core
                .call(
                    "sendChat",
                    vec![json!(GAME), json!(chat::PLAYER), json!(GOOD_GAME)],
                )
                .await;
            said.good_game = Some(sent.as_ref().err().map(|cause| cause.message.clone()));
            if sent.as_ref().is_ok() || sent.as_ref().is_err_and(may_have_sent) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1_000 + rng.below(5_000) as u64)).await;
        }
    }
    said
}

fn shows_all(shown: &[(String, String)], lines: &[(String, String)], said_while_on: usize) -> bool {
    let kept_from = lines.len().saturating_sub(chat::KEPT);
    (0..=kept_from)
        .any(|start| lines[start..].starts_with(shown) && start + shown.len() >= said_while_on)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Live,
    Correspondence,
}

fn simulate(seed: u64, rng: &mut Rng, kind: Kind) {
    let speed = if kind == Kind::Correspondence {
        Speed::Correspondence
    } else {
        Speed::Rapid
    };
    paused(async {
        let started = Instant::now();
        let mut sim = SimLichess::new(seed)
            .with_game(GAME, speed, LEGALS_MATE.to_vec())
            .with_chat(GAME);
        match kind {
            Kind::Correspondence => {
                sim = sim
                    .with_chat_history(GAME, &SAID_BEFORE_KCHESS_OPENED)
                    .with_spectators(GAME)
            }
            Kind::Live => {}
        }
        let profile = open(&sim);
        let mut panel = Panel::new(&profile);
        assert!(
            resume(&profile, &sim, GAME, started).await,
            "the game was on"
        );
        let (mut play_rng, mut talk_rng) = (Rng::new(rng.next_u64()), Rng::new(rng.next_u64()));
        let (run, said) = join(
            play_live(&profile, &sim, GAME, &LEGALS_MATE, &mut play_rng),
            talk(&mut panel, &sim, &mut talk_rng),
        )
        .await;
        check_live(&profile, &sim, GAME, &LEGALS_MATE, &run).await;
        let (players, players_on) = sim.chat(GAME, chat::PLAYER);
        let (spectators, spectators_on) = sim.chat(GAME, chat::SPECTATOR);
        let context = |panel: &Panel| {
            format!(
                "the panel shows players {:?} and spectators {:?}; Lichess has players \
                 {players:?} ({players_on} while on) and spectators {spectators:?} \
                 ({spectators_on} while on); loads {:?}; dropped {:?}; said {said:?}; \
                 faults {:?}; run {run:?}",
                panel.shown(ChatRoom::Player),
                panel.shown(ChatRoom::Spectator),
                panel.load_failures,
                sim.chat_dropped(GAME),
                sim.faults(),
            )
        };
        if tracing() {
            eprintln!("{} at {:?}", context(&panel), Instant::now() - started);
        }
        let since = Instant::now();
        if !run.ended_away {
            loop {
                panel.follow().await;
                let shown = panel.shown(ChatRoom::Player);
                let watched = panel.shown(ChatRoom::Spectator);
                if shows_all(&shown, &players, players_on)
                    && shows_all(&watched, &spectators, spectators_on)
                    || since.elapsed() > super::SETTLE
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(250)).await;
            }
        }
        assert!(
            run.ended_away || shows_all(&panel.shown(ChatRoom::Player), &players, players_on),
            "the players' chat is not Lichess's: {}",
            context(&panel)
        );
        assert!(
            panel.kibitzed.is_empty(),
            "the panel showed spectators' lines during the game: {:?}: {}",
            panel.kibitzed,
            context(&panel)
        );
        assert!(
            panel.dropped.is_empty(),
            "the panel dropped players' lines it showed (before, after): {:?}: {}",
            panel.dropped,
            context(&panel)
        );
        for line in players.iter().chain(&spectators) {
            let times = players
                .iter()
                .chain(&spectators)
                .filter(|said| *said == line)
                .count();
            assert!(
                line.0 != "Alice" || times == 1,
                "{line:?} reached Lichess {times} times: {}",
                context(&panel)
            );
        }
        if let Some(failed) = said.good_game.as_ref().filter(|_| !run.ended_away) {
            let unsure = failed
                .as_deref()
                .is_some_and(|failed| failed.starts_with("Lichess may have sent"));
            assert!(
                unsure
                    || failed.is_none()
                        && players.contains(&("Alice".to_string(), GOOD_GAME.to_string())),
                "the \"Good game\" after the game failed: {}",
                context(&panel)
            );
        }
        assert!(
            run.ended_away
                || shows_all(
                    &panel.shown(ChatRoom::Spectator),
                    &spectators,
                    spectators_on
                ),
            "the spectators' chat is not Lichess's: {}",
            context(&panel)
        );
        let watched = std::cell::RefCell::new(None);
        settles(
            || format!("the spectators' chat read {:?}", watched.borrow()),
            async || {
                let read = profile.core.call("gameChat", vec![json!(GAME)]).await;
                let lines: Option<Vec<(String, String)>> = read.ok().map(|lines| {
                    serde_json::from_value::<Vec<ChatLine>>(lines)
                        .expect("chat lines")
                        .into_iter()
                        .map(|line| (line.user, line.text))
                        .collect()
                });
                let kept = &spectators[spectators.len().saturating_sub(chat::KEPT)..];
                let same = lines.as_deref() == Some(kept);
                *watched.borrow_mut() = lines;
                same
            },
        )
        .await;
        profile.core.close().await;
    });
}

#[test]
fn random_live_chats_show_what_lichess_has() {
    random::check(10, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Kind::Live);
    });
}

#[test]
fn random_correspondence_chats_show_what_lichess_has() {
    random::check(10, |rng| {
        let seed = rng.next_u64();
        simulate(seed, rng, Kind::Correspondence);
    });
}
