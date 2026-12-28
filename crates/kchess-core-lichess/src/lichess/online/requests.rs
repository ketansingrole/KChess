use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use kchess_contracts::types::OnlinePhase;
use kchess_domain::variant::Variant;
use serde_json::Value;

use super::state::{Lane, OnlineOptions};
use crate::lichess::client::Auth;

#[derive(Clone)]
pub(crate) struct StreamRequest {
    pub(crate) method: reqwest::Method,
    pub(crate) path: String,
    pub(crate) auth: Auth,
    pub(crate) form: Option<Vec<(&'static str, String)>>,
    pub(crate) keep_alive: Option<std::time::Duration>,
}

impl StreamRequest {
    pub(crate) fn get(path: impl Into<String>, auth: &Auth) -> StreamRequest {
        StreamRequest {
            method: reqwest::Method::GET,
            path: path.into(),
            auth: auth.clone(),
            form: None,
            keep_alive: None,
        }
    }

    pub(crate) fn kept_alive(self, every: std::time::Duration) -> StreamRequest {
        StreamRequest {
            keep_alive: Some(every),
            ..self
        }
    }
}

pub(crate) type Emitter = Arc<dyn Fn(Value) + Send + Sync>;
pub(crate) type Quiet =
    Arc<dyn Fn(OnlinePhase, Option<&kchess_contracts::said::Said>) + Send + Sync>;

#[derive(Clone)]
pub(crate) struct Listen {
    pub(crate) lane: Lane,
    pub(crate) reconnect: bool,
    pub(crate) finished: Option<Arc<AtomicBool>>,
    pub(crate) quiet: Option<Quiet>,
    pub(crate) session: u64,
    pub(crate) account: String,
    pub(crate) game_id: String,
    pub(crate) refused: Option<&'static kchess_contracts::said::Said>,
    pub(crate) challenges: Option<Auth>,
    pub(crate) look_again: Option<tokio::sync::watch::Receiver<()>>,
}

impl Listen {
    pub(crate) fn over(&self) -> bool {
        self.finished
            .as_ref()
            .is_some_and(|finished| finished.load(std::sync::atomic::Ordering::SeqCst))
    }
}

pub(crate) fn game_body(options: &OnlineOptions) -> Vec<(&'static str, String)> {
    let has_fen = options.fen.as_deref().is_some_and(|fen| !fen.is_empty());
    let variant = if has_fen && options.variant != Some(Variant::Chess960) {
        Some("fromPosition")
    } else {
        options.variant.map(Variant::as_str)
    };
    let variant = variant.filter(|variant| !variant.is_empty() && *variant != "standard");
    let mut body = vec![
        ("rated", options.rated.to_string()),
        ("color", options.color.as_str().to_string()),
    ];
    if let Some(variant) = variant {
        body.push(("variant", variant.to_string()));
    }
    if let Some(fen) = &options.fen {
        body.push(("fen", fen.clone()));
    }
    body
}

#[cfg(test)]
mod tests {
    use kchess_contracts::types::ChallengeColor;

    use super::*;

    #[test]
    fn the_variant_sent_follows_the_variant_and_the_position() {
        const FEN: &str = "4k3/8/8/8/8/8/8/4K3 w - - 0 1";
        let cases: [(Option<Variant>, Option<&str>, Option<&str>); 7] = [
            (None, None, None),
            (Some(Variant::Standard), None, None),
            (Some(Variant::Atomic), None, Some("atomic")),
            (Some(Variant::Chess960), None, Some("chess960")),
            (Some(Variant::Chess960), Some(FEN), Some("chess960")),
            (Some(Variant::Standard), Some(FEN), Some("fromPosition")),
            (None, Some(""), None),
        ];
        for (variant, fen, sent) in cases {
            let options = OnlineOptions {
                minutes: 5,
                increment: 3,
                days: None,
                variant,
                fen: fen.map(str::to_string),
                color: ChallengeColor::White,
                rated: false,
                target: None,
                account: None,
                ai_level: None,
            };
            let body = game_body(&options);
            let found = body
                .iter()
                .find(|(key, _)| *key == "variant")
                .map(|(_, value)| value.as_str());
            assert_eq!(found, sent, "{variant:?} from {fen:?}");
            assert_eq!(body[0], ("rated", "false".to_string()));
            assert_eq!(body[1], ("color", "white".to_string()));
        }
    }
}
