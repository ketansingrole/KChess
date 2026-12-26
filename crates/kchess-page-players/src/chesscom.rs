use super::cards::{detail_rows, player_heading};
use super::*;
use kchess_contracts::check::{ChesscomUsername, check};
use kchess_contracts::types::{ChesscomPlayer, ChesscomRating, ChesscomSpeed};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

pub(super) const SITES: [GameSite; 2] = [GameSite::Lichess, GameSite::Chesscom];

pub(super) fn site_label(site: GameSite) -> &'static str {
    match site {
        GameSite::Lichess => text::NAV_LICHESS.as_str(),
        GameSite::Chesscom => "Chess.com",
    }
}

pub(super) fn field_label(site: GameSite) -> &'static str {
    match site {
        GameSite::Lichess => text::players::LICHESS_USERNAME.as_str(),
        GameSite::Chesscom => text::players::CHESS_COM_USERNAME.as_str(),
    }
}

pub(super) fn played_speeds(player: &ChesscomPlayer) -> Vec<&ChesscomRating> {
    let mut played: Vec<&ChesscomRating> = player.ratings.iter().collect();
    played.sort_by_key(|rating| std::cmp::Reverse(rating.games()));
    played
}

fn rating_and_date(rating: i64, at: Option<i64>) -> String {
    match at {
        Some(at) => format!("{rating} · {}", local_date(at as f64)),
        None => rating.to_string(),
    }
}

impl PlayersPage {
    pub(super) fn choose_site(
        &mut self,
        site: GameSite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.site == site {
            return;
        }
        self.redo = None;
        self.site = site;
        self.profile_loading.stop();
        self.profile = None;
        self.chesscom = None;
        self.names.clear();
        self.input.update(cx, |input, cx| {
            input.set_placeholder(field_label(site), window, cx);
            input.set_value("", window, cx);
        });
        self.load_missing_board(cx);
        cx.notify();
    }

    pub(super) fn lookup_chesscom(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let username = match check::<ChesscomUsername>(name.clone().into()) {
            Ok(username) => username,
            Err(refusal) => {
                self.profile_loading.refuse(if name.is_empty() {
                    text::players::ENTER_A_CHESS_COM_USERNAME.into()
                } else {
                    refusal
                });
                cx.notify();
                return;
            }
        };
        self.redo = None;
        let turn = self.profile_loading.start();
        self.fide_loading.stop();
        self.fide = None;
        self.names.clear();
        cx.notify();
        let player = cx
            .global::<AppCore>()
            .lookup(calls::ChesscomPlayer { username });
        let task = cx.spawn_in(window, async move |this, cx| {
            let found = player.await;
            this.update_in(cx, |this, window, cx| {
                if !this.profile_loading.settle(turn, "players", &found) {
                    return;
                }
                match found {
                    Ok(player) => this.found_chesscom(player, window, cx),
                    Err(_) => this.chesscom = None,
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    fn found_chesscom(
        &mut self,
        player: ChesscomPlayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let username = player.username.clone();
        self.input.update(cx, |input, cx| {
            input.set_value(username.clone(), window, cx)
        });
        player_search::remember(GameSite::Chesscom, &username, cx);
        let speeds = played_speeds(&player);
        self.chesscom_speed = speeds
            .first()
            .map_or(ChesscomSpeed::Blitz, |rating| rating.speed);
        let items: Vec<Choice> = speeds
            .iter()
            .map(|rating| {
                Choice::new(
                    rating.speed.as_str(),
                    text::chesscom_speed_named(rating.speed).text(),
                )
            })
            .collect();
        let chosen = SharedString::new_static(self.chesscom_speed.as_str());
        self.perf_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&chosen, window, cx);
        });
        self.chesscom = Some(player);
    }

    pub(super) fn choose_chesscom_speed(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(speed) = ChesscomSpeed::ALL
            .iter()
            .copied()
            .find(|speed| speed.as_str() == key)
        {
            self.chesscom_speed = speed;
            cx.notify();
        }
    }

    pub(super) fn chesscom_profile_card(
        &self,
        player: &ChesscomPlayer,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let mut line = games_played(player);
        if let Some(joined) = player.joined_at {
            line.push_str(&text::players::joined(local_date(joined as f64)));
        }
        if let Some(seen) = player.seen_at {
            line.push_str(&text::players::seen(local_date(seen as f64)));
        }
        let ratings: Vec<(text::Message, String)> = played_speeds(player)
            .into_iter()
            .map(|rating| {
                let mut value = rating.rating.to_string();
                if let Some(best) = rating.best {
                    value.push_str(&text::players::best(best));
                }
                (text::chesscom_speed_named(rating.speed), value)
            })
            .collect();
        widgets::card(palette)
            .id("players-chesscom")
            .test_support()
            .gap(space::M)
            .child(player_heading(
                player.title.as_deref(),
                player.username.clone(),
                None,
                line,
                palette,
            ))
            .children(
                player
                    .name
                    .clone()
                    .map(|name| div().text_size(font::BODY).child(name)),
            )
            .child(if ratings.is_empty() {
                widgets::hint(text::players::NO_RATED_GAMES_YET, palette).into_any_element()
            } else {
                v_flex()
                    .gap(space::XS)
                    .child(widgets::heading(text::RATINGS, palette))
                    .child(detail_rows(ratings, palette))
                    .into_any_element()
            })
    }

    pub(super) fn chesscom_record_card(&self, player: &ChesscomPlayer, palette: &Palette) -> Div {
        let Some(rating) = player
            .ratings
            .iter()
            .find(|rating| rating.speed == self.chesscom_speed)
        else {
            return self
                .record_frame(None, palette)
                .child(widgets::hint(text::players::NO_RATED_GAMES_YET, palette));
        };
        let parts = rating
            .deviation
            .map(|deviation| vec![format!("± {deviation}")])
            .unwrap_or_default();
        let count = |value: i64| value as f64;
        let mut rows = vec![(text::GAMES, widgets::format_count(count(rating.games())))];
        if let Some(best) = rating.best {
            rows.push((text::players::BEST_2, rating_and_date(best, rating.best_at)));
        }
        if let Some(at) = rating.rated_at {
            rows.push((text::players::LAST_RATED_GAME, local_date(at as f64)));
        }
        self.record_frame(Some((rating.rating.to_string(), parts)), palette)
            .child(widgets::result_row(
                text::players::RESULTS,
                None,
                (count(rating.win), count(rating.draw), count(rating.loss)),
                palette,
            ))
            .child(detail_rows(rows, palette))
    }
}

fn games_played(player: &ChesscomPlayer) -> String {
    let games: i64 = player.ratings.iter().map(ChesscomRating::games).sum();
    text::games_count(text::Count::of(games as f64))
}

#[cfg(test)]
mod tests {
    use super::played_speeds;
    use kchess_contracts::types::ChesscomPlayer;
    use kchess_contracts::types::ChesscomRating;
    use kchess_contracts::types::ChesscomSpeed;

    fn rating(speed: ChesscomSpeed, games: i64) -> ChesscomRating {
        ChesscomRating {
            speed,
            rating: 1500,
            deviation: None,
            rated_at: None,
            best: None,
            best_at: None,
            win: games,
            draw: 0,
            loss: 0,
        }
    }

    #[test]
    fn speeds_come_most_played_first() {
        let player = ChesscomPlayer {
            username: "p".into(),
            title: None,
            name: None,
            joined_at: None,
            seen_at: None,
            ratings: vec![
                rating(ChesscomSpeed::Bullet, 3),
                rating(ChesscomSpeed::Rapid, 40),
                rating(ChesscomSpeed::Daily, 7),
            ],
        };
        let speeds: Vec<_> = played_speeds(&player)
            .into_iter()
            .map(|rating| rating.speed)
            .collect();
        assert_eq!(
            speeds,
            [
                ChesscomSpeed::Rapid,
                ChesscomSpeed::Daily,
                ChesscomSpeed::Bullet
            ]
        );
    }

    #[test]
    fn one_rated_game_is_not_said_as_games() {
        let player = ChesscomPlayer {
            username: "p".into(),
            title: None,
            name: None,
            joined_at: None,
            seen_at: None,
            ratings: vec![rating(ChesscomSpeed::Rapid, 1)],
        };
        assert_eq!(super::games_played(&player), "1 game");
    }
}
