use serde::Deserialize;

use crate::decode::Loose;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rules {
    Chess,
    Chess960,
    KingOfTheHill,
    ThreeCheck,
    Crazyhouse,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TimeClass {
    Bullet,
    Blitz,
    Rapid,
    Daily,
    #[default]
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct ArchivedGame {
    #[serde(default)]
    pub pgn: String,
    #[serde(default)]
    pub rated: bool,
    #[serde(default)]
    pub rules: Rules,
    #[serde(default)]
    pub time_class: TimeClass,
}

#[derive(Debug, Deserialize)]
pub struct ArchivedMonth {
    games: Vec<Loose<ArchivedGame>>,
}

impl ArchivedMonth {
    pub fn games(&self) -> impl Iterator<Item = &ArchivedGame> {
        self.games.iter().filter_map(|game| game.0.as_ref())
    }
}

pub const ACCOUNT_SUFFIX: &str = "@chess.com";

pub fn is_username(name: &str) -> bool {
    (3..=25).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn account_of(username: &str) -> String {
    format!("{username}{ACCOUNT_SUFFIX}")
}

pub fn username_of(account: &str) -> Option<&str> {
    let name = account.get(..account.len().checked_sub(ACCOUNT_SUFFIX.len())?)?;
    let suffix = account.get(name.len()..)?;
    (suffix.eq_ignore_ascii_case(ACCOUNT_SUFFIX) && is_username(name)).then_some(name)
}

pub fn is_game_id(id: &str) -> bool {
    id.strip_prefix("cc-l")
        .or_else(|| id.strip_prefix("cc-d"))
        .is_some_and(|number| {
            (1..=20).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit())
        })
}

pub(crate) fn pasted_game_link(text: &str) -> Option<String> {
    let text = text.trim();
    let rest = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text);
    let rest = rest
        .strip_prefix("www.")
        .or_else(|| rest.strip_prefix("m."))
        .unwrap_or(rest);
    let path = rest.strip_prefix("chess.com/")?;
    let path = path.split(['?', '#']).next()?.trim_end_matches('/');
    let path = path.strip_prefix("analysis/").unwrap_or(path);
    let parts: Vec<&str> = path.split('/').collect();
    let (kind, number) = match parts.as_slice() {
        ["game", kind @ ("live" | "daily"), number]
        | [kind @ ("live" | "daily"), "game", number] => (*kind, *number),
        _ => return None,
    };
    game_id(&format!("{kind}/{number}"))
}

pub fn game_id(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?.trim_end_matches('/');
    let mut parts = path.rsplit('/');
    let number = parts.next()?;
    let kind = match parts.next()? {
        "live" => 'l',
        "daily" => 'd',
        _ => return None,
    };
    let id = format!("cc-{kind}{number}");
    is_game_id(&id).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archived_month_reads_each_game_it_can_and_skips_the_rest() {
        let body = serde_json::json!({ "games": [
            { "pgn": "1. e4", "rated": true, "rules": "chess", "time_class": "blitz" },
            { "pgn": "1. d4", "rules": "bughouse", "time_class": "hyper" },
            "not a game",
            { "rated": "yes" },
        ] });
        let month: ArchivedMonth = serde_json::from_value(body).unwrap();
        let games: Vec<&ArchivedGame> = month.games().collect();
        assert_eq!(
            games,
            [
                &ArchivedGame {
                    pgn: "1. e4".into(),
                    rated: true,
                    rules: Rules::Chess,
                    time_class: TimeClass::Blitz,
                },
                &ArchivedGame {
                    pgn: "1. d4".into(),
                    rated: false,
                    rules: Rules::Other,
                    time_class: TimeClass::Other,
                },
            ]
        );
        assert!(serde_json::from_value::<ArchivedMonth>(serde_json::json!({})).is_err());
    }

    #[test]
    fn pasted_game_links_name_their_game() {
        for (link, id) in [
            (
                "https://www.chess.com/game/live/104785391234",
                "cc-l104785391234",
            ),
            ("https://www.chess.com/game/daily/987654", "cc-d987654"),
            ("chess.com/game/live/42/", "cc-l42"),
            ("http://chess.com/live/game/42", "cc-l42"),
            ("https://www.chess.com/daily/game/987654", "cc-d987654"),
            (
                "https://m.chess.com/game/live/42?username=someone",
                "cc-l42",
            ),
            ("https://www.chess.com/game/live/42#3", "cc-l42"),
            (
                "https://www.chess.com/analysis/game/live/42?tab=review",
                "cc-l42",
            ),
            ("https://www.chess.com/analysis/game/daily/42", "cc-d42"),
            ("  https://www.chess.com/game/live/42\n", "cc-l42"),
        ] {
            assert_eq!(pasted_game_link(link).as_deref(), Some(id), "{link}");
        }
        for link in [
            "https://www.chess.com/game/computer/42",
            "https://www.chess.com/game/live/abc",
            "https://www.chess.com/game/live",
            "https://www.chess.com/member/hikaru",
            "https://www.chess.com/game/live/42/extra",
            "https://api.chess.com/pub/game/live/42",
            "https://notchess.com/game/live/42",
            "https://lichess.org/game/live/42",
            "https://lichess.org/abcdEFGH",
        ] {
            assert_eq!(pasted_game_link(link), None, "{link}");
        }
    }

    #[test]
    fn ids_and_accounts_are_strict() {
        assert!(is_game_id("cc-l1"));
        assert!(is_game_id("cc-d12345678901234567890"));
        assert!(!is_game_id("cc-x1"));
        assert!(!is_game_id("cc-l"));
        assert!(!is_game_id("cc-l12a"));
        assert!(!is_game_id("abcd1234"));
        assert_eq!(
            game_id("https://www.chess.com/game/live/42/"),
            Some("cc-l42".into())
        );
        assert_eq!(
            game_id("https://www.chess.com/analysis/game/live/42"),
            Some("cc-l42".into())
        );
        assert_eq!(game_id("https://www.chess.com/game/computer/42"), None);
        assert_eq!(username_of("Hikaru@chess.com"), Some("Hikaru"));
        assert_eq!(username_of("Hikaru@Chess.com"), Some("Hikaru"));
        assert_eq!(username_of("Hikaru"), None);
        assert_eq!(username_of("ab@chess.com"), None);
        assert_eq!(username_of("a b@chess.com"), None);
        assert!(is_username("magnus_carlsen-1"));
        assert!(is_username("abc"));
        assert!(!is_username("ab"));
    }
}
