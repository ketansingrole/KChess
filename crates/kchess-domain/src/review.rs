use std::ops::Range;

use serde::Serialize;
use serde_json::Number;
use shakmaty::variant::VariantPosition;
use shakmaty::{Bitboard, Color, Move, Position, Rank};

use crate::pgn::Game;
use crate::records::review::{
    Judgment, ReviewEval, ReviewSide, ReviewSource, ReviewSummary, StoredReview, review_key,
};
use crate::variant::Variant;
use crate::{js, replay, rules};

#[inline]
fn madd(a: f64, b: f64, c: f64) -> f64 {
    #[cfg(target_arch = "aarch64")]
    {
        a.mul_add(b, c)
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        a * b + c
    }
}

#[allow(
    clippy::excessive_precision,
    clippy::approx_constant,
    clippy::collapsible_if
)]
fn js_exp(x: f64) -> f64 {
    const HALF: [f64; 2] = [0.5, -0.5];
    const O_THRESHOLD: f64 = 7.097_827_128_933_839_730_96e2;
    const U_THRESHOLD: f64 = -7.451_332_191_019_411_084_20e2;
    const LN2_HI: [f64; 2] = [
        6.931_471_803_691_238_164_90e-1,
        -6.931_471_803_691_238_164_90e-1,
    ];
    const LN2_LO: [f64; 2] = [
        1.908_214_929_270_587_700_02e-10,
        -1.908_214_929_270_587_700_02e-10,
    ];
    const INV_LN2: f64 = 1.442_695_040_888_963_387_00;
    const P1: f64 = 1.666_666_666_666_660_190_37e-1;
    const P2: f64 = -2.777_777_777_701_559_338_42e-3;
    const P3: f64 = 6.613_756_321_437_934_361_17e-5;
    const P4: f64 = -1.653_390_220_546_525_153_90e-6;
    const P5: f64 = 4.138_136_797_057_238_460_39e-8;
    const E: f64 = std::f64::consts::E;
    const HUGE: f64 = 1.0e300;
    const TWO_M1000: f64 = 9.332_636_185_032_188_789_90e-302;
    const TWO_1023: f64 = 8.988_465_674_311_579_538_65e307;

    let bits = x.to_bits();
    let mut hx = (bits >> 32) as u32;
    let xsb = ((hx >> 31) & 1) as usize;
    hx &= 0x7fff_ffff;
    let (mut hi, mut lo, mut k) = (0.0, 0.0, 0i32);
    let mut x = x;
    if hx >= 0x4086_2E42 {
        if hx >= 0x7ff0_0000 {
            let lx = bits as u32;
            if ((hx & 0xf_ffff) | lx) != 0 {
                return x + x;
            }
            return if xsb == 0 { x } else { 0.0 };
        }
        if x > O_THRESHOLD {
            return HUGE * HUGE;
        }
        if x < U_THRESHOLD {
            return TWO_M1000 * TWO_M1000;
        }
    }
    if hx > 0x3fd6_2e42 {
        if hx < 0x3FF0_A2B2 {
            if x == 1.0 {
                return E;
            }
            hi = x - LN2_HI[xsb];
            lo = LN2_LO[xsb];
            k = 1 - xsb as i32 - xsb as i32;
        } else {
            k = madd(INV_LN2, x, HALF[xsb]) as i32;
            let t = f64::from(k);
            hi = madd(-t, LN2_HI[0], x);
            lo = t * LN2_LO[0];
        }
        x = hi - lo;
    } else if hx < 0x3e30_0000 {
        if HUGE + x > 1.0 {
            return 1.0 + x;
        }
    }
    let t = x * x;
    let twopk = if k >= -1021 {
        f64::from_bits(u64::from((0x3ff0_0000 + (k << 20)) as u32) << 32)
    } else {
        f64::from_bits(u64::from((0x3ff0_0000 + ((k + 1000) << 20)) as u32) << 32)
    };
    let c = madd(
        -t,
        madd(t, madd(t, madd(t, madd(t, P5, P4), P3), P2), P1),
        x,
    );
    if k == 0 {
        return 1.0 - ((x * c) / (c - 2.0) - x);
    }
    let y = 1.0 - ((lo - (x * c) / (2.0 - c)) - hi);
    if k >= -1021 {
        if k == 1024 {
            return y * 2.0 * TWO_1023;
        }
        y * twopk
    } else {
        y * twopk * TWO_M1000
    }
}

fn js_sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        x
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Score {
    cp: Option<f64>,
    mate: Option<f64>,
    tablebase: bool,
}

const MAX_CP: f64 = 1000.0;

fn clamp_cp(cp: f64) -> f64 {
    js::max(-MAX_CP, js::min(MAX_CP, cp))
}

fn raw_chances(cp: f64) -> f64 {
    2.0 / (1.0 + js_exp(-0.003_682_08 * cp)) - 1.0
}

fn win_chances(score: Score, white_to_move: bool) -> f64 {
    if score.mate == Some(0.0) {
        return if white_to_move { -1.0 } else { 1.0 };
    }
    if let Some(mate) = score.mate {
        let cp = (21.0 - js::min(10.0, mate.abs())) * 100.0;
        return raw_chances(js_sign(mate) * cp);
    }
    raw_chances(clamp_cp(score.cp.unwrap_or(0.0)))
}

pub(crate) fn winning_chances(cp: Option<f64>, mate: Option<f64>) -> f64 {
    let score = Score {
        cp,
        mate,
        tablebase: false,
    };
    win_chances(score, true)
}

fn centipawns(score: Score, white_to_move: bool) -> f64 {
    if score.mate == Some(0.0) {
        return if white_to_move { -MAX_CP } else { MAX_CP };
    }
    if let Some(mate) = score.mate {
        return js_sign(mate) * MAX_CP;
    }
    clamp_cp(score.cp.unwrap_or(0.0))
}

fn pov(white: bool, value: f64) -> f64 {
    if white { value } else { -value }
}

fn judge(before: Score, after: Score, mover_white: bool) -> Option<Judgment> {
    let mate_before = before.mate.map(|m| pov(mover_white, m));
    let mate_after = after
        .mate
        .filter(|&m| m != 0.0)
        .map(|m| pov(mover_white, m));
    let mated = |m: f64| m.is_sign_negative();
    let delivered = after.mate == Some(0.0);
    let cp_before = before.cp.map_or(0.0, |cp| pov(mover_white, clamp_cp(cp)));
    let cp_after = after.cp.map_or(0.0, |cp| pov(mover_white, clamp_cp(cp)));
    let sure_win = |score: Score, cp: f64| score.tablebase && cp >= MAX_CP;
    let sure_loss = |score: Score, cp: f64| score.tablebase && cp <= -MAX_CP;
    if !delivered {
        if mate_before.is_none() && mate_after.is_some_and(mated) && !sure_loss(before, cp_before) {
            return Some(if cp_before < -999.0 {
                Judgment::Inaccuracy
            } else if cp_before < -700.0 {
                Judgment::Mistake
            } else {
                Judgment::Blunder
            });
        }
        if mate_before.is_some_and(|m| m > 0.0)
            && mate_after.is_none_or(mated)
            && !sure_win(after, cp_after)
        {
            return Some(if cp_after > 999.0 {
                Judgment::Inaccuracy
            } else if cp_after > 700.0 {
                Judgment::Mistake
            } else {
                Judgment::Blunder
            });
        }
    }
    let (Some(b), Some(a)) = (before.cp, after.cp) else {
        return None;
    };
    let drop = pov(
        mover_white,
        raw_chances(clamp_cp(b)) - raw_chances(clamp_cp(a)),
    );
    [
        (0.3, Judgment::Blunder),
        (0.2, Judgment::Mistake),
        (0.1, Judgment::Inaccuracy),
    ]
    .into_iter()
    .find(|(threshold, _)| drop >= *threshold)
    .map(|(_, label)| label)
}

fn move_accuracy(win_before: f64, win_after: f64) -> f64 {
    if win_after >= win_before {
        return 100.0;
    }
    let raw = 103.166_810_071_164_9 * js_exp(-0.043_544_153_867_539_51 * (win_before - win_after));
    js::max(0.0, js::min(100.0, raw - 3.166_924_740_191_411 + 1.0))
}

fn mean(values: &[f64]) -> f64 {
    values.iter().fold(0.0, |sum, v| sum + v) / values.len() as f64
}

fn standard_deviation(values: &[f64]) -> f64 {
    let average = mean(values);
    let squares = values
        .iter()
        .fold(0.0, |sum, v| sum + (v - average) * (v - average));
    (squares / values.len() as f64).sqrt()
}

fn harmonic_mean(values: &[f64]) -> f64 {
    let sum = values
        .iter()
        .fold(0.0, |sum, v| sum + 1.0 / js::max(*v, 0.001));
    values.len() as f64 / sum
}

struct Eval<'a> {
    score: Score,
    best: Option<&'a str>,
    pv: Vec<&'a str>,
    depth: f64,
}

struct Review<'a> {
    fen: &'a str,
    variant: Option<Variant>,
    moves: Vec<&'a str>,
    lichess: bool,
    evals: Vec<Option<Eval<'a>>>,
    judgments: Option<&'a [Option<Judgment>]>,
    accuracy: [Option<f64>; 2],
}

impl<'a> Review<'a> {
    fn of(review: &'a StoredReview) -> Review<'a> {
        let evals = review
            .evals
            .iter()
            .map(|eval| {
                let eval = eval.as_ref()?;
                (eval.cp.is_some() || eval.mate.is_some()).then(|| Eval {
                    score: Score {
                        cp: eval.cp,
                        mate: eval.mate,
                        tablebase: eval.tablebase,
                    },
                    best: eval.best.as_deref(),
                    pv: eval.pv.iter().flatten().map(String::as_str).collect(),
                    depth: eval.depth.unwrap_or(0.0),
                })
            })
            .collect();
        let accuracy = review.accuracy.as_ref().map_or([None, None], |figures| {
            [&figures.white, &figures.black].map(|figure| figure.as_ref().and_then(Number::as_f64))
        });
        Review {
            fen: &review.fen,
            variant: match &review.variant {
                None => Some(Variant::Standard),
                Some(variant) if variant.as_str().is_empty() => Some(Variant::Standard),
                Some(variant) => variant.known(),
            },
            moves: review.moves.iter().map(String::as_str).collect(),
            lichess: review.source == ReviewSource::Lichess,
            evals,
            judgments: review.judgments.as_deref(),
            accuracy,
        }
    }

    fn eval(&self, i: usize) -> Option<&Eval<'a>> {
        self.evals.get(i)?.as_ref()
    }

    fn scores_every_position(&self) -> bool {
        self.evals.len() > self.moves.len() && self.evals.iter().all(Option::is_some)
    }
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MoveVerdict {
    #[serde(with = "crate::color::by_name")]
    #[schemars(with = "crate::color::ColorName")]
    pub color: Color,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chances: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub judgment: Option<Judgment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<f64>,
}

#[derive(Serialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GameAnalysis {
    pub moves: Vec<MoveVerdict>,
    pub white: ReviewSide,
    pub black: ReviewSide,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_chances: Option<f64>,
}

impl GameAnalysis {
    pub fn side(&self, color: Color) -> &ReviewSide {
        match color {
            Color::White => &self.white,
            Color::Black => &self.black,
        }
    }
}

struct Analysis {
    moves: Vec<MoveVerdict>,
    sides: [ReviewSide; 2],
    start_chances: Option<f64>,
    played_by_white: Vec<bool>,
    accuracies: Vec<Option<f64>>,
    weights: Option<Vec<f64>>,
}

fn rounded(value: f64) -> Option<Number> {
    Number::from_f64(js::round(value))
}

fn end_score(end: &str, white: bool) -> Score {
    match end {
        "checkmate" => Score {
            cp: None,
            mate: Some(0.0),
            tablebase: false,
        },
        "won" => Score {
            cp: None,
            mate: Some(if white { 1.0 } else { -1.0 }),
            tablebase: false,
        },
        _ => Score {
            cp: Some(0.0),
            mate: None,
            tablebase: false,
        },
    }
}

fn judgment_counts(moves: &[MoveVerdict]) -> [ReviewSide; 2] {
    let mut sides = [ReviewSide::default(), ReviewSide::default()];
    for verdict in moves {
        let side = &mut sides[usize::from(verdict.color == Color::Black)];
        match verdict.judgment {
            Some(Judgment::Inaccuracy) => side.inaccuracy += 1,
            Some(Judgment::Mistake) => side.mistake += 1,
            Some(Judgment::Blunder) => side.blunder += 1,
            None => {}
        }
    }
    sides
}

fn analyse_moves(review: &Review) -> Result<Analysis, crate::refusal::Refusal> {
    let needs_end = !review.scores_every_position();
    let positions = review.variant.map_or_else(Vec::new, |variant| {
        replay::replay_turns_in(variant, review.fen, &review.moves, needs_end)
    });
    let eval_at = |i: usize| -> Option<Score> {
        if let Some(eval) = review.eval(i) {
            return Some(eval.score);
        }
        let position = positions.get(i)?;
        Some(end_score(position.1?, position.0))
    };
    if positions.is_empty() && eval_at(0).is_some() {
        return Err(crate::refusal::Refusal::IllegalReviewStart);
    }
    let white_at = |i: usize| -> bool {
        match positions.get(i) {
            Some(p) => p.0,
            None => positions[0].0 == i.is_multiple_of(2),
        }
    };
    let percent = |i: usize| eval_at(i).map(|s| 50.0 + 50.0 * win_chances(s, white_at(i)));
    let count = review.moves.len().min(positions.len().saturating_sub(1));
    let mut moves = Vec::with_capacity(count);
    let mut played_by_white = Vec::with_capacity(count);
    let mut accuracies: Vec<Option<f64>> = Vec::with_capacity(count);
    let mut losses: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for i in 0..count {
        let white = white_at(i);
        let (before, after) = (eval_at(i), eval_at(i + 1));
        let judgment = match (review.judgments, review.lichess) {
            (Some(list), true) => list.get(i).copied().flatten(),
            _ => match (before, after) {
                (Some(b), Some(a)) => judge(b, a, white),
                _ => None,
            },
        };
        let accuracy = match (percent(i), percent(i + 1)) {
            (Some(wb), Some(wa)) => Some(move_accuracy(
                pov(white, wb - 50.0) + 50.0,
                pov(white, wa - 50.0) + 50.0,
            )),
            _ => None,
        };
        if let (Some(b), Some(a)) = (before, after) {
            let loss =
                pov(white, centipawns(b, white)) - pov(white, centipawns(a, white_at(i + 1)));
            losses[usize::from(!white)].push(js::max(0.0, loss));
        }
        played_by_white.push(white);
        accuracies.push(accuracy);
        moves.push(MoveVerdict {
            color: if white { Color::White } else { Color::Black },
            chances: after.map(|after| win_chances(after, white_at(i + 1))),
            judgment,
            accuracy,
        });
    }
    let weights = volatility_weights(count, &percent);
    let computed = weights.as_deref().map_or([None, None], |weights| {
        weighted_accuracy(&played_by_white, &accuracies, weights, 0..count)
    });
    let mut sides = judgment_counts(&moves);
    for (index, side) in sides.iter_mut().enumerate() {
        let lichess = if review.lichess {
            review.accuracy[index]
        } else {
            None
        };
        side.accuracy = lichess.or(computed[index]).and_then(rounded);
        if !losses[index].is_empty() {
            side.acpl = rounded(mean(&losses[index]));
        }
    }
    Ok(Analysis {
        moves,
        sides,
        start_chances: eval_at(0).map(|s| win_chances(s, white_at(0))),
        played_by_white,
        accuracies,
        weights,
    })
}

fn volatility_weights(count: usize, percent: &dyn Fn(usize) -> Option<f64>) -> Option<Vec<f64>> {
    let mut wins = Vec::with_capacity(count + 1);
    for i in 0..=count {
        wins.push(percent(i)?);
    }
    if wins.len() < 2 {
        return None;
    }
    let size = 2.max(8.min(wins.len() / 10));
    let mut weights = Vec::new();
    let window_weight = |window: &[f64]| js::max(0.5, js::min(12.0, standard_deviation(window)));
    for _ in 0..size.min(wins.len()).saturating_sub(2) {
        weights.push(window_weight(&wins[..size.min(wins.len())]));
    }
    for i in 0..=(wins.len() - size) {
        weights.push(window_weight(&wins[i..i + size]));
    }
    Some(weights)
}

fn weighted_accuracy(
    played_by_white: &[bool],
    accuracies: &[Option<f64>],
    weights: &[f64],
    range: Range<usize>,
) -> [Option<f64>; 2] {
    let mut result = [None, None];
    for (index, white) in [true, false].into_iter().enumerate() {
        let mut scored: Vec<(f64, f64)> = Vec::new();
        for i in range.clone() {
            if played_by_white[i] != white {
                continue;
            }
            if let (Some(accuracy), Some(&weight)) = (accuracies[i], weights.get(i)) {
                scored.push((accuracy, weight));
            }
        }
        if scored.is_empty() {
            continue;
        }
        let weighted = scored.iter().fold(0.0, |sum, (a, w)| sum + a * w)
            / scored.iter().fold(0.0, |sum, (_, w)| sum + w);
        let plain: Vec<f64> = scored.iter().map(|(a, _)| *a).collect();
        result[index] = Some((weighted + harmonic_mean(&plain)) / 2.0);
    }
    result
}

pub fn analyse(review: &StoredReview) -> Result<GameAnalysis, crate::refusal::Refusal> {
    let analysis = analyse_moves(&Review::of(review))?;
    let [white, black] = analysis.sides;
    Ok(GameAnalysis {
        moves: analysis.moves,
        white,
        black,
        start_chances: analysis.start_chances,
    })
}

const MIXED_MIDDLEGAME: u32 = 150;

fn mixedness(board: &shakmaty::Board) -> u32 {
    (0..7u32)
        .flat_map(|row| (0..7u32).map(move |column| (row, column)))
        .map(|(row, column)| {
            let region = Bitboard(0x0303 << (column + 8 * row));
            let count = |color: Color| (board.by_color(color) & region).count();
            region_mix(row + 1, count(Color::White), count(Color::Black))
        })
        .sum()
}

fn region_mix(rank: u32, white: usize, black: usize) -> u32 {
    match (white, black) {
        (0, 1) => 1 + rank,
        (0, 2) if rank < 6 => 2 + (6 - rank),
        (0, 3 | 4) if rank < 7 => 3 + (7 - rank),
        (1, 0) => 1 + (8 - rank),
        (1, 1) => 5 + rank.abs_diff(4),
        (1, 2) => 4 + (7 - rank),
        (1, 3) => 5 + (7 - rank),
        (2, 0) if rank > 2 => 2 + (rank - 2),
        (2, 1) => 4 + (rank - 1),
        (2, 2) => 7,
        (3 | 4, 0) if rank > 1 => 3 + (rank - 1),
        (3, 1) => 5 + (rank - 1),
        _ => 0,
    }
}

pub(crate) fn phase_starts(
    mut pos: VariantPosition,
    count: usize,
    mut next: impl FnMut(&VariantPosition, usize) -> Option<Move>,
) -> Option<(usize, usize)> {
    let (mut middle, mut end) = (count, count);
    for i in 0..=count {
        let board = pos.board();
        let pieces = (board.occupied() & !board.kings() & !board.pawns()).count();
        let sparse = |color: Color, rank: Rank| {
            (board.by_color(color) & Bitboard::from_rank(rank)).count() < 4
        };
        if middle == count
            && (pieces <= 10
                || sparse(Color::White, Rank::First)
                || sparse(Color::Black, Rank::Eighth)
                || mixedness(board) > MIXED_MIDDLEGAME)
        {
            middle = i;
        }
        if pieces <= 6 {
            end = i;
            break;
        }
        if i == count {
            break;
        }
        let m = next(&pos, i)?;
        pos.play_unchecked(m);
    }
    Some((middle, end))
}

#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct PhaseAccuracy {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opening: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub middlegame: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub endgame: Option<f64>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
pub struct ReviewPhases {
    pub white: PhaseAccuracy,
    pub black: PhaseAccuracy,
}

impl ReviewPhases {
    pub fn side(&self, color: Color) -> &PhaseAccuracy {
        match color {
            Color::White => &self.white,
            Color::Black => &self.black,
        }
    }
}

pub fn phases(review: &StoredReview) -> Option<ReviewPhases> {
    let review = Review::of(review);
    let analysis = analyse_moves(&review).ok()?;
    let count = analysis.played_by_white.len();
    let start = rules::setup_start(review.variant?, review.fen)?;
    let (middle, end) = phase_starts(start, count, |pos, i| {
        rules::parse_uci(review.moves[i]).and_then(|u| rules::legal_move(pos, u))
    })?;
    let mut phases = ReviewPhases::default();
    if let Some(weights) = analysis.weights.as_deref() {
        let [opening, middlegame, endgame] = [0..middle, middle..end, end..count].map(|range| {
            weighted_accuracy(
                &analysis.played_by_white,
                &analysis.accuracies,
                weights,
                range,
            )
        });
        for (index, side) in [&mut phases.white, &mut phases.black]
            .into_iter()
            .enumerate()
        {
            side.opening = opening[index].map(js::round);
            side.middlegame = middlegame[index].map(js::round);
            side.endgame = endgame[index].map(js::round);
        }
    }
    Some(phases)
}

crate::union!(#[doc = "How a reviewed move is shown: the review's label, or how near it came to the engine's choice."] Classification {
    Brilliant = "brilliant",
    Best = "best",
    Excellent = "excellent",
    Good = "good",
    Inaccuracy = "inaccuracy",
    Mistake = "mistake",
    Blunder = "blunder",
});

impl From<Judgment> for Classification {
    fn from(judgment: Judgment) -> Classification {
        match judgment {
            Judgment::Inaccuracy => Classification::Inaccuracy,
            Judgment::Mistake => Classification::Mistake,
            Judgment::Blunder => Classification::Blunder,
        }
    }
}

pub fn classifications(review: &StoredReview) -> Option<Vec<Option<Classification>>> {
    let review = Review::of(review);
    let analysis = analyse_moves(&review).ok()?;
    let mut pos = rules::setup_start(review.variant?, review.fen)?;
    let mut labels = Vec::with_capacity(analysis.moves.len());
    for (i, verdict) in analysis.moves.iter().enumerate() {
        let text = review.moves[i];
        let m = rules::parse_uci(text).and_then(|u| rules::legal_move(&pos, u))?;
        let label = match verdict.judgment {
            Some(judgment) => Some(judgment.into()),
            None => review
                .eval(i)
                .zip(review.eval(i + 1))
                .and_then(|(before, after)| {
                    let white = pos.turn() == Color::White;
                    let loss = 50.0
                        * pov(
                            white,
                            win_chances(before.score, white) - win_chances(after.score, !white),
                        );
                    if loss <= 2.0 && before.best == Some(text) {
                        Some(
                            if review.variant.is_some_and(Variant::standard_rules)
                                && sound_sacrifice(&pos, m, before, after)
                            {
                                Classification::Brilliant
                            } else {
                                Classification::Best
                            },
                        )
                    } else if loss <= 2.0 {
                        Some(Classification::Excellent)
                    } else if loss < 5.0 {
                        Some(Classification::Good)
                    } else {
                        None
                    }
                }),
        };
        labels.push(label);
        pos.play_unchecked(m);
    }
    Some(labels)
}

fn sound_sacrifice(pos: &VariantPosition, m: Move, before: &Eval, after: &Eval) -> bool {
    use shakmaty::Role;
    if before.depth < 18.0
        || after.depth < 18.0
        || pos.legal_moves().len() < 2
        || matches!(m.role(), Role::Pawn | Role::King)
    {
        return false;
    }
    let white = pos.turn() == Color::White;
    let Some(b) = before.score.cp else {
        return false;
    };
    let viable = after.score.cp.is_some_and(|v| pov(white, v) >= -50.0)
        || after.score.mate.is_some_and(|v| pov(white, v) > 0.0);
    if !(-100.0..=200.0).contains(&pov(white, b)) || !viable || after.pv.len() < 2 {
        return false;
    }
    let material = |p: &VariantPosition| -> i32 {
        p.board()
            .iter()
            .map(|(_, piece)| {
                let value = crate::material::value(piece.role);
                if piece.color == pos.turn() {
                    value
                } else {
                    -value
                }
            })
            .sum()
    };
    let baseline = material(pos);
    let mut line = pos.clone();
    line.play_unchecked(m);
    for (j, text) in after.pv.iter().take(2).enumerate() {
        let Some(reply) = rules::parse_uci(text).and_then(|u| rules::legal_move(&line, u)) else {
            return false;
        };
        if j == 0 && (reply.to() != m.to() || reply.capture().is_none()) {
            return false;
        }
        line.play_unchecked(reply);
    }
    material(&line) <= baseline - 2
}

pub fn summarize(review: &StoredReview) -> Result<ReviewSummary, crate::refusal::Refusal> {
    let analysis = analyse(review)?;
    Ok(ReviewSummary {
        key: review.key.clone(),
        source: review.source,
        engine: None,
        complete: review.complete,
        white: analysis.white,
        black: analysis.black,
    })
}

pub fn san_to_uci<S: AsRef<str>>(fen: &str, sans: &[S]) -> Vec<String> {
    let Some(mut pos) = rules::standard_from_fen(fen) else {
        return Vec::new();
    };
    uci_line(&mut pos, sans.iter().map(AsRef::as_ref))
}

fn uci_line<'a>(pos: &mut VariantPosition, sans: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut moves = Vec::new();
    for san in sans {
        let Some(m) = rules::parse_san(pos, san) else {
            break;
        };
        moves.push(rules::make_uci(&m));
        pos.play_unchecked(m);
    }
    moves
}

use crate::rules::INITIAL_FEN;

fn fen_tag(pgn: &str) -> Option<&str> {
    pgn.split("[FEN \"").skip(1).find_map(|after| {
        let (value, rest) = after.split_once('"')?;
        (!value.is_empty() && rest.starts_with(']')).then_some(value)
    })
}

pub fn lichess_line(
    moves: &str,
    pgn: Option<&str>,
    initial_fen: Option<&str>,
) -> (String, Vec<String>) {
    let tagged = pgn.filter(|p| !p.is_empty()).and_then(fen_tag);
    let start = initial_fen.or(tagged).unwrap_or(INITIAL_FEN);
    let fen = rules::parse_fen(start)
        .map_or_else(|| INITIAL_FEN.to_string(), |s| rules::make_setup_fen(&s));
    let sans: Vec<&str> = moves
        .split(crate::js::is_space)
        .filter(|s| !s.is_empty())
        .collect();
    let uci = san_to_uci(&fen, &sans);
    (fen, uci)
}

pub fn lichess_line_in(
    variant: Variant,
    moves: &str,
    pgn: Option<&str>,
) -> Option<(String, Vec<String>)> {
    let tagged = pgn.filter(|p| !p.is_empty()).and_then(fen_tag);
    let mut pos = match tagged {
        Some(fen) => rules::setup_start(variant, fen)?,
        None => rules::default_position(variant.rules()),
    };
    let fen = rules::make_fen(&pos);
    let sans = moves.split(js::is_space).filter(|san| !san.is_empty());
    Some((fen, uci_line(&mut pos, sans)))
}

pub(crate) fn comment_eval(comment: &str) -> Option<ReviewEval> {
    let mut found = None;
    let mut rest = comment;
    while let Some(at) = rest.find("[%eval") {
        let after = &rest[at + 6..];
        rest = after;
        if !after.starts_with(js::is_space) {
            continue;
        }
        let Some((value, _)) = after.split_once(']') else {
            continue;
        };
        let value = value.split(',').next().unwrap_or_default().trim();
        let eval = match value.strip_prefix('#') {
            Some(mate) => mate.parse::<i64>().ok().map(|mate| ReviewEval {
                mate: Some(mate as f64),
                ..ReviewEval::default()
            }),
            None => value
                .parse::<f64>()
                .ok()
                .filter(|pawns| pawns.is_finite())
                .map(|pawns| ReviewEval {
                    cp: Some((pawns * 100.0).round() + 0.0),
                    ..ReviewEval::default()
                }),
        };
        if eval.is_some() {
            found = eval;
        }
    }
    found
}

pub fn pgn_review(game: &Game) -> Option<StoredReview> {
    let fen = rules::make_setup_fen(&rules::parse_fen(
        crate::position::setup_fen(game).unwrap_or(INITIAL_FEN),
    )?);
    rules::standard_from_fen(&fen)?;
    let nodes: Vec<usize> = game.main_line().collect();
    let mut evals: Vec<Option<ReviewEval>> = vec![None; nodes.len() + 1];
    for (slot, &node) in evals.iter_mut().skip(1).zip(&nodes) {
        *slot = game
            .node(node)
            .comments
            .iter()
            .flatten()
            .filter_map(|comment| comment_eval(comment))
            .next_back();
    }
    if evals.iter().all(Option::is_none) {
        return None;
    }
    let sans: Vec<&str> = nodes
        .iter()
        .map(|&node| game.node(node).san.as_str())
        .collect();
    let moves = san_to_uci(&fen, &sans);
    evals.truncate(moves.len() + 1);
    if evals.iter().all(Option::is_none) {
        return None;
    }
    if fen == INITIAL_FEN {
        evals[0] = Some(ReviewEval {
            cp: Some(15.0),
            ..ReviewEval::default()
        });
    }
    Some(StoredReview {
        key: review_key(&fen, &moves, None),
        fen,
        moves,
        source: ReviewSource::Lichess,
        engine: None,
        evals,
        depth: 0,
        complete: true,
        updated_at: 0,
        game_id: None,
        judgments: None,
        accuracy: None,
        variant: None,
        rest: crate::records::review::Unread::default(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    use std::ops::RangeInclusive;

    use serde_json::{Value, json};

    pub(crate) fn stored(mut fields: Value) -> StoredReview {
        let defaults =
            json!({ "key": "k", "source": "local", "depth": 18, "complete": true, "updatedAt": 0 });
        for (key, value) in defaults.as_object().unwrap() {
            fields
                .as_object_mut()
                .unwrap()
                .entry(key)
                .or_insert(value.clone());
        }
        serde_json::from_value(fields).unwrap()
    }

    #[test]
    fn an_analysis_reads_as_its_json() {
        let review = stored(json!({
            "fen": INITIAL_FEN, "moves": ["e2e4", "e7e5"],
            "evals": [{ "cp": 20 }, { "cp": 30 }, null],
        }));
        let analysis = analyse(&review).unwrap();
        assert_eq!(analysis.moves[0].color, Color::White);
        assert!(analysis.moves[0].chances.is_some());
        assert_eq!(analysis.moves[1].chances, None);
        let json = serde_json::to_value(&analysis).unwrap();
        assert_eq!(json["moves"][1]["color"], json!("black"));
        assert!(json["moves"][1].get("chances").is_none());
        assert_eq!(json["white"]["blunder"], json!(0));
        assert!(json["startChances"].is_f64());
    }

    #[test]
    fn reads_variant_lichess_lines() {
        let (fen, moves) =
            lichess_line_in(Variant::Crazyhouse, "e4 d5 exd5 Qxd5 Nc3 Qa5 P@d4", None).unwrap();
        assert!(
            fen.contains('['),
            "a Crazyhouse FEN keeps its pockets: {fen}"
        );
        assert_eq!(moves.last().map(String::as_str), Some("P@d4"));
        assert_eq!(moves.len(), 7);
        let (fen, moves) = lichess_line_in(Variant::Horde, "e5 f6", None).unwrap();
        assert!(
            fen.starts_with("rnbqkbnr/pppppppp/8/1PP2PP1/PPPPPPPP/"),
            "{fen}"
        );
        assert_eq!(moves, ["e4e5", "f7f6"]);
        assert_eq!(
            lichess_line("e4 d5 exd5 Qxd5 Nc3 Qa5 P@d4", None, None)
                .1
                .len(),
            6
        );
    }

    fn sacrifice_review() -> Value {
        json!({
            "fen": "rnbq1rk1/ppp1bppp/4pn2/3pP3/3P4/3B1N2/PPP2PPP/RNBQ1RK1 w - - 0 1",
            "moves": ["d3h7"], "source": "local",
            "evals": [{"cp": 20, "best": "d3h7", "depth": 18},
                {"cp": 20, "depth": 18, "pv": ["g8h7", "f3g5"]}]
        })
    }

    fn classify(review: &Value) -> Option<Vec<Option<Classification>>> {
        classifications(&stored(review.clone()))
    }

    #[test]
    fn brilliant_requires_a_deep_sound_accepted_sacrifice() {
        use Classification::{Best, Blunder, Brilliant};
        let raw = sacrifice_review();
        assert_eq!(classify(&raw), Some(vec![Some(Brilliant)]));
        let mut shallow = raw.clone();
        shallow["evals"][1]["depth"] = json!(10);
        assert_eq!(classify(&shallow), Some(vec![Some(Best)]));
        let mut winning = raw.clone();
        winning["evals"][0]["cp"] = json!(500);
        winning["evals"][1]["cp"] = json!(500);
        assert_eq!(classify(&winning), Some(vec![Some(Best)]));
        let mut incomplete = raw.clone();
        incomplete["evals"][1]["pv"] = json!(["g8h7"]);
        assert_eq!(classify(&incomplete), Some(vec![Some(Best)]));
        let mut illegal = raw.clone();
        illegal["evals"][1]["pv"] = json!(["a8h7", "f3g5"]);
        assert_eq!(classify(&illegal), Some(vec![Some(Best)]));
        let mut unsound = raw.clone();
        unsound["evals"][1]["cp"] = json!(-400);
        assert_eq!(classify(&unsound), Some(vec![Some(Blunder)]));
        let mut missing = raw;
        missing["evals"][1] = Value::Null;
        assert_eq!(classify(&missing), Some(vec![None]));
    }

    #[test]
    fn classifications_preserve_lichess_errors_and_exclude_ordinary_trades() {
        let mut raw = sacrifice_review();
        raw["source"] = json!("lichess");
        raw["judgments"] = json!(["mistake"]);
        assert_eq!(classify(&raw), Some(vec![Some(Classification::Mistake)]));
        let trade = json!({
            "fen": "3qk3/8/8/8/3n4/2B5/8/4K3 w - - 0 1",
            "moves": ["c3d4"], "source": "local",
            "evals": [{"cp": 0, "best": "c3d4", "depth": 18},
                {"cp": 0, "depth": 18, "pv": ["d8d4", "e1f1"]}]
        });
        assert_eq!(classify(&trade), Some(vec![Some(Classification::Best)]));
    }

    #[test]
    fn exp_matches_v8_bit_for_bit() {
        let table: &[(u64, u64)] = &[
            (0x0000000000000000, 0x3ff0000000000000),
            (0x3ddb7cdfd9d7bdbb, 0x3ff000000006df38),
            (0xbddb7cdfd9d7bdbb, 0x3feffffffff24190),
            (0x3e29c511dc3a41df, 0x3ff0000000ce288f),
            (0xbe29c511dc3a41df, 0x3feffffffe63aee2),
            (0x3e35798ee2308c3a, 0x3ff00000015798ee),
            (0x3fb999999999999a, 0x3ff1aec7b35a00d4),
            (0xbfb999999999999a, 0x3fecf46d99d52b3a),
            (0x3fd3333333333333, 0x3ff599058c8c1a96),
            (0xbfd3333333333333, 0x3fe7b4c869c37c05),
            (0x3fd5c28f5c28f5c3, 0x3ff67aaa532108be),
            (0xbfd5c28f5c28f5c3, 0x3fe6c6d28e50ebb6),
            (0x3fd6666666666666, 0x3ff6b4802c805dec),
            (0xbfd6666666666666, 0x3fe68cce09671f71),
            (0x3fe0000000000000, 0x3ffa61298e1e069c),
            (0xbfe0000000000000, 0x3fe368b2fc6f960a),
            (0x3fe3333333333333, 0x3ffd27660b11a9ef),
            (0xbfe3333333333333, 0x3fe18fdd6b9604e4),
            (0x3feccccccccccccd, 0x4003ad44655c78bc),
            (0xbfeccccccccccccd, 0x3fda053cc0086e1e),
            (0x3ff0000000000000, 0x4005bf0a8b145769),
            (0xbff0000000000000, 0x3fd78b56362cef38),
            (0x3ff0a3d70a3d70a4, 0x4006a23c87af69e8),
            (0xbff0a3d70a3d70a4, 0x3fd69f0062e862fe),
            (0x3ff0a305532617c2, 0x4006a113e5103a32),
            (0x3ff3333333333333, 0x400a8f99761065a4),
            (0xbff3333333333333, 0x3fd346c4167a12de),
            (0x3ff8000000000000, 0x4011ed3fe64fc541),
            (0xbff8000000000000, 0x3fcc8f87724b5c1d),
            (0x4000000000000000, 0x401d8e64b8d4ddae),
            (0xc000000000000000, 0x3fc152aaa3bf81cc),
            (0x400d99999999999a, 0x4044394144eeec81),
            (0xc00d99999999999a, 0x3f99511fc6871044),
            (0x4014000000000000, 0x40628d389970338f),
            (0xc014000000000000, 0x3f7b993fe00d5376),
            (0x4024000000000000, 0x40d5829dcf950560),
            (0xc024000000000000, 0x3f07cd79b5647c9a),
            (0x4049266666666666, 0x4477b655e81f0704),
            (0xc049266666666666, 0x3b65979b805a3ba7),
            (0x4059066666666666, 0x48f5508d07df81bb),
            (0xc059066666666666, 0x36e805628c2e465c),
            (0x4072c80000000000, 0x5b0719c25b8f5b4a),
            (0xc072c80000000000, 0x24d629f5b5352a54),
            (0x4085e20000000000, 0x7f12fd8e4cbfa413),
            (0xc085e20000000000, 0x00caf5fe9a485c8e),
            (0x4086240000000000, 0x7fd1bf058bc994ad),
            (0xc086240000000000, 0x000e6cf6d08897ac),
            (0x40862d999999999a, 0x7fed75ae7a50ee14),
            (0x40862e3d70a3d70a, 0x7fefe9ce5c4c52b4),
            (0xc0862d999999999a, 0x0004584ca6a179a6),
            (0xc086826666666666, 0x000000071844d2b6),
            (0xc08720cccccccccd, 0x000000000000004d),
            (0xc08748cccccccccd, 0x0000000000000001),
            (0xc08749999999999a, 0x0000000000000000),
            (0x4086300000000000, 0x7ff0000000000000),
            (0xc087500000000000, 0x0000000000000000),
            (0x40f86a0000000000, 0x7ff0000000000000),
            (0xc0f86a0000000000, 0x0000000000000000),
            (0x3fd62e4200000000, 0x3ff6a09e0c594ff3),
            (0x3fd62e4200000001, 0x3ff6a09e0c594ff3),
            (0x3fd62e41ffffffff, 0x3ff6a09e0c594ff2),
            (0xbfd62e4200000000, 0x3fe6a09ec0a5290d),
            (0xbfd62e4200000001, 0x3fe6a09ec0a5290d),
            (0x3ff0a2b200000000, 0x4006a09e0d126a0a),
            (0x3ff0a2b1ffffffff, 0x4006a09e0d126a08),
            (0x3ff0a2b200000001, 0x4006a09e0d126a0b),
            (0xbff0a2b200000000, 0x3fd6a09ebfec0ef1),
            (0xbff0a2b1ffffffff, 0x3fd6a09ebfec0ef2),
            (0xbff0a2b200000001, 0x3fd6a09ebfec0ef0),
            (0x3e30000000000000, 0x3ff0000001000000),
            (0x3e2fffffffffffff, 0x3ff0000001000000),
            (0x3e30000000000001, 0x3ff0000001000000),
            (0xbe30000000000000, 0x3feffffffe000000),
            (0xbe2fffffffffffff, 0x3feffffffe000000),
            (0x40862e4200000000, 0x7feffc045693009d),
            (0x40862e41ffffffff, 0x7feffc045692fc9e),
            (0x40862e4200000001, 0x7feffc045693049d),
            (0xc0862e4200000000, 0x0004007f850cf7ea),
            (0xc0862e41ffffffff, 0x0004007f850cf86a),
            (0xc0862e4200000001, 0x0004007f850cf76a),
            (0x7ff0000000000000, 0x7ff0000000000000),
            (0xfff0000000000000, 0x0000000000000000),
            (0x7ff8000000000005, 0x7ff8000000000005),
            (0x7ff8000000000000, 0x7ff8000000000000),
            (0x7ff8000100000000, 0x7ff8000100000000),
            (0x7ff8000000000001, 0x7ff8000000000001),
            (0x7ff8000f00000000, 0x7ff8000f00000000),
            (0x7ff8001000000000, 0x7ff8001000000000),
            (0x7ff8000080000000, 0x7ff8000080000000),
            (0x7fefffffffffffff, 0x7ff0000000000000),
            (0xffefffffffffffff, 0x0000000000000000),
            (0x7ff0000500000005, 0x7ff8000000000000),
            (0x7ff0000500000000, 0x7ff8000000000000),
            (0xfff0000500000005, 0x7ff8000000000000),
            (0xc0874910d52d3051, 0x0000000000000001),
            (0x40862e42fefa39ef, 0x7fefffffffffff2a),
            (0x3fd62e42fefa39ef, 0x3ff6a09e667f3bcc),
            (0xbfd62e42fefa39ef, 0x3fe6a09e667f3bcc),
            (0x3fd62e4280000000, 0x3ff6a09e399a8c39),
            (0xbfd62e4280000000, 0x3fe6a09e9363ebb9),
            (0x3fd62e42ffffffff, 0x3ff6a09e66dbc8d9),
            (0xbfd62e42ffffffff, 0x3fe6a09e6622aec0),
            (0x3fd62e4212345678, 0x3ff6a09e12c8fd7a),
            (0xbfd62e4212345678, 0x3fe6a09eba357b55),
            (0x3fd62e422468ace0, 0x3ff6a09e1938aafd),
            (0xbfd62e422468ace0, 0x3fe6a09eb3c5cda4),
            (0x3fd62e429abcdef0, 0x3ff6a09e430e9325),
            (0xbfd62e429abcdef0, 0x3fe6a09e89efe4ac),
            (0x3fd62e4255555555, 0x3ff6a09e2a84cd6d),
            (0xbfd62e4255555555, 0x3fe6a09ea279aacc),
            (0x3fd62e42aaaaaaaa, 0x3ff6a09e48b04b0f),
            (0xbfd62e42aaaaaaaa, 0x3fe6a09e844e2cb2),
            (0x3fd62e420badf00d, 0x3ff6a09e107a6a28),
            (0xbfd62e420badf00d, 0x3fe6a09ebc840eb8),
            (0x3fd62e42deadbeef, 0x3ff6a09e5b13e263),
            (0xbfd62e42deadbeef, 0x3fe6a09e71ea953c),
            (0x3fd62e4231415926, 0x3ff6a09e1dc363a0),
            (0xbfd62e4231415926, 0x3fe6a09eaf3b14e2),
            (0x3fd62e4271828182, 0x3ff6a09e347b0b2f),
            (0xbfd62e4271828182, 0x3fe6a09e98836cd8),
            (0x3ca0000000000000, 0x3ff0000000000000),
            (0xbca0000000000000, 0x3fefffffffffffff),
            (0x3e30000008000000, 0x3ff0000001000001),
            (0xbe30000008000000, 0x3feffffffdffffff),
            (0x3cb8000000000000, 0x3ff0000000000002),
            (0xbcb8000000000000, 0x3feffffffffffffd),
            (0x3e30000018000000, 0x3ff0000001000002),
            (0xbe30000018000000, 0x3feffffffdfffffd),
            (0x3cc4000000000000, 0x3ff0000000000002),
            (0xbcc4000000000000, 0x3feffffffffffffb),
            (0x3e30000028000000, 0x3ff0000001000003),
            (0xbe30000028000000, 0x3feffffffdfffffb),
            (0x3ff0a2b2a7b82cfc, 0x4006a09efa435745),
            (0xbff0a2b2a7b82cfc, 0x3fd6a09dd2bb2419),
            (0x3ff0a2b24e085000, 0x4006a09e7b6d2f08),
            (0xbff0a2b24e085000, 0x3fd6a09e519148a4),
            (0x3ff0a2b2a1ea7000, 0x4006a09ef20e3060),
            (0xbff0a2b2a1ea7000, 0x3fd6a09ddaf04a96),
            (0x3ff0a2b2fef21000, 0x4006a09f759e9649),
            (0xbff0a2b2fef21000, 0x3fd6a09d575fee01),
            (0x3ff0a2b2adf13000, 0x4006a09f0310335e),
            (0xbff0a2b2adf13000, 0x3fd6a09dc9ee4876),
            (0x3ff0a2b2ac51d000, 0x4006a09f00c4c57f),
            (0xbff0a2b2ac51d000, 0x3fd6a09dcc39b636),
            (0x3ff0a2b22c35f000, 0x4006a09e4b986479),
            (0xbff0a2b22c35f000, 0x3fd6a09e81661340),
            (0x3ff0a2b2e2179080, 0x4006a09f4cd07e93),
            (0xbff0a2b2e2179080, 0x3fd6a09d802e022e),
            (0x3ff0a2b2b50fe600, 0x4006a09f0d21e780),
            (0xbff0a2b2b50fe600, 0x3fd6a09dbfdc94e5),
            (0x3ff0a2b2d3d94e00, 0x4006a09f38abe6c4),
            (0xbff0a2b2d3d94e00, 0x3fd6a09d94529875),
            (0x3ff0a2b2bd4a9600, 0x4006a09f18c53630),
            (0xbff0a2b2bd4a9600, 0x3fd6a09db43946e5),
            (0x3ff0a2b256763e00, 0x4006a09e8758f516),
            (0xbff0a2b256763e00, 0x3fd6a09e45a582b2),
            (0x3ff0a2b2cb3cc600, 0x4006a09f2c7e38c6),
            (0xbff0a2b2cb3cc600, 0x3fd6a09da0804598),
            (0x3ff0a2b23134ae00, 0x4006a09e52a8ce91),
            (0xbff0a2b23134ae00, 0x3fd6a09e7a55a91a),
            (0x3ff0a2b294727680, 0x4006a09edf0203cc),
            (0xbff0a2b294727680, 0x3fd6a09dedfc764f),
            (0x3ff0a2b23bd7d400, 0x4006a09e61b3eb94),
            (0xbff0a2b23bd7d400, 0x3fd6a09e6b4a8c06),
            (0x3ff0a2b2357da480, 0x4006a09e58b8258a),
            (0xbff0a2b2357da480, 0x3fd6a09e74465218),
            (0x3ff0a2b2c99e6b00, 0x4006a09f2a343bfe),
            (0xbff0a2b2c99e6b00, 0x3fd6a09da2ca4238),
            (0x3ff0a2b2df0df000, 0x4006a09f4884c360),
            (0xbff0a2b2df0df000, 0x3fd6a09d8479bd0a),
            (0x3ff0a2b2d80f9000, 0x4006a09f3ea0ca03),
            (0xbff0a2b2d80f9000, 0x3fd6a09d8e5db5a6),
            (0x3ff0a2b21c80b000, 0x4006a09e35617c9c),
            (0xbff0a2b21c80b000, 0x3fd6a09e979cfb68),
            (0x3ff0a2b2786b5080, 0x4006a09eb75ed1e6),
            (0xbff0a2b2786b5080, 0x3fd6a09e159fa6d4),
            (0x3ff0a2b2bb38a600, 0x4006a09f15d7c43b),
            (0xbff0a2b2bb38a600, 0x3fd6a09db726b8ad),
            (0x3ff0a2b25db30e00, 0x4006a09e91953aee),
            (0xbff0a2b25db30e00, 0x3fd6a09e3b693cfc),
            (0x3ff0a2b247815600, 0x4006a09e723210e0),
            (0xbff0a2b247815600, 0x3fd6a09e5acc66c0),
            (0x3ff0a2b25e45fe00, 0x4006a09e926507ff),
            (0xbff0a2b25e45fe00, 0x3fd6a09e3a996ff0),
            (0x3ff0a2b2eb318600, 0x4006a09f59af8e5c),
            (0xbff0a2b2eb318600, 0x3fd6a09d734ef373),
            (0x3ff0a2b2deea6e00, 0x4006a09f48528c2b),
            (0xbff0a2b2deea6e00, 0x3fd6a09d84abf43c),
            (0x3ff0a2b26b553600, 0x4006a09ea4dd0ea4),
            (0xbff0a2b26b553600, 0x3fd6a09e282169a1),
            (0x3ff0a2b26dbc5e00, 0x4006a09ea8430508),
            (0xbff0a2b26dbc5e00, 0x3fd6a09e24bb7350),
            (0x3ff0a2b2d1d86600, 0x4006a09f35d68ac4),
            (0xbff0a2b2d1d86600, 0x3fd6a09d9727f441),
            (0x3ff0a2b22c37ce00, 0x4006a09e4b9b0878),
            (0xbff0a2b22c37ce00, 0x3fd6a09e81636f42),
            (0x3ff0a2b228871680, 0x4006a09e4663007a),
            (0xbff0a2b228871680, 0x3fd6a09e869b774c),
            (0x3ff0a2b2515ff500, 0x4006a09e80273f76),
            (0xbff0a2b2515ff500, 0x3fd6a09e4cd73840),
            (0x3ff0a2b26081b100, 0x4006a09e958d893f),
            (0xbff0a2b26081b100, 0x3fd6a09e3770eebc),
            (0x3ff0a2b28126bd00, 0x4006a09ec3b82ff5),
            (0xbff0a2b28126bd00, 0x3fd6a09e09464924),
            (0x3ff0a2b2f914d800, 0x4006a09f6d538aa9),
            (0xbff0a2b2f914d800, 0x3fd6a09d5faaf8dd),
            (0x3ff0a2b277b05800, 0x4006a09eb6566742),
            (0xbff0a2b277b05800, 0x3fd6a09e16a81171),
            (0x3ff0a2b2c0e5d800, 0x4006a09f1ddee562),
            (0xbff0a2b2c0e5d800, 0x3fd6a09daf1f9806),
            (0x3ff0a2b239ad5800, 0x4006a09e5ea3c2cc),
            (0xbff0a2b239ad5800, 0x3fd6a09e6e5ab4d0),
            (0xbc90000000000000, 0x3ff0000000000000),
            (0xbca8000000000000, 0x3feffffffffffffe),
            (0xbcb4000000000000, 0x3feffffffffffffe),
            (0xbcbc000000000000, 0x3feffffffffffffc),
            (0xbcc2000000000000, 0x3feffffffffffffc),
            (0xbcc6000000000000, 0x3feffffffffffffa),
        ];
        for &(x, expected) in table {
            let (x, expected) = (f64::from_bits(x), f64::from_bits(expected));
            let got = js_exp(x);
            if expected.is_nan() {
                assert!(got.is_nan(), "exp({x:e}) should be NaN, got {got:e}");
                assert_eq!(got.to_bits() >> 51 & 1, 1, "exp({x:e}) is a signalling NaN");
            } else {
                assert_eq!(
                    got.to_bits(),
                    expected.to_bits(),
                    "exp({x:e}) = {got:e}, V8 says {expected:e}"
                );
            }
        }
    }

    #[test]
    fn a_fen_tag_is_found_after_empty_and_unclosed_ones() {
        assert_eq!(
            fen_tag("[Event \"x\"]\n[FEN \"8/8/8/8/8/8/8/8 w - - 0 1\"]"),
            Some("8/8/8/8/8/8/8/8 w - - 0 1")
        );
        assert_eq!(
            fen_tag("[Event \"x\"]\n[FEN \"\"]\n[FEN \"abc\" x]\n[FEN \"8/8 w\"]"),
            Some("8/8 w")
        );
        assert_eq!(fen_tag("[FEN \"\"]"), None);
        assert_eq!(fen_tag("[FEN \"abc"), None);
    }

    #[test]
    fn variant_lichess_lines_ignore_repeated_spaces() {
        let (_, moves) = lichess_line_in(Variant::Standard, "e4  e5   Nf3", None).unwrap();
        assert_eq!(moves, ["e2e4", "e7e5", "g1f3"]);
        let tag = "[FEN \"8/8/8/8/8/8/8/K6k w - - 0 1\"]";
        let (fen, moves) = lichess_line_in(Variant::Standard, "Kb2", Some(tag)).unwrap();
        assert_eq!(fen, "8/8/8/8/8/8/8/K6k w - - 0 1");
        assert_eq!(moves, ["a1b2"]);
        let (fen, _) = lichess_line_in(Variant::Standard, "", Some("")).unwrap();
        assert_eq!(fen, INITIAL_FEN);
    }

    #[test]
    fn a_won_variant_ending_without_a_score_favours_the_winner() {
        let review = stored(json!({
            "fen": "8/8/8/8/8/1p6/P7/8 w - - 0 1", "variant": "antichess",
            "moves": ["a2b3"], "evals": [{ "cp": 0 }, null],
        }));
        let analysis = analyse(&review).unwrap();
        let chances = analysis.moves[0].chances.expect("the ending is scored");
        assert!(chances < -0.9, "Black has won: {chances}");
    }

    fn sacrifice_in<'a>(fen: &str, uci: &str, reply: [&'a str; 2]) -> bool {
        let pos = rules::setup_start(Variant::Standard, fen).unwrap();
        let m = rules::parse_uci(uci)
            .and_then(|u| rules::legal_move(&pos, u))
            .unwrap();
        let eval = |pv: &[&'a str]| Eval {
            score: Score {
                cp: Some(0.0),
                mate: None,
                tablebase: false,
            },
            best: None,
            pv: pv.to_vec(),
            depth: 18.0,
        };
        sound_sacrifice(&pos, m, &eval(&[]), &eval(&reply))
    }

    #[test]
    fn a_sacrifice_needs_a_choice_of_moves_and_a_reply_on_its_square() {
        let two = "4k3/8/8/8/8/2P5/5q2/B6K w - - 0 1";
        assert!(sacrifice_in(two, "a1b2", ["f2b2", "h1g1"]));
        let forced = "4k3/8/8/8/2p5/2P5/5q2/B6K w - - 0 1";
        assert!(!sacrifice_in(forced, "a1b2", ["f2b2", "h1g1"]));
        let elsewhere = "r3k3/8/8/R7/8/3B4/4K3/8 w - - 0 1";
        assert!(!sacrifice_in(elsewhere, "d3h7", ["a8a5", "e2e3"]));
        let trade = "4k3/5n2/8/8/8/8/8/2B3RK w - - 0 1";
        assert!(!sacrifice_in(trade, "c1g5", ["f7g5", "g1g5"]));
    }

    fn cp(value: f64) -> Score {
        Score {
            cp: Some(value),
            mate: None,
            tablebase: false,
        }
    }

    fn mate(value: f64) -> Score {
        Score {
            cp: None,
            mate: Some(value),
            tablebase: false,
        }
    }

    fn flip(score: Score) -> Score {
        Score {
            cp: score.cp.map(|value| -value),
            mate: score.mate.map(|value| -value),
            tablebase: score.tablebase,
        }
    }

    #[test]
    fn winning_chances_follow_lichess_curve_and_treat_checkmate_as_lost_for_side_to_move() {
        assert_eq!(win_chances(cp(0.0), true), 0.0);
        assert!((win_chances(cp(5000.0), true) - win_chances(cp(1000.0), true)).abs() < 0.005);
        assert!(win_chances(mate(3.0), false) > 0.99);
        assert_eq!(win_chances(mate(0.0), true), -1.0);
        assert_eq!(win_chances(mate(0.0), false), 1.0);
    }

    #[test]
    fn labels_by_the_drop_in_movers_winning_chances() {
        assert_eq!(judge(cp(0.0), cp(-20.0), true), None);
        assert_eq!(judge(cp(0.0), cp(-60.0), true), Some(Judgment::Inaccuracy));
        assert_eq!(judge(cp(0.0), cp(-120.0), true), Some(Judgment::Mistake));
        assert_eq!(judge(cp(0.0), cp(-300.0), true), Some(Judgment::Blunder));
        assert_eq!(judge(cp(0.0), cp(60.0), false), Some(Judgment::Inaccuracy));
        assert_eq!(judge(cp(0.0), cp(-300.0), false), None);
    }

    #[test]
    fn mate_judgments_start_their_bands_at_the_edge() {
        use Judgment::{Blunder, Mistake};
        for (before, after, judgment) in [
            (cp(-999.0), mate(-3.0), Some(Mistake)),
            (cp(-700.0), mate(-3.0), Some(Blunder)),
            (mate(2.0), cp(999.0), Some(Mistake)),
            (mate(2.0), cp(700.0), Some(Blunder)),
            (mate(0.0), cp(0.0), None),
        ] {
            assert_eq!(judge(before, after, true), judgment, "{before:?} {after:?}");
            assert_eq!(judge(flip(before), flip(after), false), judgment);
        }
    }

    #[test]
    fn tablebase_verdicts_are_as_sure_as_mates() {
        use Judgment::Blunder;
        let tablebase = |cp: f64| Score {
            cp: Some(cp),
            mate: None,
            tablebase: true,
        };
        for (before, after, judgment) in [
            (tablebase(1000.0), tablebase(0.0), Some(Blunder)),
            (tablebase(0.0), tablebase(-1000.0), Some(Blunder)),
            (tablebase(1000.0), tablebase(1000.0), None),
            (tablebase(0.0), tablebase(0.0), None),
            (mate(12.0), tablebase(1000.0), None),
            (mate(12.0), tablebase(0.0), Some(Blunder)),
            (tablebase(-1000.0), mate(-9.0), None),
            (cp(400.0), tablebase(0.0), Some(Blunder)),
        ] {
            assert_eq!(judge(before, after, true), judgment, "{before:?} {after:?}");
            assert_eq!(judge(flip(before), flip(after), false), judgment);
        }
    }

    #[test]
    fn a_mate_ending_a_review_counts_without_its_score() {
        let review = stored(json!({
            "fen": INITIAL_FEN, "moves": ["f2f3", "e7e5", "g2g4", "d8h4"],
            "evals": [{ "cp": 20 }, { "cp": -30 }, { "cp": -20 }, { "cp": -400 }],
        }));
        let analysis = analyse(&review).unwrap();
        assert_eq!(analysis.moves[3].chances, Some(-1.0));
    }

    #[test]
    fn brilliant_needs_both_depths_and_reads_a_mate_for_the_mover() {
        use Classification::{Best, Brilliant};
        let mut shallow = sacrifice_review();
        shallow["evals"][0]["depth"] = json!(10);
        assert_eq!(classify(&shallow), Some(vec![Some(Best)]));
        for (mate, label) in [(5, Brilliant), (0, Best)] {
            let mut raw = sacrifice_review();
            raw["evals"][1] = json!({ "mate": mate, "depth": 18, "pv": ["g8h7", "f3g5"] });
            assert_eq!(classify(&raw), Some(vec![Some(label)]), "mate {mate}");
        }
    }

    #[test]
    fn eval_comments_read_as_lichess_writes_them() {
        let cp = |comment: &str| comment_eval(comment).and_then(|eval| eval.cp);
        assert_eq!(cp("[%eval 0.18] [%clk 1:30:58]"), Some(18.0));
        assert_eq!(cp("[%eval 1.5,23]"), Some(150.0));
        assert_eq!(
            cp("[%eval 0.1] then [%eval -0.4]"),
            Some(-40.0),
            "the last one"
        );
        assert!(cp("[%eval -0.0]").is_some_and(|cp| cp == 0.0 && cp.is_sign_positive()));
        assert_eq!(
            comment_eval("[%eval #-3]").and_then(|eval| eval.mate),
            Some(-3.0)
        );
        assert_eq!(comment_eval("[%evaluate 3]"), None);
        assert_eq!(comment_eval("Blunder."), None);
    }

    #[test]
    fn a_pgns_evals_are_a_lichess_review() {
        let game = crate::pgn::parse_pgn(
            "[Event \"Rated blitz game\"]\n\n1. e4 { [%eval 0.3] [%clk 0:03:00] } \
             1... e5 { [%eval 0.3] } 2. Qh5 { [%eval 0.0] } 2... Nc6 { [%eval 0.1] } \
             3. Bc4 { [%eval 0.2] } 3... Nf6 { [%eval #1] } 4. Qxf7# 1-0",
        )
        .remove(0);
        let review = pgn_review(&game).expect("a review");
        assert_eq!((review.source, review.depth), (ReviewSource::Lichess, 0));
        assert_eq!(review.moves.len(), 7);
        assert_eq!(
            review.evals[0].as_ref().and_then(|eval| eval.cp),
            Some(15.0)
        );
        assert_eq!(
            review.evals[1].as_ref().and_then(|eval| eval.cp),
            Some(30.0)
        );
        assert_eq!(
            review.evals[6].as_ref().and_then(|eval| eval.mate),
            Some(1.0)
        );
        assert!(review.evals[7].is_none(), "the mate has no eval");
        let analysis = analyse(&review).expect("an analysis");
        assert_eq!(analysis.moves[5].judgment, Some(Judgment::Blunder));
        assert_eq!((analysis.black.blunder, analysis.white.blunder), (1, 0));
        assert!(analysis.black.accuracy.is_some());

        let plain = crate::pgn::parse_pgn("1. e4 { [%clk 0:03:00] } 1... e5 *").remove(0);
        assert!(pgn_review(&plain).is_none());

        let empty =
            crate::pgn::parse_pgn("[FEN \"\"]\n\n1. e4 { [%eval 0.3] } 1... e5 *").remove(0);
        let review = pgn_review(&empty).expect("a review from the usual start");
        assert_eq!((review.fen.as_str(), review.moves.len()), (INITIAL_FEN, 2));
    }

    #[test]
    fn only_evals_on_the_moves_played_make_a_review() {
        let review = |pgn: &str| pgn_review(&crate::pgn::parse_pgn(pgn).remove(0));
        let cps = |review: StoredReview| -> Vec<Option<f64>> {
            review
                .evals
                .iter()
                .map(|eval| eval.as_ref().and_then(|eval| eval.cp))
                .collect()
        };

        assert!(
            review("1. e4 e5 2. Ke4 { [%eval 0.3] } Nc6 { [%eval 0.4] } *").is_none(),
            "evals only from an illegal move on"
        );
        let cut = review("1. e4 { [%eval 0.2] } e5 2. Ke4 { [%eval 0.3] } Nc6 *")
            .expect("a review of the moves before the illegal one");
        assert_eq!(cut.moves, ["e2e4", "e7e5"]);
        assert_eq!(cps(cut), [Some(15.0), Some(20.0), None]);

        assert!(
            review("1. e4 (1. d4 { [%eval 0.1] } d5 { [%eval 0.2] }) 1... e5 *").is_none(),
            "evals only in a variation"
        );

        let single = review("1. e4 e5 2. Nf3 { [%eval 0.3] } Nc6 *").expect("a review");
        assert_eq!(single.moves.len(), 4);
        assert_eq!(cps(single), [Some(15.0), None, None, Some(30.0), None]);
    }

    type Divided = (
        &'static str,
        RangeInclusive<usize>,
        Option<RangeInclusive<usize>>,
    );

    const LICHESS_DIVIDED: [Divided; 7] = [
        (
            "1. e3 g6 2. d4 Bg7 3. Nf3 Nf6 4. Bd3 O-O 5. O-O b6 6. c4 Bb7 7. Nbd2 d5 8. b3 Nbd7 9. Bb2 Re8 10. Qc2 dxc4 11. bxc4 c5 12. d5 e5 13. e4 h5 14. a4 Nf8 15. h3 Qd6 16. Nxe5 Rxe5 17. Nf3 N6d7 18. Nxe5 Bxe5 19. Bxe5 Nxe5 20. Be2 Bc8 21. f4 Ned7 22. e5 Qe7 23. Bf3 Rb8 24. Rae1 f5 25. d6 Qh4 26. e6 Nxe6 27. Rxe6 Nf6 28. Ree1 Qxf4 29. Bd5+ Nxd5 30. Rxf4 Nxf4 31. Qd2 g5 32. d7 Bb7 33. d8=Q+ Rxd8 34. Qxd8+ Kh7 35. Qc7+ Kh6 36. Qxb7 g4 37. Qc6+ Ng6 38. Re6 gxh3 39. Rxg6+ Kh7 40. Rh6+ Kg7 41. Qf6+ Kg8 42. Rh8#",
            18..=40,
            Some(50..=65),
        ),
        (
            "1. e4 c5 2. Nf3 d6 3. Bc4 Nf6 4. d3 g6 5. c3 Bg7 6. Bg5 O-O 7. h3 Nc6 8. Nbd2 a6 9. Bb3 b5 10. Bc2 Bb7 11. O-O Nd7 12. Nh2 f6 13. Be3 e5 14. Ndf3 Ne7 15. Qd2 f5 16. Qe2 h6 17. Bd2 g5 18. g4 f4 19. Bb3+ d5 20. exd5 Bxd5 21. c4 Bf7 22. cxb5 axb5 23. Bxf7+ Rxf7 24. Bc3 Ng6 25. a3 b4 26. axb4 Rxa1 27. Rxa1 cxb4 28. Bxb4 Qb6 29. Bc3 Re7 30. Ra8+ Kh7 31. Kg2 Nc5 32. Qc2 Qb3 33. Qxb3 Nxb3 34. Rb8 Nc5 35. Rb5 Nxd3 36. Nf1 e4 37. Ng1 Nh4+ 38. Kh2 Bxc3 39. bxc3 Nxf2 40. Rd5 e3 41. Ne2 Nf3+ 42. Kg2 Ne1+ 43. Kh2 f3 44. Neg3 e2 45. Nd2 Ng2 46. Nxf3 e1=Q 47. Nxe1 Nxe1 48. c4 Nc2 49. c5 Ne4 50. c6 Nxg3 51. Kxg3 Re3+ 52. Kf2 Rc3 53. Rd7+ Kg6 54. c7 Nb4 55. Rd6+ Kf7 56. Rxh6 Rxc7 57. Rh7+ Ke6 58. Rxc7 Nd3+ 59. Kf3 Nf4 60. Kg3 Ne2+ 61. Kf2 Nf4 62. Kg3 Ne2+ 63. Kh2 Nf4 64. Rc5 Kf6 65. Rf5+ Kg6 66. Kg3 Ne2+ 67. Kf3 Nd4+ 68. Ke4 Nxf5 69. gxf5+ Kf6 70. h4 gxh4 71. Kf4 h3 72. Kg3 Kxf5 73. Kxh3 1/2-1/2",
            17..=30,
            Some(65..=80),
        ),
        (
            "1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nc6 5. Nc3 e5 6. Nb3 Nf6 7. f3 Be7 8. Be3 O-O 9. Qd2 b6 10. O-O-O Bb7 11. g4 Rc8 12. h4 a5 13. h5 Nb4 14. g5 Nd7 15. g6 Nc5 16. h6 Nxb3+ 17. axb3 fxg6 18. hxg7 Rxf3 19. Bxb6 Qxb6 20. Qh6 Qe3+ 21. Qxe3 Rxe3 22. Bd3 Nxd3+ 23. cxd3 Bg5 24. Kb1 Kxg7 25. Rh2 Bf4 26. Rh4 h5 27. Rhh1 Rf8 28. Rhg1 g5 29. Rg2 g4 30. Nb5 Rf6 31. Nc7 Rg3 32. Rxg3 Bxg3 33. Ne8+ Kf7 34. Nxf6 Kxf6 35. Rf1+ Kg5 36. Rf7 Ba6 37. Ra7 Bxd3+ 38. Kc1 Bf4+ 39. Kd1 Bxe4 40. Rxa5 g3 41. Ke2 g2 42. Ra1 h4 43. Kf2 h3 44. b4 Kg4 45. b5 h2 46. b6 h1=Q 47. Rg1 Be3+ 48. Kxe3 Qxg1+ 49. Kxe4 Qxb6 50. Kd5 g1=Q 51. Ke6 Qgf2 52. Kd5 Qf3+ 53. Ke6 Qbb3+ 54. Ke7 Qff7+ 55. Kxd6 Qbd5# 0-1",
            20..=28,
            Some(50..=65),
        ),
        (
            "1. f3 g6 2. e4 Bg7 3. d4 d5 4. Qe2 Bxd4 5. c3 Bg7 6. Nd2 Nc6 7. exd5 Qxd5 8. Ne4 Nf6 9. Nxf6+ Bxf6 10. Be3 O-O 11. Rd1 Qxa2 12. Qd2 Rd8 13. Qc2 Rxd1+ 14. Kxd1 Bf5 15. Qc1 Rd8+ 16. Ke1 Ne5 17. Kf2 Bd3 18. Ne2 Ba6 19. Nd4 Bxf1 20. Kxf1 Nd3 21. Qc2 Qa1+ 22. Ke2 Qxh1 23. Qxd3 c5 24. Qb5 Qxg2+ 25. Kd3 Qf1+ 26. Kc2 Qxb5 27. Nxb5 a6 28. Na3 Rc8 29. Nc4 b5 30. Nd2 h5 31. Ne4 Be5 32. f4 Bd6 33. b3 f5 34. Ng5 e5 35. fxe5 Bxe5 36. Bg1 Bf4 37. Ne6 Bd6 38. h3 c4 39. b4 Re8 40. Nd4 Be5 41. Nf3 Bg7 42. Nd2 Re2 43. Kd1 Rg2 44. Bc5 Bxc3 45. Nf3 Rg3 46. Ke2 Rxh3 47. Ng5 Rh2+ 48. Kd1 Bf6 49. Ne6 Rh1+ 50. Ke2 Kf7 51. Nc7 Rh2+ 52. Kf3 g5 53. Nxa6 g4+ 54. Kg3 Be5# 0-1",
            16..=34,
            Some(40..=47),
        ),
        (
            "1. c4 e5 2. Nc3 f5 3. d3 Nf6 4. g3 Bb4 5. Bd2 O-O 6. Bg2 c6 7. Nf3 d5 8. cxd5 Bxc3 9. Bxc3 e4 10. dxe4 Nxe4 11. dxc6 Nxc6 12. Qb3+ Kh8 13. Rd1 Qc7 14. O-O Nxc3 15. Qxc3 Be6 16. a3 Rac8 17. Nd4 Nxd4 18. Qxd4 b6 19. e4 fxe4 20. Bxe4 Rcd8 21. Qe3 Qe5 22. b4 Bc4 23. Rfe1 Qh5 24. Rxd8 Rxd8 25. Bf3 Qf5 26. Rd1 Rf8 27. Bg2 h6 28. Qd4 Qf6 29. Qxc4 Qxf2+ 30. Kh1 Qb2 31. Qd3 h5 32. h4 Qf6 33. Rf1 Qe7 34. Rxf8+ Qxf8 35. Qf3 Qe7 36. Qxh5+ Kg8 37. Bd5+ 1-0",
            19..=26,
            Some(36..=48),
        ),
        (
            "1. d4 Nf6 2. c4 g6 3. Nc3 d5 4. cxd5 Nxd5 5. Bd2 Bg7 6. e4 Nxc3 7. Bxc3 O-O 8. Qd2 Nc6 9. Nf3 Bg4 10. d5 Bxf3 11. Bxg7 Kxg7 12. gxf3 Ne5 13. O-O-O c6 14. Qc3 f6 15. Bh3 cxd5 16. exd5 Nf7 17. f4 Qd6 18. Qd4 Rad8 19. Be6 Qb6 20. Qd2 Rd6 21. Rhe1 Nd8 22. f5 Nxe6 23. Rxe6 Qc7+ 24. Kb1 Rc8 25. Rde1 Rxe6 26. Rxe6 Rd8 27. Qe3 Rd7 28. d6 exd6 29. Qd4 Rf7 30. fxg6 hxg6 31. Rxd6 a6 32. a3 Qa5 33. f4 Qh5 34. Qd2 Qc5 35. Rd5 Qc4 36. Rd7 Qc6 37. Rd6 Qe4+ 38. Ka2 Re7 39. Qc1 a5 40. Qf1 a4 41. Rd1 Qc2 42. Rd4 Re2 43. Rb4 b5 44. Qh1 Re7 45. Qd5 Re1 46. Qd7+ Kh6 47. Qh3+ Kg7 48. Qd7+ 1/2-1/2",
            19..=26,
            Some(36..=48),
        ),
        (
            "1. e4 e5 2. f4 d6 3. Nf3 exf4 4. Bc4 h6 5. O-O Bg4 6. d4 Nc6 7. Bxf4 Nf6 8. Nc3 Be7 9. e5 dxe5 10. dxe5 Nh5 11. Be3 O-O 12. h3 Bxf3 13. Qxf3 Nxe5 14. Bxf7+ Rxf7 15. Qxh5 Qf8",
            19..=25,
            None,
        ),
    ];

    fn divided(game: &str) -> (usize, usize, usize) {
        let sans: Vec<&str> = game
            .split_whitespace()
            .filter(|token| !token.ends_with('.') && !token.contains('-') || token.starts_with('O'))
            .collect();
        let start = rules::default_position(shakmaty::variant::Variant::Chess);
        let (middle, end) = phase_starts(start, sans.len(), |pos, ply| {
            rules::parse_san(pos, sans[ply])
        })
        .unwrap();
        (middle, end, sans.len())
    }

    #[test]
    fn the_phases_fall_where_lichess_divides_its_own_test_games() {
        for (game, middle, end) in LICHESS_DIVIDED {
            let (found_middle, found_end, plies) = divided(game);
            assert!(
                middle.contains(&found_middle),
                "middlegame at {found_middle}: {game}"
            );
            match end {
                Some(end) => assert!(end.contains(&found_end), "endgame at {found_end}: {game}"),
                None => assert_eq!(found_end, plies, "{game}"),
            }
        }
    }

    #[test]
    fn the_starting_position_is_not_mixed() {
        assert_eq!(
            mixedness(rules::default_position(shakmaty::variant::Variant::Chess).board()),
            0
        );
    }
}
