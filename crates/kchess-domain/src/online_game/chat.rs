use super::model::ChatRoom;

const KEPT: usize = 200;
const STREAM_CATCHES_UP_WITHIN: f64 = 10_000.0;

#[derive(Debug, Clone, PartialEq)]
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

#[cfg(test)]
mod tests {
    use super::*;

    fn line(room: ChatRoom, user: &str, text: &str) -> ChatEntry {
        ChatEntry {
            user: Some(user.into()),
            text: Some(text.into()),
            room,
        }
    }

    fn player(user: &str, text: &str) -> ChatEntry {
        line(ChatRoom::Player, user, text)
    }

    fn spectator(text: &str) -> ChatEntry {
        line(ChatRoom::Spectator, "Carol", text)
    }

    #[test]
    fn a_chat_reply_replaces_the_players_lines_and_keeps_the_spectators() {
        let mut chat = Chat::default();
        chat.line(player("Bob", "old"), 0.0);
        chat.line(spectator("watching"), 0.0);
        let asked = chat.heard();
        chat.read(&asked, &[player("Bob", "new")], 1.0);
        assert_eq!(chat[..], [player("Bob", "new"), spectator("watching")]);
    }

    #[test]
    fn a_chat_reply_keeps_the_lines_heard_after_it_was_asked_for() {
        let mut chat = Chat::default();
        chat.line(player("Bob", "hi"), 0.0);
        let asked = chat.heard();
        chat.line(player("Alice", "hello"), 2.0);
        chat.line(player("Bob", "good luck"), 3.0);
        chat.read(
            &asked,
            &[player("Bob", "hi"), player("Alice", "hello")],
            4.0,
        );
        assert_eq!(
            chat[..],
            [
                player("Bob", "hi"),
                player("Alice", "hello"),
                player("Bob", "good luck")
            ]
        );
    }

    #[test]
    fn a_chat_reply_brings_the_spectators_lines_the_stream_missed() {
        let mut chat = Chat::default();
        chat.line(spectator("first"), 0.0);
        let asked = chat.heard();
        chat.line(spectator("after"), 2.0);
        chat.read(&asked, &[spectator("first"), spectator("missed")], 3.0);
        assert_eq!(
            chat[..],
            [spectator("first"), spectator("missed"), spectator("after")]
        );
    }

    #[test]
    fn a_chat_reply_ahead_of_the_stream_shows_each_line_once() {
        let said = |text: &str| player("Bob", text);
        for heard_meanwhile in [false, true] {
            let mut chat = Chat::default();
            chat.line(said("a"), 0.0);
            let asked = chat.heard();
            if heard_meanwhile {
                chat.line(said("b"), 2.0);
            }
            chat.read(&asked, &[said("a"), said("b"), said("c")], 3.0);
            if !heard_meanwhile {
                chat.line(said("b"), 4.0);
            }
            chat.line(said("c"), 5.0);
            chat.line(said("d"), 6.0);
            assert_eq!(
                chat[..],
                [said("a"), said("b"), said("c"), said("d")],
                "heard meanwhile: {heard_meanwhile}"
            );
        }
    }

    #[test]
    fn a_first_chat_reply_shows_each_line_the_stream_brings_once() {
        let said = |text: &str| player("Bob", text);
        let mut chat = Chat::default();
        let asked = chat.heard();
        chat.read(&asked, &[said("earlier"), said("hello")], 1.0);
        chat.line(said("hello"), 2.0);
        chat.line(said("next"), 3.0);
        assert_eq!(chat[..], [said("earlier"), said("hello"), said("next")]);
    }

    #[test]
    fn a_line_said_again_later_is_shown_again() {
        let hi = player("Bob", "hi");
        let mut chat = Chat::default();
        let asked = chat.heard();
        chat.read(&asked, std::slice::from_ref(&hi), 100.0);
        chat.line(hi.clone(), 60_000.0);
        assert_eq!(chat[..], [hi.clone(), hi]);
    }

    #[test]
    fn a_busy_spectators_room_keeps_the_players_lines() {
        let mut chat = Chat::default();
        chat.line(player("Bob", "good luck"), 0.0);
        for count in 0..400 {
            chat.line(spectator(&format!("watching {count}")), 1.0);
        }
        let players = chat.iter().filter(|line| line.players()).count();
        assert_eq!(players, 1);
        assert_eq!(chat.len(), 1 + KEPT);
    }
}
