use kchess_contracts::check::{Bounded, Position, Rating};
use kchess_contracts::types::HumanChance;
use kchess_domain::coach::ReviewMoment;
use shakmaty::Color;

use super::*;
use crate::log::ResultExt as _;

#[derive(Default)]
pub(super) struct HumanPlay {
    asked_for: Option<(String, u64)>,
    chances: Option<Vec<HumanChance>>,
    task: Option<Task<()>>,
}

fn share(chances: &[HumanChance], uci: &str) -> Option<(String, String)> {
    let chance = chances.iter().find(|chance| chance.uci == uci)?;
    let percent = (chance.share * 100.).round();
    let shown = if percent < 1. {
        "<1%".to_string()
    } else {
        format!("{percent}%")
    };
    Some((chance.san.clone(), shown))
}

impl AnalysisPage {
    fn mover_rating(&self, mover: Color) -> Option<Rating> {
        let header = mover.fold_wb("WhiteElo", "BlackElo");
        Bounded::new(self.header(header).trim().parse::<u64>().ok()?).ok()
    }

    fn human_question(&self, cx: &App) -> Option<(String, Rating)> {
        if !self.standard_rules() || !Self::assistance_allowed(cx) {
            return None;
        }
        let (moment, mover) = self.shown_moment(cx)?;
        Some((moment.request.fen, self.mover_rating(mover)?))
    }

    pub(super) fn ask_what_people_play(&mut self, cx: &mut Context<Self>) {
        let question = self.human_question(cx);
        let asked_for = question
            .as_ref()
            .map(|(fen, rating)| (fen.clone(), rating.get()));
        if asked_for == self.human_play.asked_for {
            return;
        }
        self.human_play = HumanPlay {
            asked_for,
            ..HumanPlay::default()
        };
        let Some((fen, rating)) = question else {
            return;
        };
        let core = cx.global::<AppCore>().clone();
        self.human_play.task = Some(cx.spawn(async move |this, cx| {
            let answer = core
                .lookup(calls::build(|| {
                    Ok(calls::HumanChances {
                        fen: Position::new(fen)?,
                        rating,
                    })
                }))
                .await;
            this.update(cx, |this, cx| {
                this.human_play.task = None;
                this.human_play.chances = answer.warn_on_err().flatten();
                if this.human_play.chances.is_none() {
                    this.human_play.asked_for = None;
                }
                this.redraw(cx);
            })
            .ok();
        }));
    }

    pub(super) fn what_people_play(&self, moment: &ReviewMoment, cx: &App) -> Option<String> {
        let (fen, rating) = self.human_question(cx)?;
        if self.human_play.asked_for != Some((fen, rating.get())) {
            return None;
        }
        let chances = self.human_play.chances.as_deref()?;
        let (best, found) = share(chances, moment.request.best.first()?)?;
        let (played, chosen) = share(chances, &moment.request.played)?;
        Some(text::analysis::humans_find_and_play(
            rating.get().to_string(),
            found,
            best,
            chosen,
            played,
        ))
    }
}
