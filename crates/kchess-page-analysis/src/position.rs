use super::AnalysisPage;
use crate::game::tree::moves_of;
use gpui_kit::*;
use kchess_domain::result::GameResult;
use kchess_domain::variant::{Setup, Variant};
use kchess_games::analysis::Subject;
use kchess_ui::text;
use shakmaty::variant::VariantPosition;
use shakmaty::{Position as _, Square};

pub(super) fn now_square(uci: &str, range: std::ops::Range<usize>) -> Option<Square> {
    uci.get(range)?.parse().ok()
}

pub(super) fn position_of(variant: Variant, fen: &str) -> Option<VariantPosition> {
    kchess_domain::rules::setup_start(variant, fen)
}

fn threat_fen(variant: Variant, fen: &str) -> Option<String> {
    let position = position_of(variant, fen)?;
    if position.is_check() {
        return None;
    }
    let passed = position.swap_turn().ok()?;
    Some(kchess_domain::rules::make_fen(&passed))
}

pub(super) fn game_over(position: Option<&VariantPosition>) -> Option<&'static str> {
    let position = position?;
    let info = kchess_domain::position::info(position);
    if info.variant_end {
        Some(match position {
            VariantPosition::Atomic(_) => text::analysis::KING_EXPLODED.as_str(),
            VariantPosition::KingOfTheHill(_) => text::analysis::KING_REACHED_THE_CENTRE.as_str(),
            VariantPosition::ThreeCheck(_) => text::analysis::THIRD_CHECK.as_str(),
            VariantPosition::RacingKings(_) => text::analysis::KING_REACHED_THE_LAST_RANK.as_str(),
            VariantPosition::Antichess(_) => text::analysis::NO_PIECES_LEFT.as_str(),
            VariantPosition::Horde(_) => text::analysis::THE_HORDE_IS_CAPTURED.as_str(),
            _ => text::analysis::GAME_OVER.as_str(),
        })
    } else if info.checkmate {
        Some(text::analysis::CHECKMATE.as_str())
    } else if info.stalemate {
        Some(text::analysis::STALEMATE.as_str())
    } else if info.insufficient {
        Some(text::analysis::INSUFFICIENT_MATERIAL.as_str())
    } else {
        None
    }
}

pub(super) fn result_of(position: &VariantPosition) -> GameResult {
    let info = kchess_domain::position::info(position);
    let winner = info.outcome.and_then(|outcome| outcome.winner);
    GameResult::won_by(winner.and_then(kchess_domain::color::from_name))
}

impl AnalysisPage {
    pub(super) fn position(&self) -> Option<VariantPosition> {
        position_of(self.root.variant(), &self.node().fen)
    }

    pub(super) fn standard_rules(&self) -> bool {
        self.root.variant().standard_rules()
    }

    pub(super) fn play_setup(&self) -> Setup {
        let fen = self.node().fen.clone();
        match self.fairy_variant() {
            Some(variant) => Setup { variant, fen },
            None => crate::game::setup_from_fen(&fen),
        }
    }

    pub(crate) fn fairy_variant(&self) -> Option<Variant> {
        (!self.standard_rules()).then(|| self.root.variant())
    }

    pub(super) fn threat_position(&self) -> Option<String> {
        self.threat
            .then(|| threat_fen(self.root.variant(), &self.node().fen))
            .flatten()
    }

    pub(super) fn engine_fen(&self) -> String {
        self.threat_position()
            .unwrap_or_else(|| self.node().fen.clone())
    }

    pub(super) fn subject(&self) -> Subject {
        Subject {
            root_fen: self.root.fen.clone(),
            moves: moves_of(&self.path),
            fen: self.node().fen.clone(),
            threat_fen: self.threat_position(),
            variant: self.fairy_variant(),
        }
    }

    pub(crate) fn toggle_threat(&mut self, cx: &mut Context<Self>) {
        if self.hides_engine() {
            return;
        }
        self.threat = !self.threat;
        self.engine_changed(cx);
    }
}
