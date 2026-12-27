use super::*;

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
            .read_by_post("/api/games/export/_ids", &self.anonymous(UsageKind::Games))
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
