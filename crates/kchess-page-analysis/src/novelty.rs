use super::*;
use crate::log::ResultExt as _;
use kchess_contracts::ErrorKind;
use kchess_contracts::check::{DatabaseId, Fen, GameDbGameId, Moves, PlayerName};
use kchess_contracts::types::DatabaseSource;
use kchess_contracts::types::GameDbNovelty;
use kchess_ui::text;

const LINE_SETTLES_FOR: Duration = Duration::from_millis(500);

#[derive(Default)]
pub(super) struct Novelty {
    asked_for: String,
    found: Option<GameDbNovelty>,
    task: Option<Task<()>>,
}

pub(super) fn describe(novelty: &GameDbNovelty) -> String {
    if novelty.games == 0 {
        return text::analysis::NOVELTY_THE_GAMES_IN_YOUR_DATABASES.to_string();
    }
    let played: Vec<String> = novelty
        .played
        .iter()
        .map(|played| format!("{} ({})", played.san, played.games))
        .collect();
    text::analysis::novelty_new_to_your_databases_reached(
        text::games_count(text::Count::of(novelty.games as f64)),
        played.join(", "),
    )
}

impl AnalysisPage {
    pub(super) fn find_novelty(&mut self, cx: &mut Context<Self>) {
        let databases: Vec<(String, u64, i64)> = cx
            .global::<GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .filter(|info| info.source != DatabaseSource::Own)
            .map(|info| (info.id.clone(), info.games, info.updated_at))
            .collect();
        let moves = self.mainline();
        let from = self.database_game().cloned();
        if databases.is_empty()
            || moves.is_empty()
            || !self.standard_rules()
            || !Self::assistance_allowed(cx)
        {
            if self.novelty.found.is_some() || self.novelty.task.is_some() {
                let shown = self.novelty.found.is_some();
                self.novelty = Novelty::default();
                if shown {
                    self.redraw(cx);
                }
                cx.notify();
            }
            return;
        }
        let asked_for = format!("{} {databases:?} {from:?}", self.mainline_key());
        if asked_for == self.novelty.asked_for {
            return;
        }
        self.novelty.asked_for = asked_for;
        if self.novelty.found.take().is_some() {
            self.redraw(cx);
        }
        let name = |header: String| {
            let header = header.trim().to_string();
            (!header.is_empty() && header != "?")
                .then(|| PlayerName::new(header))
                .transpose()
        };
        let call = calls::build(|| {
            Ok(calls::GameDbNovelty {
                fen: Fen::new(self.root.fen.clone())?,
                moves: Moves::new(moves)?,
                white: name(self.header("White"))?,
                black: name(self.header("Black"))?,
                database: from
                    .as_ref()
                    .map(|from| DatabaseId::new(from.database.clone()))
                    .transpose()?,
                game: from
                    .as_ref()
                    .map(|from| GameDbGameId::new(from.game))
                    .transpose()?,
            })
        });
        let core = cx.global::<AppCore>().clone();
        self.novelty.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LINE_SETTLES_FOR).await;
            let answer = core.lookup(call).await;
            this.update(cx, |this, cx| {
                this.novelty.task = None;
                let withheld =
                    matches!(&answer, Err(cause) if cause.kind == Some(ErrorKind::Withheld));
                if withheld {
                    this.novelty.asked_for.clear();
                } else {
                    this.novelty.found = answer.warn_on_err();
                    this.redraw(cx);
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    pub(super) fn novelty_mark(&self) -> Option<(String, SharedString)> {
        let found = self.novelty.found.as_ref()?;
        let ply = usize::try_from(found.ply?).ok()?;
        let moves = self.mainline();
        let line = moves.get(..=ply)?;
        Some((path_of(line), describe(found).into()))
    }

    pub(super) fn novelty_badge(&self, last_move: Option<(Square, Square)>) -> Option<Badge> {
        let (path, _) = self.novelty_mark()?;
        let (_, to) = last_move.filter(|_| path == self.path)?;
        Some(Badge {
            square: to,
            glyph: "N",
            color: kchess_ui::theme::chess::novelty(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::describe;
    use kchess_contracts::types::GameDbNovelty;
    use kchess_contracts::types::NoveltyMove;

    #[test]
    fn the_tooltip_names_the_games_before_and_their_moves() {
        let found = GameDbNovelty {
            ply: Some(5),
            games: 12,
            played: vec![
                NoveltyMove {
                    san: "a6".into(),
                    uci: "a7a6".into(),
                    games: 9,
                },
                NoveltyMove {
                    san: "Nf6".into(),
                    uci: "g8f6".into(),
                    games: 3,
                },
            ],
        };
        assert_eq!(
            describe(&found),
            "Novelty: new to your databases. 12 games reached this position and played a6 (9), Nf6 (3)"
        );
        let ended = GameDbNovelty {
            ply: Some(5),
            ..GameDbNovelty::default()
        };
        assert_eq!(
            describe(&ended),
            "Novelty: the games in your databases stopped here"
        );
    }
}
