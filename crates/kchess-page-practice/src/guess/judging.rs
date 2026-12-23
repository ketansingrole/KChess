use super::*;

impl GuessMoves {
    pub(super) fn known_eval(&self, uci: &str) -> Option<Eval> {
        let game = self.game.as_ref()?;
        let listed = self.best.as_ref().and_then(|(ply, lines)| {
            (*ply == self.ply).then(|| {
                lines.iter().find(|line| {
                    line.pv
                        .first()
                        .is_some_and(|first| guess::same_move(&self.canonical(first), uci))
                })
            })?
        });
        if let Some(line) = listed {
            return eval_of(line, self.side);
        }
        let mut history = game.moves[..self.ply].to_vec();
        history.push(uci.to_string());
        Self::ended(game, &history)
    }

    pub(super) fn look_at_played(&mut self, ply: usize, cx: &mut Context<Self>) {
        let Some(played) = self
            .game
            .as_ref()
            .and_then(|game| game.moves.get(ply))
            .cloned()
        else {
            return;
        };
        if let Some(eval) = self.known_eval(&played) {
            self.played_eval = Some((ply, Some(eval)));
            return;
        }
        let Some(game) = &self.game else {
            return;
        };
        let mut history = game.moves[..ply].to_vec();
        history.push(played);
        self.start_probe(Probe::Played(ply), Some(history), cx);
    }

    pub(super) fn judge_pending(&mut self, cx: &mut Context<Self>) {
        let (Some(uci), Some(game)) = (self.pending.clone(), self.game.clone()) else {
            return;
        };
        let have_best = self.best.as_ref().is_some_and(|(ply, _)| *ply == self.ply);
        let played_eval = self
            .played_eval
            .filter(|(ply, _)| *ply == self.ply)
            .map(|(_, eval)| eval);
        if !have_best || played_eval.is_none() {
            if self.probe.is_none() {
                if have_best {
                    self.look_at_played(self.ply, cx);
                    if self.probe.is_none() {
                        return self.judge_pending(cx);
                    }
                } else {
                    self.start_probe(Probe::Best(self.ply), None, cx);
                }
            }
            return;
        }
        let best = self
            .best
            .as_ref()
            .and_then(|(_, lines)| lines.first())
            .and_then(|line| eval_of(line, self.side));
        let played = played_eval.flatten();
        let Some(best) = best else {
            return self.judged(&uci, Evals::default(), cx);
        };
        let evals = Evals {
            best: Some(best),
            guessed: None,
            played,
        };
        if guess::same_move(&uci, &self.canonical(&game.moves[self.ply])) {
            return self.judged(
                &uci,
                Evals {
                    guessed: played,
                    ..evals
                },
                cx,
            );
        }
        if let Some(guessed) = self.known_eval(&uci) {
            return self.judged(
                &uci,
                Evals {
                    guessed: Some(guessed),
                    ..evals
                },
                cx,
            );
        }
        let mut history = game.moves[..self.ply].to_vec();
        history.push(uci);
        self.start_probe(Probe::Guess, Some(history), cx);
    }

    pub(super) fn judged(&mut self, uci: &str, evals: Evals, cx: &mut Context<Self>) {
        let Some(game) = &self.game else {
            return;
        };
        let Some(played) = game
            .moves
            .get(self.ply)
            .map(|played| self.canonical(played))
        else {
            return;
        };
        let mut history = game.moves[..self.ply].to_vec();
        history.push(uci.to_string());
        let san = view::sans(&game.setup, &history)
            .pop()
            .unwrap_or_else(|| uci.to_string());
        let played_san = game.sans.get(self.ply).cloned().unwrap_or_default();
        let judged = guess::judge(uci, &played, evals);
        let best_san = self
            .best
            .as_ref()
            .and_then(|(_, lines)| lines.first())
            .and_then(|line| line.pv.first())
            .and_then(|best| {
                let mut line = game.moves[..self.ply].to_vec();
                line.push(best.clone());
                let mut sans = view::sans(&game.setup, &line);
                (sans.len() == line.len()).then(|| sans.pop()).flatten()
            });
        crate::sound::move_sound(&played_san, crate::sound::By::Player, cx);
        self.guesses.push(Guessed {
            ply: self.ply,
            san,
            played: played_san,
            best_san,
            judged,
        });
        self.pending = None;
        self.best = None;
        self.played_eval = None;
        self.ply += 1;
        self.advance(cx);
    }

    pub(super) fn start_probe(
        &mut self,
        probe: Probe,
        history: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        let Some(game) = &self.game else {
            return;
        };
        let history = history.unwrap_or_else(|| game.moves[..self.ply].to_vec());
        let Some(position) = view::position_at(&game.setup, &history, history.len()) else {
            return;
        };
        let request = AnalysisRequestFields {
            fen: kchess_domain::rules::make_fen(&position),
            lines: if matches!(probe, Probe::Best(_)) {
                BEST_LINES
            } else {
                1
            },
            infinite: Some(true),
            root_fen: Some(game.setup.fen.clone()),
            moves: Some(history),
            client_id: None,
            variant: None,
            lichess_engine: None,
            beside: None,
        };
        self.probe = Some(probe);
        self.engine.search(Some(request), engine_of, cx);
        self.look.start(PROBE_TIME, Self::probe_done, cx);
    }

    pub(super) fn engine_update(&mut self, update: &AnalysisUpdate, cx: &mut Context<Self>) {
        if self.probe.is_none() || !self.engine.receive(update) {
            return;
        }
        self.look.reported(Self::probe_done, cx);
        let reached = update.depth >= PROBE_DEPTH || update.done;
        if reached || self.engine.error.is_some() {
            self.probe_done(cx);
        }
    }

    pub(super) fn probe_done(&mut self, cx: &mut Context<Self>) {
        let Some(probe) = self.probe.take() else {
            return;
        };
        let lines = self.engine.lines().to_vec();
        self.stop_engine(cx);
        match probe {
            Probe::Best(ply) => {
                self.best = Some((ply, lines));
                if ply == self.ply {
                    self.look_at_played(ply, cx);
                    if self.probe.is_none() && self.pending.is_some() {
                        self.judge_pending(cx);
                    }
                }
            }
            Probe::Played(ply) => {
                let eval = lines.first().and_then(|line| eval_of(line, self.side));
                self.played_eval = Some((ply, eval));
                if ply == self.ply && self.pending.is_some() {
                    self.judge_pending(cx);
                }
            }
            Probe::Guess => {
                let Some(uci) = self.pending.clone() else {
                    return;
                };
                let best = self
                    .best
                    .as_ref()
                    .and_then(|(_, lines)| lines.first())
                    .and_then(|line| eval_of(line, self.side));
                let played = self.played_eval.and_then(|(_, eval)| eval);
                let guessed = lines.first().and_then(|line| eval_of(line, self.side));
                self.judged(
                    &uci,
                    Evals {
                        best,
                        guessed,
                        played,
                    },
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub(super) fn stop_engine(&mut self, cx: &mut Context<Self>) {
        self.probe = None;
        self.look.clear();
        self.engine.search(None, engine_of, cx);
    }
}
