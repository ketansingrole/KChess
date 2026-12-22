use super::*;

#[derive(Deserialize)]
#[serde(tag = "t", content = "d")]
pub(super) enum TvRecord {
    #[serde(rename = "featured")]
    Featured(TvFeatured),
    #[serde(rename = "fen")]
    Fen(FeedMove),
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
pub(super) struct TvFeatured {
    #[serde(default)]
    pub(super) players: Loose<Vec<TvPlayer>>,
    #[serde(default)]
    pub(super) fen: Loose<String>,
    #[serde(default)]
    pub(super) id: Loose<String>,
    #[serde(default)]
    pub(super) orientation: Loose<String>,
}

pub(super) struct TvPlayer {
    pub(super) side: TvSide,
    pub(super) player: Object<RawPlayer>,
}

impl<'de> Deserialize<'de> for TvPlayer {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(TvPlayer {
            side: object(&value).unwrap_or_default(),
            player: Object(object(&value)),
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct TvSide {
    pub(super) color: Loose<String>,
    pub(super) seconds: Loose<f64>,
}

pub(super) struct Featured {
    pub(super) game_id: String,
    pub(super) fen: String,
    pub(super) raw: String,
    pub(super) white: Object<RawPlayer>,
    pub(super) black: Object<RawPlayer>,
    pub(super) white_clock: Option<f64>,
    pub(super) black_clock: Option<f64>,
    pub(super) orientation: Color,
}

impl Featured {
    pub(super) fn read(data: TvFeatured) -> Option<Featured> {
        let players = data.players.0.unwrap_or_default();
        let side = |color: &str| {
            players
                .iter()
                .find(|player| player.side.color.0.as_deref() == Some(color))
        };
        let fen = display_fen(data.fen.0.as_deref().unwrap_or(""))?;
        let raw = data.fen.0.clone().unwrap_or_default();
        let id = data.id.0.as_deref()?;
        let game_id = kchess_domain::js::slice_utf16(id, 12).to_string();
        let (white, black) = (side("white"), side("black"));
        let seconds = |player: Option<&TvPlayer>| player.and_then(|player| player.side.seconds.0);
        let (white_clock, black_clock) = (seconds(white), seconds(black));
        let player = |player: Option<&TvPlayer>| {
            player.map_or_else(Object::default, |player| player.player.clone())
        };
        let (white, black) = (player(white), player(black));
        let orientation = if data.orientation.0.as_deref() == Some("black") {
            Color::Black
        } else {
            Color::White
        };
        Some(Featured {
            game_id,
            fen,
            raw,
            white,
            black,
            white_clock,
            black_clock,
            orientation,
        })
    }

    pub(super) fn go_on(self, frame: &mut WatchFrame, follow: &TvFollow) -> bool {
        let (moved, missed) = {
            let mut track = lock(&follow.track);
            let key = position_key(&self.fen);
            let moved = track.feed.last() != Some(&key);
            let missed = track
                .raw
                .last()
                .and_then(|before| fen_ply(&self.raw)?.checked_sub(fen_ply(before)?));
            if moved {
                track.feed.push(key);
                track.raw.push(self.raw);
                track.live.push(None);
            }
            (moved, missed)
        };
        frame.white_clock = self.white_clock.or(frame.white_clock);
        frame.black_clock = self.black_clock.or(frame.black_clock);
        if moved {
            frame.fen = self.fen;
            frame.last_move = None;
            match missed.filter(|missed| *missed > 0) {
                Some(missed) if frame.moves.is_some() => {
                    frame.moves_behind = Some(frame.moves_behind.unwrap_or(0) + missed);
                }
                _ => {
                    frame.moves = None;
                    frame.moves_behind = None;
                }
            }
        }
        moved
    }

    pub(super) fn first_frame(&self, session: u64, channel: &str) -> WatchFrame {
        WatchFrame {
            session,
            source: WatchSource::Tv,
            channel: Some(channel.to_string()),
            game_id: self.game_id.clone(),
            white: player_of(&self.white),
            black: player_of(&self.black),
            orientation: self.orientation,
            fen: self.fen.clone(),
            last_move: None,
            white_clock: self.white_clock,
            black_clock: self.black_clock,
            variant: Named::Known(
                kchess_domain::variant::Variant::from_key(channel).unwrap_or_default(),
            ),
            speed: None,
            rated: None,
            clock: None,
            status: None,
            winner: None,
            finished: false,
            start_fen: None,
            moves: None,
            moves_behind: None,
            moves_error: None,
            previous: None,
        }
    }
}

#[derive(Deserialize)]
pub(super) struct FeedMove {
    #[serde(default)]
    pub(super) fen: Loose<String>,
    #[serde(default)]
    pub(super) lm: Loose<String>,
    #[serde(default)]
    pub(super) wc: Loose<f64>,
    #[serde(default)]
    pub(super) bc: Loose<f64>,
}

#[derive(Default, Deserialize)]
pub(super) struct WithName {
    #[serde(default)]
    pub(super) name: Loose<String>,
}

#[derive(Default, Deserialize)]
pub(super) struct Keyed {
    #[serde(default)]
    pub(super) key: Loose<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GameRecord {
    #[serde(default)]
    pub(super) fen: Loose<String>,
    #[serde(default)]
    pub(super) initial_fen: Loose<String>,
    #[serde(default)]
    pub(super) id: Loose<String>,
    #[serde(default)]
    pub(super) status: Loose<WithName>,
    #[serde(default)]
    pub(super) players: Object<Players>,
    #[serde(default)]
    pub(super) winner: Loose<String>,
    #[serde(default)]
    pub(super) variant: Loose<Keyed>,
    #[serde(default)]
    pub(super) last_move: Loose<String>,
    #[serde(default)]
    pub(super) lm: Loose<String>,
    #[serde(default)]
    pub(super) wc: Loose<f64>,
    #[serde(default)]
    pub(super) bc: Loose<f64>,
}

#[derive(Default)]
pub(super) struct Control {
    pub(super) session: u64,
    pub(super) cancel: Option<CancellationToken>,
    pub(super) past: HashMap<String, Vec<TvPastGame>>,
}
