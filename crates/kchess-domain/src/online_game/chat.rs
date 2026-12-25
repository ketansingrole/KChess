use serde::{Deserialize, Serialize};

use super::model::ChatRoom;

pub(crate) const KEPT: usize = 200;
const STREAM_CATCHES_UP_WITHIN: f64 = 10_000.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ChatEntry {
    pub user: Option<String>,
    pub text: Option<String>,
    pub room: ChatRoom,
}

impl ChatEntry {
    pub fn players(&self) -> bool {
        self.room == ChatRoom::Player
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatHeard {
    players: u64,
    spectators: u64,
    last: [Option<ChatEntry>; 2],
}

impl ChatHeard {
    fn of(&self, room: ChatRoom) -> u64 {
        match room {
            ChatRoom::Player => self.players,
            ChatRoom::Spectator => self.spectators,
        }
    }

    fn last(&self, room: ChatRoom) -> Option<&ChatEntry> {
        self.last[usize::from(room == ChatRoom::Spectator)].as_ref()
    }

    fn heard(&mut self, line: &ChatEntry, added: bool) {
        if added {
            match line.room {
                ChatRoom::Player => self.players += 1,
                ChatRoom::Spectator => self.spectators += 1,
            }
        }
        self.last[usize::from(line.room == ChatRoom::Spectator)] = Some(line.clone());
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chat {
    lines: Vec<ChatEntry>,
    heard: ChatHeard,
    ahead: Vec<ChatEntry>,
    read_at: f64,
}

impl Serialize for Chat {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.lines.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Chat {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Chat, D::Error> {
        Ok(Chat {
            lines: Vec::deserialize(deserializer)?,
            ..Chat::default()
        })
    }
}

impl std::ops::Deref for Chat {
    type Target = [ChatEntry];

    fn deref(&self) -> &[ChatEntry] {
        &self.lines
    }
}

impl Chat {
    pub fn heard(&self) -> ChatHeard {
        self.heard.clone()
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.ahead.clear();
        self.heard.last = Default::default();
    }

    pub fn line(&mut self, line: ChatEntry, now: f64) {
        if now - self.read_at > STREAM_CATCHES_UP_WITHIN {
            self.ahead.clear();
        }
        let room = line.room;
        let owed = self.ahead.iter().position(|ahead| *ahead == line);
        if let Some(at) = owed {
            let mut kept = self.ahead.split_off(at + 1);
            self.ahead.retain(|ahead| ahead.room != room);
            self.ahead.append(&mut kept);
            self.heard.heard(&line, false);
            return;
        }
        self.ahead.retain(|ahead| ahead.room != room);
        self.heard.heard(&line, true);
        self.lines.push(line);
        let in_room = self.lines.iter().filter(|line| line.room == room).count();
        if in_room > KEPT
            && let Some(oldest) = self.lines.iter().position(|line| line.room == room)
        {
            self.lines.remove(oldest);
        }
    }

    pub fn read(&mut self, heard: &ChatHeard, answer: &[ChatEntry], now: f64) {
        let mut chat = Vec::new();
        let mut ahead = Vec::new();
        for room in [ChatRoom::Player, ChatRoom::Spectator] {
            let shown: Vec<&ChatEntry> =
                self.lines.iter().filter(|line| line.room == room).collect();
            let mut lines: Vec<ChatEntry> = answer
                .iter()
                .filter(|line| line.room == room)
                .cloned()
                .collect();
            if room == ChatRoom::Spectator && lines.is_empty() {
                chat.extend(shown.into_iter().cloned());
                ahead.extend(self.ahead.iter().filter(|line| line.room == room).cloned());
                continue;
            }
            let since = self.heard.of(room).saturating_sub(heard.of(room));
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
            let end = match (newer.is_empty(), self.heard.last(room)) {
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
        self.lines = chat;
        self.ahead = ahead;
        self.read_at = now;
    }
}
