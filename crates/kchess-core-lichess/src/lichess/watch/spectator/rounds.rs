use super::super::{BroadcastGame, MAX_PGN, broadcast_game};
use super::*;

impl Inner {
    pub(super) async fn follow_pgn(
        &self,
        path: &str,
        id: &str,
        one_round: bool,
        session: u64,
        token: &CancellationToken,
    ) -> CoreResult<()> {
        let round = one_round.then_some(id);
        let mut buffer = String::new();
        let mut reopening = Reopening::new(self.lichess.host(), token);
        let mut told = false;
        let say = |reconnecting: Option<Said>| {
            self.sink.broadcast(BroadcastUpdate {
                session,
                round_id: id.to_string(),
                games: Vec::new(),
                ended: None,
                error: None,
                reconnecting,
            });
        };
        let deliver = |games: Vec<BroadcastGame>| {
            if games.is_empty() || token.is_cancelled() {
                return;
            }
            let mut rounds: Vec<(String, Vec<BroadcastGame>)> = Vec::new();
            for game in games {
                let Some(id) = round.map(str::to_string).or_else(|| round_of(&game.pgn)) else {
                    continue;
                };
                match rounds.iter_mut().find(|(known, _)| *known == id) {
                    Some((_, games)) => games.push(game),
                    None => rounds.push((id, vec![game])),
                }
            }
            for (round_id, games) in rounds {
                self.sink.broadcast(BroadcastUpdate {
                    session,
                    round_id,
                    games,
                    ended: None,
                    error: None,
                    reconnecting: None,
                });
            }
        };
        loop {
            let read = self
                .lichess
                .client()
                .get(path, &self.watcher())
                .lane(Lane::Live)
                .cancel(token)
                .opened_chunks(
                    || {
                        reopening.opened();
                        if std::mem::take(&mut told) && !token.is_cancelled() {
                            say(None);
                        }
                    },
                    |chunk| {
                        if token.is_cancelled() {
                            return Ok(());
                        }
                        buffer.push_str(chunk);
                        if buffer.len() > MAX_PGN {
                            let cut = buffer.len() - MAX_PGN;
                            let cut = (cut..buffer.len())
                                .find(|i| buffer.is_char_boundary(*i))
                                .unwrap_or(buffer.len());
                            buffer.drain(..cut);
                        }
                        deliver(take_pgn_games(&mut buffer, false));
                        Ok(())
                    },
                )
                .await;
            let Err(cause) = read else {
                break;
            };
            buffer.clear();
            let lost = |said: Option<&Said>| {
                if let Some(said) = said {
                    told = true;
                    say(Some(said.clone()));
                }
            };
            if !reopening.after(&cause, lost).await {
                return Err(cause);
            }
        }
        deliver(take_pgn_games(&mut buffer, true));
        Ok(())
    }
}

fn round_of(pgn: &str) -> Option<String> {
    let url = pgn
        .lines()
        .find_map(|line| line.trim().strip_prefix("[BroadcastURL \""))?;
    let url = url.split('"').next()?;
    let (_, id) = url.trim_end_matches('/').rsplit_once('/')?;
    crate::lichess::is_lichess_id(id).then(|| id.to_string())
}

fn take_pgn_games(buffer: &mut String, finished: bool) -> Vec<BroadcastGame> {
    let text = std::mem::take(buffer);
    let mut parts: Vec<&str> = text.split("\n\n\n").collect();
    let rest = if finished { None } else { parts.pop() };
    let games = parts.into_iter().filter_map(broadcast_game).collect();
    if let Some(rest) = rest {
        buffer.push_str(rest);
    }
    games
}
