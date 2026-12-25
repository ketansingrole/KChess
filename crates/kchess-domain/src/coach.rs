use std::collections::HashSet;

use serde::Serialize;
use shakmaty::variant::VariantPosition;
use shakmaty::{Position, Role};

use crate::records::review::StoredReview;
use crate::rules;
use crate::said::{self, Said};
use crate::tactics::{self, LineFacts, MoveFacts, Tactic};

const INSTRUCTIONS: &str = "You are a chess coach explaining a position to a club player. Use \
only the facts given: never mention a move, piece or tactic they do not contain, and never \
calculate variations of your own. Name moves exactly as written in the facts. Answer in two to \
four plain sentences, with no heading, list or markdown.";
const NUDGE_INSTRUCTIONS: &str = "You are a chess coach giving a hint for a puzzle. Point at the \
idea in one plain sentence. Never name a move, a square or the piece to move.";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowed {
    pub moves: HashSet<String>,
    pub squares: HashSet<String>,
    pub secret: HashSet<String>,
    pub fork: bool,
    pub pin: bool,
    pub skewer: bool,
    pub discovery: bool,
    pub mate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Brief {
    pub instructions: &'static str,
    pub input: String,
    pub allowed: Allowed,
}

fn bare(san: &str) -> String {
    san.trim_end_matches(['+', '#', '!', '?']).to_string()
}

fn is_square(token: &str) -> bool {
    matches!(token.as_bytes(), [b'a'..=b'h', b'1'..=b'8'])
}

fn joined_squares(token: &str) -> Option<[&str; 2]> {
    let (from, to) = token
        .split_once('-')
        .or_else(|| token.split_at_checked(2))?;
    let to = to.trim_end_matches(['q', 'r', 'b', 'n']);
    (is_square(from) && is_square(to)).then_some([from, to])
}

fn is_move_like(token: &str) -> bool {
    if token == "O-O" || token == "O-O-O" {
        return true;
    }
    let (token, promotes) = token
        .split_once('=')
        .map_or((token, false), |(played, _)| (played, true));
    if promotes && is_square(token) {
        return true;
    }
    if let Some([from, to]) = joined_squares(token) {
        let along_a_file = from.as_bytes()[0] == to.as_bytes()[0];
        return promotes || along_a_file || !token.contains('-');
    }
    let Some(square) = token.len().checked_sub(2).and_then(|at| token.get(at..)) else {
        return false;
    };
    if token.len() < 3 || !is_square(square) {
        return false;
    }
    let first = token.as_bytes()[0];
    matches!(first, b'K' | b'Q' | b'R' | b'B' | b'N')
        || (first.is_ascii_lowercase() && token.contains('x'))
}

fn see(pos: &VariantPosition, allowed: &mut Allowed) {
    let board = pos.board();
    for square in board.occupied() {
        allowed.squares.insert(square.to_string());
        if let Some(piece) = board.piece_at(square)
            && piece.role != Role::Pawn
        {
            let letter = piece.role.upper_char();
            allowed.moves.insert(format!("{letter}{square}"));
        }
    }
}

fn see_line<S: AsRef<str>>(start: &VariantPosition, line: &[S], allowed: &mut Allowed) {
    see(start, allowed);
    let mut pos = start.clone();
    for text in line {
        let Some(played) =
            rules::parse_uci(text.as_ref()).and_then(|uci| rules::legal_move(&pos, uci))
        else {
            break;
        };
        allowed.squares.insert(played.to().to_string());
        let san = rules::san_and_play(&mut pos, played);
        allowed.mate |= san.ends_with('#');
        allowed.moves.insert(bare(&san));
        see(&pos, allowed);
    }
}

fn credit(line: &LineFacts, allowed: &mut Allowed) {
    for tactic in &line.tactics {
        match tactic {
            Tactic::Fork { .. } => allowed.fork = true,
            Tactic::Pin { .. } => allowed.pin = true,
            Tactic::Skewer { .. } => allowed.skewer = true,
            Tactic::Discovery { .. } => allowed.discovery = true,
            Tactic::Hanging { .. } => {}
        }
    }
}

pub fn check_reply(reply: &str, allowed: &Allowed) -> bool {
    if reply.trim().is_empty() {
        return false;
    }
    for raw in reply.split(|c: char| !(c.is_alphanumeric() || "+#=-".contains(c))) {
        let token = bare(raw.trim_matches('-'));
        if allowed.secret.contains(&token) {
            return false;
        }
        if let Some(squares) = joined_squares(&token)
            && squares.iter().any(|square| {
                allowed.secret.contains(*square) || !allowed.squares.contains(*square)
            })
        {
            return false;
        }
        if is_square(&token) {
            if !allowed.squares.contains(&token) {
                return false;
            }
        } else if is_move_like(&token) && !allowed.moves.contains(&token) {
            return false;
        }
        let word = token.to_lowercase();
        let claims = |stems: &[&str]| stems.iter().any(|stem| word.starts_with(stem));
        if claims(&["deflect", "decoy", "zwischen"])
            || (!allowed.skewer && claims(&["skewer"]))
            || (!allowed.discovery && claims(&["discover"]))
            || (!allowed.fork && claims(&["fork"]))
            || (!allowed.pin && (word == "pin" || claims(&["pins", "pinn"])))
            || (!allowed.mate && (word.contains("mate") && !claims(&["material", "ultimate"])))
        {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedMove {
    pub range: std::ops::Range<usize>,
    pub uci: String,
    pub fen: String,
}

struct Ply {
    san: String,
    uci: String,
    fen: String,
}

fn plies<S: AsRef<str>>(start: &VariantPosition, line: &[S]) -> Vec<Ply> {
    let mut pos = start.clone();
    let mut plies = Vec::new();
    for text in line {
        let Some(played) =
            rules::parse_uci(text.as_ref()).and_then(|uci| rules::legal_move(&pos, uci))
        else {
            break;
        };
        let san = rules::san_and_play(&mut pos, played);
        plies.push(Ply {
            san: bare(&san),
            uci: text.as_ref().to_string(),
            fen: rules::make_fen(&pos),
        });
    }
    plies
}

pub fn named_moves<S: AsRef<str>>(reply: &str, fen: &str, lines: &[Vec<S>]) -> Vec<NamedMove> {
    let Some(start) = rules::standard_from_fen(fen) else {
        return Vec::new();
    };
    let lines: Vec<Vec<Ply>> = lines.iter().map(|line| plies(&start, line)).collect();
    let mut named = Vec::new();
    let mut last: Option<(usize, usize)> = None;
    let mut token_start = None;
    let in_token = |c: char| c.is_alphanumeric() || "+#=-".contains(c);
    for (at, c) in reply
        .char_indices()
        .chain(std::iter::once((reply.len(), ' ')))
    {
        if in_token(c) {
            token_start.get_or_insert(at);
            continue;
        }
        let Some(from) = token_start.take() else {
            continue;
        };
        let raw = &reply[from..at];
        let trimmed = raw.trim_matches('-');
        let begin = from + (raw.len() - raw.trim_start_matches('-').len());
        let san = bare(trimmed);
        let found = |line: usize, ply: usize| lines[line].get(ply).is_some_and(|p| p.san == san);
        let next = last
            .map(|(line, ply)| (line, ply + 1))
            .filter(|&(l, p)| found(l, p));
        let later = || {
            let (line, ply) = last?;
            (ply + 1..lines[line].len())
                .find(|&p| found(line, p))
                .map(|p| (line, p))
        };
        let first = || {
            (0..lines.len()).find_map(|line| {
                (0..lines[line].len())
                    .find(|&p| found(line, p))
                    .map(|p| (line, p))
            })
        };
        if let Some((line, ply)) = next.or_else(later).or_else(first) {
            let ply_of = &lines[line][ply];
            named.push(NamedMove {
                range: begin..begin + trimmed.len(),
                uci: ply_of.uci.clone(),
                fen: ply_of.fen.clone(),
            });
            last = Some((line, ply));
        }
    }
    named
}

fn tactic_words(tactic: &Tactic, missed: bool) -> Said {
    let verb = if missed { "missed" } else { "allows" };
    match tactic {
        Tactic::Fork { san, targets, .. } => said::coach_fork(
            verb,
            san.as_str(),
            said::listed(targets.iter().map(|target| Said::data(target.clone()))),
        ),
        Tactic::Pin {
            role,
            pinned,
            behind,
            ..
        } => said::coach_pin(verb, *role, pinned.as_str(), behind.as_str()),
        Tactic::Skewer {
            san, front, won, ..
        } => said::coach_skewer(verb, san.as_str(), front.as_str(), won.as_str()),
        Tactic::Discovery { san, target, .. } => {
            said::coach_discovery(verb, san.as_str(), target.as_str())
        }
        Tactic::Hanging { role, san, .. } if missed => {
            said::coach_missed_winning_piece(san.as_str(), *role)
        }
        Tactic::Hanging { role, san, .. } => said::coach_loses_piece(*role, san.as_str()),
    }
}

pub(crate) fn reason(facts: &MoveFacts) -> Option<Said> {
    if let Some(moves) = facts.mated_in {
        return Some(said::coach_allows_mate_in(moves));
    }
    if let Some(moves) = facts.missed_mate {
        return Some(said::coach_missed_mate_in(moves));
    }
    if let Some(line) = &facts.refutation {
        if line.ends_in_mate() {
            return Some(said::COACH_ALLOWS_MATE);
        }
        if let Some(tactic) = line.tactics.first() {
            return Some(tactic_words(tactic, false));
        }
        if line.material > 0 {
            return Some(said::coach_loses_material(line.material));
        }
    }
    let line = facts.better.as_ref()?;
    if line.ends_in_mate() {
        return Some(said::COACH_MISSED_MATE);
    }
    if let Some(tactic) = line.tactics.first() {
        return Some(tactic_words(tactic, true));
    }
    let first = line.san.first()?;
    (line.material > 0).then(|| said::coach_missed_winning_material(first.as_str(), line.material))
}

pub(crate) fn clue(line: &LineFacts) -> Said {
    match line.tactics.first() {
        Some(Tactic::Fork { .. }) => said::COACH_LOOK_FOR_A_FORK,
        Some(Tactic::Pin { .. }) => said::COACH_LOOK_FOR_A_PIN,
        Some(Tactic::Skewer { .. }) => said::COACH_LOOK_FOR_A_SKEWER,
        Some(Tactic::Discovery { .. }) => said::COACH_LOOK_FOR_A_DISCOVERED_ATTACK,
        Some(Tactic::Hanging { .. }) => said::COACH_SOMETHING_IS_UNDEFENDED,
        None if line.ends_in_mate() => said::COACH_THERE_IS_A_FORCED_MATE,
        None if line.material > 0 => said::COACH_THERE_IS_MATERIAL_TO_WIN,
        None => said::COACH_LOOK_FOR_THE_MOST_FORCING_MOVE,
    }
}

fn line_text(title: &str, line: &LineFacts) -> String {
    let tactics = line
        .tactics
        .iter()
        .map(|tactic| tactic_words(tactic, false).english())
        .collect::<Vec<_>>()
        .join(" ");
    let outcome = if line.ends_in_mate() {
        "It ends in checkmate.".to_string()
    } else if line.material > 0 {
        format!("Material won: {}.", line.material)
    } else {
        String::new()
    };
    format!("{title}: {}. {outcome} {tactics}\n", line.san.join(" "))
}

pub fn move_brief<S: AsRef<str>, T: AsRef<str>>(
    fen: &str,
    played: &str,
    best: &[S],
    refutation: &[T],
    mates: tactics::Mates,
) -> Option<(MoveFacts, Brief)> {
    let facts = tactics::move_facts(fen, played, best, refutation, mates)?;
    let start = rules::standard_from_fen(fen)?;
    let mut allowed = Allowed::default();
    see_line(&start, &[played], &mut allowed);
    see_line(&start, best, &mut allowed);
    let mut after = start;
    let chosen = rules::parse_uci(played).and_then(|uci| rules::legal_move(&after, uci))?;
    after.play_unchecked(chosen);
    see_line(&after, refutation, &mut allowed);
    allowed.mate |= facts.mated_in.is_some() || facts.missed_mate.is_some();
    let mut input = format!("Position (FEN): {fen}\nMove played: {}\n", facts.san);
    if let Some(line) = &facts.refutation {
        credit(line, &mut allowed);
        input += &line_text("The opponent's best reply line", line);
    }
    if let Some(line) = &facts.better {
        credit(line, &mut allowed);
        input += &line_text("The better line for the player", line);
    }
    if let Some(moves) = facts.mated_in {
        input += &format!("The move allows forced mate in {moves}.\n");
    }
    if let Some(moves) = facts.missed_mate {
        input += &format!("The move missed forced mate in {moves}.\n");
    }
    input += "Explain what the player missed, why it matters, and the idea behind the better move.";
    Some((
        facts,
        Brief {
            instructions: INSTRUCTIONS,
            input,
            allowed,
        },
    ))
}

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct ReviewMoment {
    pub reason: Option<Said>,
    pub request: MoveRequest,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MoveRequest {
    pub kind: &'static str,
    pub fen: String,
    pub played: String,
    pub best: Vec<String>,
    pub refutation: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mate_before: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mate_after: Option<i32>,
}

pub fn review_moment(review: &StoredReview, index: usize) -> Option<ReviewMoment> {
    let mut start = rules::standard_from_fen(&review.fen)?;
    for played in review.moves.get(..index)? {
        let chosen = rules::parse_uci(played).and_then(|uci| rules::legal_move(&start, uci))?;
        start.play_unchecked(chosen);
    }
    let tactics::Moment {
        fen,
        played,
        best,
        refutation,
        mates,
    } = tactics::moment(review, index, rules::make_fen(&start))?;
    let facts = tactics::move_facts(&fen, played, &best, &refutation, mates)?;
    Some(ReviewMoment {
        reason: reason(&facts),
        request: MoveRequest {
            kind: "move",
            fen,
            played: played.to_string(),
            best,
            refutation,
            mate_before: mates.before,
            mate_after: mates.after,
        },
    })
}

pub fn nudge_brief<S: AsRef<str>>(fen: &str, solution: &[S]) -> Option<Brief> {
    let line = tactics::puzzle_facts(fen, solution)?;
    let start = rules::standard_from_fen(fen)?;
    let mut allowed = Allowed::default();
    see(&start, &mut allowed);
    allowed.mate = line.ends_in_mate();
    credit(&line, &mut allowed);
    let first = rules::parse_uci(solution.first()?.as_ref())
        .and_then(|uci| rules::legal_move(&start, uci))?;
    allowed.secret.insert(first.to().to_string());
    if let Some(from) = first.from() {
        allowed.secret.insert(from.to_string());
    }
    allowed.secret.insert(bare(line.san.first()?));
    let input = format!(
        "Position (FEN): {fen}\nThe idea: {}\nGive a hint towards this idea.",
        clue(&line).english(),
    );
    Some(Brief {
        instructions: NUDGE_INSTRUCTIONS,
        input,
        allowed,
    })
}

pub fn solution_brief<S: AsRef<str>>(fen: &str, solution: &[S]) -> Option<Brief> {
    let line = tactics::puzzle_facts(fen, solution)?;
    let start = rules::standard_from_fen(fen)?;
    let mut allowed = Allowed::default();
    see_line(&start, solution, &mut allowed);
    credit(&line, &mut allowed);
    let input = format!(
        "Position (FEN): {fen}\n{}Explain why this solution works.",
        line_text("The solution", &line),
    );
    Some(Brief {
        instructions: INSTRUCTIONS,
        input,
        allowed,
    })
}

pub fn wrong_brief<S: AsRef<str>, T: AsRef<str>>(
    fen: &str,
    solution: &[S],
    played: &str,
    refutation: &[T],
) -> Option<Brief> {
    let (facts, mut brief) =
        move_brief(fen, played, solution, refutation, tactics::Mates::default())?;
    brief.input = brief.input.replace(
        "Explain what the player missed, why it matters, and the idea behind the better move.",
        "Explain why the move played fails, without giving the better move away.",
    );
    let better = tactics::puzzle_facts(fen, solution)?;
    brief.allowed.secret.insert(bare(better.san.first()?));
    if better.ends_in_mate() {
        brief.allowed.mate = true;
        brief.input += "\nThe position had a forced mate, and the move played gives it up.";
    } else if better.material > 0 {
        brief.input += &format!(
            "\nThe position offered {}, and the move played misses it. {}",
            said::coach_points_of_material(better.material).english(),
            clue(&better).english(),
        );
    }
    let reply_achieves_nothing = facts
        .refutation
        .as_ref()
        .is_none_or(|line| line.material <= 0 && line.tactics.is_empty() && !line.ends_in_mate());
    brief.input = brief
        .input
        .lines()
        .filter(|line| {
            !line.starts_with("The better line")
                && !(reply_achieves_nothing && line.starts_with("The opponent's best reply line"))
        })
        .collect::<Vec<_>>()
        .join("\n");
    Some(brief)
}

pub fn puzzle_clue<S: AsRef<str>>(fen: &str, solution: &[S]) -> Option<Said> {
    crate::tactics::puzzle_facts(fen, solution).map(|line| clue(&line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::tests::stored;
    use crate::tactics::Mates;
    use serde_json::json;

    const FORK: &str = "r3k3/pp3ppp/8/1N6/8/8/PPP2PPP/4K3 w - - 0 1";

    fn king_move_that_missed_the_fork() -> Brief {
        move_brief(
            FORK,
            "e1e2",
            &["b5c7", "e8d7", "c7a8"],
            &["e8d7"],
            Mates::default(),
        )
        .unwrap()
        .1
    }

    #[test]
    fn a_move_later_in_the_same_line_is_preferred() {
        const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
        let first = vec!["d2d4", "d7d5"];
        let second = vec!["e2e4", "d7d5", "d2d4"];
        let reply = "Here e4 and then d4.";
        let named = named_moves(reply, START, &[first, second]);
        assert_eq!(named[1].uci, "d2d4");
        assert_eq!(
            named[1].fen,
            "rnbqkbnr/ppp1pppp/8/3p4/3PP3/8/PPP2PPP/RNBQKBNR b KQkq - 0 2"
        );
        let best = vec!["g1f3"];
        let played = vec!["e2e4", "e7e5", "g1f3"];
        let again = named_moves("e4 e5 Nf3, and Nf3 at once.", START, &[best, played]);
        assert_eq!(
            again[3].fen,
            "rnbqkbnr/pppppppp/8/8/8/5N2/PPPPPPPP/RNBQKB1R b KQkq - 1 1"
        );
        assert_eq!(
            again[2].fen,
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2"
        );
        let dashed = "So --e4- it is.";
        let named = named_moves(dashed, START, &[vec!["e2e4"]]);
        assert_eq!(named[0].range, 5..7);
        assert_eq!(&dashed[named[0].range.clone()], "e4");
        assert!(named_moves("e4", "not a fen", &[vec!["e2e4"]]).is_empty());
        assert!(named_moves("Nothing here.", START, &[vec!["e2e4"]]).is_empty());
    }

    #[test]
    fn invented_moves_squares_and_tactics_are_rejected() {
        let allowed = king_move_that_missed_the_fork().allowed;
        for reply in [
            "Bxf7+ was the winning move.",
            "The knight belonged on d4.",
            "This pins the rook.",
            "A skewer wins the rook.",
            "White had mate.",
            "   ",
        ] {
            assert!(!check_reply(reply, &allowed), "{reply}");
        }
    }

    #[test]
    fn a_skewer_or_a_discovered_attack_may_be_named_only_where_the_line_has_one() {
        let named = |fen: &str, line: &[&str]| {
            let brief = nudge_brief(fen, line).unwrap();
            (
                check_reply("There is a skewer here.", &brief.allowed),
                check_reply("Think of a discovered attack.", &brief.allowed),
            )
        };
        let skewer = ["h2d2", "d5e5", "d2d8", "e5e4"];
        assert_eq!(
            named("3r4/8/8/3k4/8/8/7R/4K3 w - - 0 1", &skewer),
            (true, false)
        );
        let discovery = ["d4a7", "e8f7", "d1d8", "f7g6"];
        assert_eq!(
            named("3qk3/p7/8/8/3B4/8/8/3RK3 w - - 0 1", &discovery),
            (false, true)
        );
        assert_eq!(named(FORK, &["b5c7", "e8d7", "c7a8"]), (false, false));
    }

    #[test]
    fn a_nudge_never_gives_the_answer() {
        let solution = ["b5c7", "e8d7", "c7a8"];
        let brief = nudge_brief(FORK, &solution).unwrap();
        assert!(!brief.input.contains("Nc7"), "{}", brief.input);
        assert!(check_reply("A fork is in the air.", &brief.allowed));
        assert!(!check_reply("Try Nc7.", &brief.allowed));
        assert!(!check_reply("The knight wants c7.", &brief.allowed));
        assert!(!check_reply("Move from b5.", &brief.allowed));
    }

    #[test]
    fn a_review_moment_reads_the_lines_around_a_move() {
        let review = json!({
            "fen": FORK,
            "moves": ["a2a3", "e8e7", "e1e2"],
            "evals": [
                { "cp": 0 },
                { "cp": 0 },
                { "cp": 500, "pv": ["b5c7", "e7d7", "c7a8"] },
                { "cp": 0, "pv": ["e7d7"] },
            ],
        });
        let review = stored(review);
        let moment = review_moment(&review, 2).unwrap();
        assert_eq!(moment.request.played, "e1e2");
        assert_eq!(moment.request.best[0], "b5c7");
        assert_eq!(moment.request.refutation[0], "e7d7");
        assert_eq!(
            moment.reason.map(|reason| reason.english()).as_deref(),
            Some("Missed Nc7, winning 5 points of material.")
        );
        assert!(review_moment(&review, 3).is_none());
    }

    const FWQJU: &str = "5R2/5Bp1/5b1k/4p2p/5p2/6P1/P2rrP1P/5RK1 w - - 0 1";
    const FWQJU_LINE: [&str; 5] = ["f8h8", "h6g5", "h8h5", "g5g4", "f2f3"];

    #[test]
    fn a_line_that_mates_is_about_the_mate() {
        let before_the_pawn_capture = "7R/5Bp1/5b2/4p1kp/5p2/6P1/P2rrP1P/5RK1 w - - 2 2";
        let line = tactics::puzzle_facts(before_the_pawn_capture, &FWQJU_LINE[2..]).unwrap();
        assert_eq!(clue(&line), said::COACH_THERE_IS_A_FORCED_MATE);
        assert_eq!(line.material, 0);

        let input = solution_brief(FWQJU, &FWQJU_LINE).unwrap().input;
        assert!(input.contains("It ends in checkmate."), "{input}");
        assert!(!input.contains("Material"), "{input}");
    }

    #[test]
    fn a_wrong_move_is_told_it_gave_up_the_mate() {
        let brief = wrong_brief(FWQJU, &FWQJU_LINE, "g3f4", &["g7g6"]).unwrap();
        assert!(brief.input.contains("forced mate"), "{}", brief.input);
        assert!(!brief.input.contains("Material"), "{}", brief.input);
        assert!(!brief.input.contains("Rh8"), "{}", brief.input);
        assert!(check_reply("That gives up a forced mate.", &brief.allowed));
        assert!(!check_reply("Rh8 was the move.", &brief.allowed));
    }

    #[test]
    fn a_wrong_move_is_told_what_it_missed_and_no_quiet_reply() {
        let best = ["b5c7", "e8d7", "c7a8"];
        let brief = wrong_brief(FORK, &best, "e1e2", &["e8d7"]).unwrap();
        assert!(
            brief.input.contains("5 points of material"),
            "{}",
            brief.input
        );
        assert!(brief.input.contains("Look for a fork."), "{}", brief.input);
        assert!(!brief.input.contains("Kd7"), "{}", brief.input);
        assert!(!brief.input.contains("Nc7"), "{}", brief.input);
    }

    #[test]
    fn a_forced_mate_in_the_facts_allows_the_word_mate() {
        let (facts, brief) = move_brief(
            "4k3/8/8/8/8/8/8/4K2R b - - 0 1",
            "e8d8",
            &[] as &[&str],
            &[] as &[&str],
            Mates {
                before: None,
                after: Some(2),
            },
        )
        .unwrap();
        assert_eq!(facts.mated_in, Some(2));
        assert!(brief.allowed.mate);
        let (facts, brief) = move_brief(
            "4k3/8/8/8/8/8/8/4K2R w - - 0 1",
            "e1e2",
            &[] as &[&str],
            &[] as &[&str],
            Mates {
                before: Some(4),
                after: Some(0),
            },
        )
        .unwrap();
        assert_eq!(facts.missed_mate, Some(4));
        assert!(brief.allowed.mate);
        let (_, brief) = move_brief(
            "4k3/8/8/8/8/8/8/4K2R w - - 0 1",
            "e1e2",
            &[] as &[&str],
            &[] as &[&str],
            Mates::default(),
        )
        .unwrap();
        assert!(!brief.allowed.mate);
    }

    #[test]
    fn an_invented_promotion_or_a_move_written_from_square_to_square_is_rejected() {
        let allowed = king_move_that_missed_the_fork().allowed;
        for reply in [
            "b8=Q wins at once.",
            "Play d2-d4.",
            "Then c2c3.",
            "Take on a7-b8=Q.",
        ] {
            assert!(!check_reply(reply, &allowed), "{reply}");
        }
        assert!(check_reply("White is well-placed for the fork.", &allowed));
        let queens = move_brief(
            "4k3/1P6/8/8/8/8/8/4K3 w - - 0 1",
            "b7b8q",
            &[] as &[&str],
            &[] as &[&str],
            Mates::default(),
        )
        .unwrap()
        .1;
        assert!(check_reply("With b8=Q+ White is winning.", &queens.allowed));
    }

    #[test]
    fn a_nudge_keeps_its_squares_when_they_are_joined() {
        let brief = nudge_brief("4k3/8/8/8/8/8/4P3/4K3 w - - 0 1", &["e2e4", "e8d7"]).unwrap();
        for reply in ["Think of e2-e4.", "Look along b1-e4."] {
            assert!(!check_reply(reply, &brief.allowed), "{reply}");
        }
    }
}
