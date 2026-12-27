use super::sync::{DROPS_WITHOUT_NEW_GAMES, MOST_RESUMES};
use super::*;
use crate::lichess::stream::Backoff;

const NEXT_GAME: &str = "\n[Event ";

fn tag<'a>(pgn: &'a str, name: &str) -> Option<&'a str> {
    pgn.lines()
        .take_while(|line| line.starts_with('['))
        .find_map(|line| {
            let (key, value) = line.strip_prefix('[')?.split_once(" \"")?;
            (key == name).then_some(value.strip_suffix("\"]")?)
        })
}

struct Started<'a> {
    second: i64,
    site: &'a str,
}

fn started(pgn: &str) -> Option<Started<'_>> {
    let (date, time) = (tag(pgn, "UTCDate")?, tag(pgn, "UTCTime")?);
    let at = format!("{}T{time}Z", date.replace('.', "-"));
    Some(Started {
        second: kchess_domain::calendar::parse_iso_millis(&at)?,
        site: tag(pgn, "Site")?,
    })
}

struct Received {
    arriving: String,
    searched: usize,
    oldest: Option<i64>,
    in_oldest_second: Vec<String>,
    newest_first: bool,
    fresh: bool,
}

impl Received {
    fn new() -> Received {
        Received {
            arriving: String::new(),
            searched: 0,
            oldest: None,
            in_oldest_second: Vec::new(),
            newest_first: true,
            fresh: false,
        }
    }

    fn text(
        &mut self,
        text: &str,
        on_game: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
    ) -> CoreResult<()> {
        let mut arriving = std::mem::take(&mut self.arriving);
        arriving.push_str(text);
        let mut start = 0;
        let mut from = self.searched;
        while let Some(found) = arriving.get(from..).and_then(|rest| rest.find(NEXT_GAME)) {
            let next = from + found + 1;
            self.whole(arriving.get(start..next).unwrap_or_default(), on_game)?;
            start = next;
            from = next;
        }
        arriving.drain(..start);
        self.searched =
            arriving.floor_char_boundary(arriving.len().saturating_sub(NEXT_GAME.len()));
        self.arriving = arriving;
        Ok(())
    }

    fn whole(
        &mut self,
        pgn: &str,
        on_game: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
    ) -> CoreResult<()> {
        match started(pgn) {
            None => self.newest_first = false,
            Some(Started { second, site }) => {
                if self.oldest != Some(second) {
                    self.newest_first &= self.oldest.is_none_or(|oldest| second < oldest);
                    self.oldest = Some(second);
                    self.in_oldest_second.clear();
                } else if self.in_oldest_second.iter().any(|kept| kept == site) {
                    return Ok(());
                }
                self.in_oldest_second.push(site.to_string());
            }
        }
        self.fresh = true;
        on_game(pgn)
    }

    fn end(&mut self, on_game: &mut (dyn FnMut(&str) -> CoreResult<()> + Send)) -> CoreResult<()> {
        let last = std::mem::take(&mut self.arriving);
        if last.trim().is_empty() {
            return Ok(());
        }
        self.whole(&last, on_game)
    }

    fn cut_off(&mut self) -> Option<i64> {
        self.arriving.clear();
        self.searched = 0;
        self.oldest
            .filter(|_| self.newest_first)
            .map(|second| second + 1_000)
    }
}

impl Lichess {
    pub async fn export_game(&self, id: &str) -> CoreResult<String> {
        let key = format!("{EXPORTED_GAME_CACHE}{id}");
        if let Ok(Some(kept)) = self.store.read_api_cache(&key).await
            && let Some(pgn) = kept.value.as_str().filter(|pgn| finished_pgn(pgn))
        {
            return Ok(pgn.to_string());
        }
        let fetched = self
            .client
            .post("/api/games/export/_ids", &self.anonymous(UsageKind::Games))
            .query(&[("clocks", "true"), ("evals", "false"), ("opening", "true")])
            .accept("application/x-chess-pgn")
            .text(id)
            .read_text(None)
            .await;
        let pgn = match fetched {
            Ok(pgn) => pgn,
            Err(error) => {
                let kept = match self.store.read_api_cache(&key).await {
                    Ok(kept) => kept.and_then(|kept| kept.value.as_str().map(str::to_string)),
                    Err(cause) => {
                        self.host.log(
                            Level::Debug,
                            "lichess",
                            &format!("Kept game read failed: {id} {}", cause.message),
                        );
                        None
                    }
                };
                return kept.ok_or(error);
            }
        };
        if pgn.trim().is_empty() {
            return Err(
                CoreError::new(kchess_contracts::said::THAT_GAME_IS_NOT_ON_LICHESS)
                    .with_kind(ErrorKind::NotFound),
            );
        }
        if pgn.encode_utf16().count() > MAX_PGN_UTF16_UNITS {
            return Err(CoreError::new(
                kchess_contracts::said::THAT_GAME_IS_TOO_LONG_TO_OPEN,
            ));
        }
        if let Err(cause) = self
            .store
            .write_api_cache(&key, &Value::String(pgn.clone()), &|| true)
            .await
        {
            self.host.log(
                Level::Warn,
                "lichess-cache",
                &format!("Keeping a fetched game failed: {id} {}", cause.message),
            );
        }
        Ok(pgn)
    }

    pub async fn recent_games(&self, username: &str, rated: bool) -> CoreResult<Vec<LichessGame>> {
        let (max, lane) = if rated {
            (RATED_GAMES, Lane::Export)
        } else {
            (RECENT_GAMES, Lane::List)
        };
        self.as_any_account(None, UsageKind::Profile, |auth| async move {
            let mut query = vec![
                ("max", max.to_string()),
                ("moves", "false".to_string()),
                ("opening", (!rated).to_string()),
                ("ongoing", "false".to_string()),
            ];
            if rated {
                query.push(("rated", "true".to_string()));
            }
            self.client
                .get(
                    &format!("/api/games/user/{}", path_segment(username)),
                    &auth,
                )
                .query(&query)
                .lane(lane)
                .records("game", max, |raw: GameJson| {
                    Some(normalize_game(&raw, username))
                })
                .await
        })
        .await
        .map_err(|failure| no_such_user(username, failure))
    }

    pub async fn export_pgn(
        &self,
        username: &str,
        query: &[(&str, String)],
        cancel: &CancellationToken,
        on_game: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
    ) -> CoreResult<()> {
        let mut query = query.to_vec();
        let asked = query.len();
        let mut received = Received::new();
        let mut drops = DROPS_WITHOUT_NEW_GAMES;
        let mut resumes = 0;
        loop {
            let read = self
                .export_games(username, &query, cancel, &mut |text| {
                    received.text(text, on_game)
                })
                .await;
            let Err(cause) = read else {
                return received.end(on_game);
            };
            if std::mem::take(&mut received.fresh) {
                drops = 0;
            }
            let dropped = matches!(cause.kind, Some(ErrorKind::Offline | ErrorKind::TimedOut));
            let until = received.cut_off().filter(|_| dropped);
            let Some(until) =
                until.filter(|_| drops < DROPS_WITHOUT_NEW_GAMES && resumes < MOST_RESUMES)
            else {
                return Err(cause);
            };
            self.host.log(
                Level::Info,
                "lichess",
                &format!(
                    "Download of {username}'s games goes on from {until}: {}",
                    cause.message
                ),
            );
            tokio::select! {
                () = tokio::time::sleep(Backoff::default().after(drops)) => {}
                () = cancel.cancelled() => return Err(cause),
                () = self.lifetime().cancelled() => return Err(cause),
            }
            drops += 1;
            resumes += 1;
            query.truncate(asked);
            query.push(("until", until.to_string()));
        }
    }

    async fn export_games(
        &self,
        username: &str,
        query: &[(&str, String)],
        cancel: &CancellationToken,
        on_text: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
    ) -> CoreResult<()> {
        let on_text = Mutex::new(on_text);
        let path = format!("/api/games/user/{}", path_segment(username));
        let result = self
            .as_any_account(None, UsageKind::Games, |auth| {
                let (on_text, path) = (&on_text, &path);
                async move {
                    self.client
                        .get(path, &auth)
                        .query(query)
                        .accept("application/x-chess-pgn")
                        .lane(Lane::Export)
                        .cancel(cancel)
                        .chunks(|text| {
                            let mut on_text = lock(on_text);
                            (*on_text)(text)
                        })
                        .await
                }
            })
            .await;
        match result {
            Err(error) if error.kind == Some(ErrorKind::NotFound) => Err(CoreError::new(
                kchess_contracts::said::no_lichess_player_is_called(username.to_string()),
            )),
            other => other,
        }
    }
}
