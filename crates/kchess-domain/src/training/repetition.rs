use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

use crate::decode::{Loose, Object, object};
use crate::js;
use crate::keyed::Keyed;
use crate::training::fsrs::{Grade, Memory};

pub const DAY_MS: f64 = 86_400_000.0;
const SM2_EASES: std::ops::RangeInclusive<f64> = 1.3..=2.5;
const SM2_VERSION: u64 = 1;
pub(crate) const MAX_INTERVAL_DAYS: f64 = 365.0;
pub const SCHEDULE_VERSION: u64 = 2;
pub(crate) const MAX_KEYS: usize = 200;
pub(crate) const MAX_LINES: usize = 2000;
pub(crate) const MAX_KEY_CHARS: usize = 200;
pub(crate) const MAX_LINE_CHARS: usize = 1300;

pub type RepertoireSchedule = Keyed<Keyed<Card>>;

pub type RepertoireMisses = Keyed<Keyed<serde_json::Number>>;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub memory: Memory,
    pub reviewed: f64,
    pub due: f64,
    pub reps: u32,
    pub lapses: u32,
}

impl Card {
    pub fn is_due(&self, now: f64) -> bool {
        self.due <= now
    }

    pub(crate) fn review(previous: Option<&Card>, correct: bool, now: f64) -> Card {
        let grade = if correct { Grade::Good } else { Grade::Again };
        if let Some(card) = previous
            && correct
            && !card.is_due(now)
        {
            return *card;
        }
        let memory = previous.map_or_else(
            || Memory::first(grade),
            |card| {
                let days = (now - card.reviewed) / DAY_MS;
                card.memory.reviewed(grade, days)
            },
        );
        let (reps, lapses) = previous.map_or((0, 0), |card| (card.reps, card.lapses));
        if !correct {
            return Card {
                memory,
                reviewed: now,
                due: now,
                reps: 0,
                lapses: lapses.saturating_add(1),
            };
        }
        let days = memory.days_until_due().round().clamp(1., MAX_INTERVAL_DAYS);
        Card {
            memory,
            reviewed: now,
            due: now + days * DAY_MS,
            reps: reps.saturating_add(1),
            lapses,
        }
    }

    fn decode(raw: StoredCard, version: u64) -> Option<Card> {
        let whole = |n: Loose<f64>| {
            n.0.filter(|n| *n >= 0.0 && n.fract() == 0.0)
                .map(|n| n.min(f64::from(u32::MAX)) as u32)
        };
        let due = raw.due.0.filter(|n| *n >= 0.0)?;
        let (memory, reviewed) = if version == SM2_VERSION {
            let interval = raw
                .interval
                .0
                .filter(|n| (0.0..=MAX_INTERVAL_DAYS).contains(n))?;
            let ease = raw.ease.0.filter(|n| SM2_EASES.contains(n))?;
            let memory = if interval == 0. {
                Memory::first(Grade::Again)
            } else {
                Memory::from_sm2(ease, interval)
            };
            (memory, (due - interval * DAY_MS).max(0.))
        } else {
            let Object(Some(memory)) = raw.memory else {
                return None;
            };
            let memory = Memory {
                stability: memory.stability.0?,
                difficulty: memory.difficulty.0?,
            };
            (
                Some(memory).filter(|memory| memory.is_valid())?,
                raw.reviewed.0.filter(|n| *n >= 0.0)?,
            )
        };
        Some(Card {
            memory,
            reviewed,
            due,
            reps: whole(raw.reps)?,
            lapses: whole(raw.lapses)?,
        })
    }
}

#[derive(Deserialize)]
struct StoredMemory {
    #[serde(default)]
    stability: Loose<f64>,
    #[serde(default)]
    difficulty: Loose<f64>,
}

fn no_memory() -> Object<StoredMemory> {
    Object(None)
}

#[derive(Deserialize)]
struct StoredCard {
    #[serde(default)]
    interval: Loose<f64>,
    #[serde(default)]
    ease: Loose<f64>,
    #[serde(default = "no_memory")]
    memory: Object<StoredMemory>,
    #[serde(default)]
    reviewed: Loose<f64>,
    #[serde(default)]
    due: Loose<f64>,
    #[serde(default)]
    reps: Loose<f64>,
    #[serde(default)]
    lapses: Loose<f64>,
}

#[derive(Deserialize)]
struct StoredSchedule {
    #[serde(default)]
    version: Loose<u64>,
    #[serde(default)]
    lines: Loose<Keyed<Object<Keyed<Object<StoredCard>>>>>,
}

pub fn replay(answers: impl IntoIterator<Item = (bool, f64)>) -> Option<Card> {
    answers.into_iter().fold(None, |card, (right, at)| {
        Some(Card::review(card.as_ref(), right, at))
    })
}

pub fn valid_line(line: &str) -> bool {
    let moves = match line.split_once(':') {
        Some((tag, moves)) => {
            if tag.len() != 8 || !tag.bytes().all(|b| b.is_ascii_hexdigit()) {
                return false;
            }
            moves
        }
        None => line,
    };
    let uci = |m: &str| {
        let b = m.as_bytes();
        (b.len() == 4 || (b.len() == 5 && b"qrbnk".contains(&b[4])))
            && (b'a'..=b'h').contains(&b[0])
            && (b'1'..=b'8').contains(&b[1])
            && (b'a'..=b'h').contains(&b[2])
            && (b'1'..=b'8').contains(&b[3])
    };
    !moves.is_empty() && line.len() <= MAX_LINE_CHARS && moves.split(' ').all(uci)
}

pub(crate) fn root_tag(fen: &str) -> String {
    let hash = fen.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    format!("{hash:08x}")
}

pub(crate) fn line_id(root_fen: &str, standard: bool, path: &str) -> String {
    if standard {
        path.to_string()
    } else {
        format!("{}:{path}", root_tag(root_fen))
    }
}

pub fn decode_schedule(raw: &Value) -> RepertoireSchedule {
    let mut result = Keyed::default();
    let Some(stored) = object::<StoredSchedule>(raw) else {
        return result;
    };
    let Some(version @ SM2_VERSION..=SCHEDULE_VERSION) = stored.version.0 else {
        return result;
    };
    let Some(keys) = stored.lines.0 else {
        return result;
    };
    for (key, Object(table)) in keys.0.into_iter().take(MAX_KEYS) {
        let Some(table) = table else {
            continue;
        };
        if key.is_empty() || js::utf16_len(&key) > MAX_KEY_CHARS {
            continue;
        }
        let cards = table
            .0
            .into_iter()
            .take(MAX_LINES)
            .filter(|(line, _)| valid_line(line))
            .filter_map(|(line, Object(card))| Some((line, Card::decode(card?, version)?)))
            .collect();
        result.insert(key, Keyed(cards));
    }
    result
}

pub fn encode_schedule(lines: &RepertoireSchedule) -> Value {
    json!({ "version": SCHEDULE_VERSION, "lines": lines })
}

pub fn record(
    schedule: &mut RepertoireSchedule,
    key: &str,
    line: &str,
    correct: bool,
    now: f64,
) -> Result<Card, crate::refusal::Refusal> {
    if key.is_empty() || js::utf16_len(key) > MAX_KEY_CHARS {
        return Err(crate::refusal::Refusal::RepertoireNameLength);
    }
    if !valid_line(line) {
        return Err(crate::refusal::Refusal::RepertoireLineNotUci);
    }
    if schedule.get(key).is_none() && schedule.len() >= MAX_KEYS {
        return Err(crate::refusal::Refusal::TooManyRepertoires);
    }
    let table = schedule.entry(key);
    let previous = table.get(line).copied();
    if previous.is_none() && table.len() >= MAX_LINES {
        let last = table
            .0
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.1.due.total_cmp(&b.1.1.due))
            .map(|(at, _)| at);
        if let Some(last) = last {
            table.0.remove(last);
        }
    }
    let card = Card::review(previous.as_ref(), correct, now);
    table.insert(line.to_string(), card);
    Ok(card)
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Summary {
    pub due: usize,
    pub new: usize,
    pub next_due: Option<f64>,
}

fn cards_by_line(table: &Keyed<Card>) -> HashMap<&str, &Card> {
    let mut cards = HashMap::with_capacity(table.len());
    for (line, card) in table.iter() {
        cards.entry(line).or_insert(card);
    }
    cards
}

pub fn summary<'a>(
    lines: impl IntoIterator<Item = &'a str>,
    table: Option<&Keyed<Card>>,
    now: f64,
) -> Summary {
    let cards = table.map(cards_by_line).unwrap_or_default();
    let mut summary = Summary::default();
    for line in lines {
        match cards.get(line) {
            None => summary.new += 1,
            Some(card) if card.is_due(now) => summary.due += 1,
            Some(card) => {
                summary.next_due = Some(summary.next_due.map_or(card.due, |d| d.min(card.due)));
            }
        }
    }
    summary
}

pub fn most_overdue(lines: &[&str], table: Option<&Keyed<Card>>, now: f64) -> Option<usize> {
    let cards = cards_by_line(table?);
    lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| Some((index, cards.get(line)?)))
        .filter(|(_, card)| card.is_due(now))
        .min_by(|a, b| a.1.due.total_cmp(&b.1.due))
        .map(|(index, _)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_800_000_000_000.0;

    #[test]
    fn lines_are_their_uci_moves() {
        assert!(valid_line("e2e4 e7e5 g1f3"));
        assert!(valid_line("e7e8q"));
        assert!(valid_line(&format!(
            "{}:e2e4",
            root_tag("8/8/8/8/8/8/8/K6k w - - 0 1")
        )));
        assert!(!valid_line(""));
        assert!(!valid_line("e2e4  e7e5"));
        assert!(!valid_line("e2e9"));
        assert!(!valid_line("xyz:e2e4"));
        assert!(!valid_line(&vec!["e2e4"; 300].join(" ")));
        assert_eq!(root_tag("a"), "e40c292c");
        assert_eq!(line_id("x", true, "e2e4"), "e2e4");
    }

    #[test]
    fn an_old_or_damaged_document_is_no_schedule() {
        assert!(decode_schedule(&Value::Null).is_empty());
        assert!(decode_schedule(&json!({ "white": {} })).is_empty());
        assert!(decode_schedule(&json!({ "version": 3, "lines": {} })).is_empty());
        let card = json!(Card::review(None, true, NOW));
        let raw = json!({ "version": SCHEDULE_VERSION, "lines": {
            "study:white": { "e2e4": card, "bad": card, "d2d4": { "memory": { "stability": 9 } } },
            "": { "e2e4": card },
            "list": [],
        }});
        assert_eq!(
            json!(decode_schedule(&raw)),
            json!({ "study:white": { "e2e4": card } })
        );
    }

    #[test]
    fn recording_keeps_the_schedule_bounded() {
        let mut schedule = RepertoireSchedule::default();
        record(&mut schedule, "s:white", "e2e4", true, NOW).expect("record");
        assert!(record(&mut schedule, "s:white", "nope", true, NOW).is_err());
        assert!(record(&mut schedule, "", "e2e4", true, NOW).is_err());
        let encoded = encode_schedule(&schedule);
        assert_eq!(decode_schedule(&encoded), schedule);

        let mut full = RepertoireSchedule::default();
        let mut table = Keyed::default();
        let square = |i: usize| format!("{}{}", char::from(b'a' + (i % 8) as u8), 1 + i / 8);
        for i in 0..MAX_LINES {
            let card = Card {
                due: NOW + (MAX_LINES - i) as f64,
                ..Card::review(None, true, NOW)
            };
            table.insert(format!("{}{}", square(i % 64), square(i / 64)), card);
        }
        assert_eq!(table.len(), MAX_LINES);
        full.insert("k".into(), table);
        record(&mut full, "k", "h7h8q", false, NOW).expect("record");
        let table = full.get("k").expect("table");
        assert_eq!(table.len(), MAX_LINES);
        assert!(table.get("h7h8q").is_some());
        assert!(table.get("a1a1").is_none(), "the line due last is dropped");
        assert!(table.get("b1a1").is_some() && table.get("h2h4").is_some());

        let mut many = RepertoireSchedule::default();
        for i in 0..MAX_KEYS {
            many.insert(format!("k{i}"), Keyed::default());
        }
        assert!(record(&mut many, "another", "e2e4", true, NOW).is_err());
        assert!(record(&mut many, "k0", "e2e4", true, NOW).is_ok());
    }

    #[test]
    fn a_repertoire_name_may_be_up_to_200_characters() {
        let longest = "é".repeat(MAX_KEY_CHARS);
        let too_long = "é".repeat(MAX_KEY_CHARS + 1);
        let mut schedule = RepertoireSchedule::default();
        assert!(record(&mut schedule, &longest, "e2e4", true, NOW).is_ok());
        assert!(record(&mut schedule, &too_long, "e2e4", true, NOW).is_err());

        let card = json!(Card::review(None, true, NOW));
        let raw = json!({ "version": SCHEDULE_VERSION, "lines": {
            (longest.clone()): { "e2e4": card },
            (too_long): { "e2e4": card },
        }});
        assert_eq!(
            json!(decode_schedule(&raw)),
            json!({ (longest): { "e2e4": card } })
        );
    }

    #[test]
    fn counts_in_a_stored_card_are_whole_and_not_negative() {
        let card = json!(Card::review(None, true, NOW));
        let with = |field: &str, value: Value| {
            let mut card = card.clone();
            card[field] = value;
            card
        };
        let raw = json!({ "version": SCHEDULE_VERSION, "lines": { "k": {
            "e2e4": card,
            "d2d4": with("reps", json!(1.5)),
            "c2c4": with("reps", json!(-1)),
            "g1f3": with("lapses", json!(-2.0)),
            "b1c3": with("lapses", json!(0.25)),
        }}});
        assert_eq!(
            json!(decode_schedule(&raw)),
            json!({ "k": { "e2e4": card } })
        );
    }

    #[test]
    fn a_right_answer_waits_longer_each_time_and_an_early_one_changes_nothing() {
        let days = |card: &Card| (card.due - card.reviewed) / DAY_MS;
        let first = Card::review(None, true, NOW);
        assert_eq!(days(&first), 2.);
        assert_eq!(Card::review(Some(&first), true, NOW + DAY_MS), first);
        let second = Card::review(Some(&first), true, first.due);
        let third = Card::review(Some(&second), true, second.due);
        assert_eq!((days(&second), days(&third)), (11., 46.));
        let mut known = third;
        for _ in 0..5 {
            known = Card::review(Some(&known), true, known.due);
        }
        assert_eq!(days(&known), MAX_INTERVAL_DAYS);

        let missed = Card::review(Some(&third), false, third.due);
        assert_eq!((missed.due, missed.reps, missed.lapses), (third.due, 0, 1));
        let again = Card::review(Some(&missed), true, missed.due);
        assert!(days(&again) < days(&second), "{again:?}");
        assert!(
            Card::review(Some(&missed), false, missed.due)
                .memory
                .stability
                < missed.memory.stability
        );
    }

    #[test]
    fn a_line_is_summed_up_by_its_first_card_and_the_first_of_two_as_overdue_is_drilled() {
        let due_at = |due| Card {
            due,
            ..Card::review(None, true, NOW)
        };
        let table = Keyed(vec![
            ("later".to_string(), due_at(NOW + 2.)),
            ("late".to_string(), due_at(NOW - 5.)),
            ("late".to_string(), due_at(NOW + 1.)),
            ("as late".to_string(), due_at(NOW - 5.)),
            ("not drilled".to_string(), due_at(NOW - 9.)),
        ]);
        let lines = ["new", "later", "as late", "late", "late"];
        let expected = Summary {
            due: 3,
            new: 1,
            next_due: Some(NOW + 2.),
        };
        assert_eq!(summary(lines, Some(&table), NOW), expected);
        assert_eq!(summary(lines, Some(&table), NOW + 2.).due, 4);
        assert_eq!(summary(lines, None, NOW).new, 5);
        assert_eq!(most_overdue(&lines, Some(&table), NOW), Some(2));
        assert_eq!(most_overdue(&lines, Some(&table), NOW - 9.), None);
        assert_eq!(most_overdue(&lines, None, NOW), None);
    }

    #[test]
    fn a_schedule_from_before_fsrs_keeps_when_each_line_is_due() {
        let raw = json!({ "version": 1, "lines": { "k": {
            "e2e4": { "interval": 30, "ease": 2.5, "due": NOW, "reps": 4, "lapses": 0 },
            "d2d4": { "interval": 0, "ease": 1.3, "due": NOW, "reps": 0, "lapses": 6 },
            "c2c4": { "interval": 30, "ease": 9, "due": NOW, "reps": 4, "lapses": 0 },
        }}});
        let read = decode_schedule(&raw);
        let table = read.get("k").expect("the repertoire");
        assert_eq!(table.len(), 2);
        let learned = table.get("e2e4").expect("learned");
        assert_eq!((learned.due, learned.reps), (NOW, 4));
        assert_eq!(learned.memory.stability, 30.);
        assert_eq!(learned.reviewed, NOW - 30. * DAY_MS);
        let lapsed = table.get("d2d4").expect("lapsed");
        assert_eq!((lapsed.due, lapsed.lapses), (NOW, 6));
        let next = |card: &Card| Card::review(Some(card), true, NOW).due;
        assert!(next(learned) > NOW + 60. * DAY_MS);
        assert_eq!(next(lapsed), NOW + DAY_MS);
        assert_eq!(decode_schedule(&encode_schedule(&read)), read);
    }

    mod by_value {
        use super::super::*;

        fn card_of(raw: &Value) -> Option<Card> {
            let field = |name: &str| {
                raw.get(name)
                    .and_then(Value::as_f64)
                    .filter(|n| n.is_finite())
            };
            let whole = |name: &str| {
                field(name)
                    .filter(|n| *n >= 0.0 && n.fract() == 0.0)
                    .map(|n| n.min(f64::from(u32::MAX)) as u32)
            };
            let memory = raw.get("memory")?.as_object()?;
            let part = |name: &str| memory.get(name).and_then(Value::as_f64);
            let card = Card {
                memory: Memory {
                    stability: part("stability")?,
                    difficulty: part("difficulty")?,
                },
                reviewed: field("reviewed").filter(|n| *n >= 0.0)?,
                due: field("due").filter(|n| *n >= 0.0)?,
                reps: whole("reps")?,
                lapses: whole("lapses")?,
            };
            if !card.memory.is_valid() {
                return None;
            }
            Some(card)
        }

        pub(super) fn decode_schedule(raw: &Value) -> RepertoireSchedule {
            let mut result = Keyed::default();
            let version = raw.get("version").and_then(Value::as_u64);
            if version != Some(SM2_VERSION) && version != Some(SCHEDULE_VERSION) {
                return result;
            }
            let Some(keys) = raw.get("lines").and_then(Value::as_object) else {
                return result;
            };
            for (key, table) in keys.iter().take(MAX_KEYS) {
                let Some(table) = table.as_object() else {
                    continue;
                };
                if key.is_empty() || js::utf16_len(key) > MAX_KEY_CHARS {
                    continue;
                }
                let cards = table
                    .iter()
                    .take(MAX_LINES)
                    .filter(|(line, _)| version == Some(SCHEDULE_VERSION) && valid_line(line))
                    .filter_map(|(line, card)| Some((line.clone(), card_of(card)?)))
                    .collect();
                result.insert(key.clone(), Keyed(cards));
            }
            result
        }
    }

    #[test]
    fn schedules_read_as_before() {
        let card = json!({ "memory": { "stability": 6.5, "difficulty": 4 },
            "reviewed": 1_699_000_000_000_u64, "due": 1_700_000_000_000_u64,
            "reps": 2, "lapses": 1 });
        let recorded = json!({ "version": SCHEDULE_VERSION, "lines": {
            "study1:white": { "e2e4 e7e5": card.clone(), "d2d4": card.clone() },
            "study2:black": { "0123abcd:e2e4": card.clone() },
            "": { "e2e4": card.clone() },
            "study3:white": { "not a line": card.clone(), "g1f3": card },
        } });
        let mut checked = 0;
        for case in crate::decode::cases::variants(&recorded) {
            assert_eq!(
                decode_schedule(&case),
                by_value::decode_schedule(&case),
                "{case}"
            );
            checked += 1;
        }
        assert!(checked > 800, "{checked}");
        assert_eq!(decode_schedule(&recorded).len(), 3);
    }
}
