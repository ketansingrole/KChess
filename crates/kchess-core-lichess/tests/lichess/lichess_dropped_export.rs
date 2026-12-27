use std::sync::{Arc, Mutex};

use bytes::Bytes;
use futures_util::StreamExt;
use kchess_contracts::{CoreError, ErrorKind};
use kchess_core_base::net::{Answer, Http, NetError, Transport, answer};
use kchess_core_lichess::lichess::accounts::Lichess;
use kchess_core_lichess::lichess::client::{LichessClient, http_client_builder};
use kchess_core_lichess::lichess::policy::Policy;
use tokio_util::sync::CancellationToken;

use crate::fixtures::random::{self, Rng};
use crate::fixtures::{MemoryStore, MemoryTokens, Recording, capabilities_for};

const NEWEST_SECOND: i64 = 1_790_000_000;

#[derive(Clone)]
struct Played {
    created_ms: i64,
    pgn: String,
}

fn played(id: usize, created_ms: i64, moves: &str) -> Played {
    let (days, time) = (
        created_ms.div_euclid(86_400_000),
        created_ms.rem_euclid(86_400_000) / 1_000,
    );
    let (year, month, day) = kchess_domain::calendar::civil_from_days(days).unwrap();
    let pgn = format!(
        "[Event \"Rated blitz game\"]\n[Site \"https://lichess.org/Game{id:04}\"]\n\
         [White \"Zoë\"]\n[Black \"Bob\"]\n[Result \"1-0\"]\n\
         [UTCDate \"{year:04}.{month:02}.{day:02}\"]\n\
         [UTCTime \"{:02}:{:02}:{:02}\"]\n\n{moves} 1-0\n\n\n",
        time / 3_600,
        time / 60 % 60,
        time % 60
    );
    Played { created_ms, pgn }
}

fn library(count: usize) -> Vec<Played> {
    (0..count)
        .map(|i| {
            let created = NEWEST_SECOND * 1_000 - i as i64 * 400;
            played(i, created, "1. e4 { [%clk 0:03:00] } 1... e5")
        })
        .collect()
}

fn whole(library: &[Played]) -> String {
    library.iter().map(|game| game.pgn.as_str()).collect()
}

#[derive(Clone, Copy, Debug)]
enum Link {
    Whole,
    CutAfter(usize),
    SilentAfter(usize),
    Refused(u16),
    Unreachable,
}

struct Site {
    library: Vec<Played>,
    link: Box<dyn Fn(usize) -> Link + Send + Sync>,
    piece: usize,
    asked: Mutex<Vec<Option<i64>>>,
}

impl Transport for Site {
    fn execute(&self, request: reqwest::Request) -> Answer {
        let url = request.url().clone();
        let until = url
            .query_pairs()
            .find(|(key, _)| key == "until")
            .map(|(_, value)| value.parse::<i64>().unwrap());
        let turn = {
            let mut asked = self.asked.lock().unwrap();
            asked.push(until);
            asked.len()
        };
        let body: Vec<u8> = self
            .library
            .iter()
            .filter(|game| until.is_none_or(|until| game.created_ms < until))
            .flat_map(|game| game.pgn.bytes())
            .collect();
        let pieces = |bytes: &[u8]| {
            let pieces: Vec<_> = bytes
                .chunks(self.piece)
                .map(|piece| Ok(Bytes::copy_from_slice(piece)))
                .collect();
            futures_util::stream::iter(pieces)
        };
        let part = |bytes: usize| pieces(&body[..bytes.min(body.len())]);
        let answered = match (self.link)(turn) {
            Link::Whole => answer(url, 200, &[], pieces(&body)),
            Link::CutAfter(bytes) => {
                let cut = futures_util::stream::iter([Err(std::io::Error::other("cut"))]);
                answer(url, 200, &[], part(bytes).chain(cut))
            }
            Link::SilentAfter(bytes) => {
                let silence = futures_util::stream::pending();
                answer(url, 200, &[], part(bytes).chain(silence))
            }
            Link::Refused(status) => answer(url, status, &[], pieces(b"{}")),
            Link::Unreachable => Err(NetError::Transport {
                timeout: false,
                message: "no route".into(),
            }),
        };
        Box::pin(async move { answered })
    }
}

struct Exported {
    outcome: Result<(), CoreError>,
    asked: Vec<Option<i64>>,
    text: String,
}

async fn export_from(
    library: Vec<Played>,
    piece: usize,
    link: impl Fn(usize) -> Link + Send + Sync + 'static,
    cancel: &CancellationToken,
) -> Exported {
    let site = Arc::new(Site {
        library,
        link: Box::new(link),
        piece,
        asked: Mutex::default(),
    });
    let host = Arc::new(Recording::default());
    let transport = Arc::clone(&site) as Arc<dyn Transport>;
    let http = Http::build(http_client_builder(), None, None, Some(transport)).unwrap();
    let policy = Policy::new(host.clone(), host.clone(), http, CancellationToken::new());
    let lichess = Lichess::new(
        LichessClient::with_base("http://lichess.test", policy),
        capabilities_for(&host),
        MemoryStore::with_accounts(&[]),
        MemoryTokens::with(&[]),
        host,
    );
    let mut text = String::new();
    let outcome = lichess
        .export_pgn("Zoe", &[("since", "1".into())], cancel, &mut |game| {
            text.push_str(game);
            Ok(())
        })
        .await;
    let asked = site.asked.lock().unwrap().clone();
    Exported {
        outcome,
        asked,
        text,
    }
}

async fn export(
    library: &[Played],
    link: impl Fn(usize) -> Link + Send + Sync + 'static,
) -> Exported {
    export_from(library.to_vec(), 700, link, &CancellationToken::new()).await
}

#[tokio::test(start_paused = true)]
async fn a_players_download_goes_on_from_the_last_whole_game_when_the_connection_is_cut() {
    let library = library(500);
    let most = whole(&library[..450]).len() + 30;
    let exported = export(&library, move |turn| match turn {
        1 => Link::CutAfter(most),
        _ => Link::Whole,
    })
    .await;
    exported.outcome.unwrap();
    assert_eq!(exported.text, whole(&library));
    let second_of_last_whole_game = library[449].created_ms / 1_000 * 1_000;
    assert_eq!(
        exported.asked,
        [None, Some(second_of_last_whole_game + 1_000)]
    );
}

#[tokio::test(start_paused = true)]
async fn a_players_download_goes_on_when_the_connection_falls_silent() {
    let library = library(40);
    let exported = export(&library, |turn| match turn {
        1 => Link::SilentAfter(5_000),
        2 => Link::Unreachable,
        _ => Link::Whole,
    })
    .await;
    exported.outcome.unwrap();
    assert_eq!(exported.text, whole(&library));
}

#[test]
fn every_game_arrives_once_whatever_the_link_and_the_pieces() {
    random::check(300, |rng: &mut Rng| {
        let library: Vec<Played> = {
            let mut created = NEWEST_SECOND * 1_000;
            (0..rng.below(60) + 1)
                .map(|id| {
                    created -= [0, 0, 1, 400, 90_000][rng.below(5)];
                    played(id, created, "1. e4 { ünï } 1... e5")
                })
                .collect()
        };
        let cuts: Vec<usize> = (0..rng.below(6)).map(|_| rng.below(9_000)).collect();
        let piece = rng.below(900) + 1;
        let given = cuts.clone();
        let link = move |turn: usize| {
            given
                .get(turn - 1)
                .map_or(Link::Whole, |bytes| Link::CutAfter(*bytes))
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap();
        let cancel = CancellationToken::new();
        let exported = runtime.block_on(export_from(library.clone(), piece, link, &cancel));
        let all = whole(&library);
        match exported.outcome {
            Ok(()) => assert_eq!(exported.text, all, "cuts {cuts:?} piece {piece}"),
            Err(_) => assert!(all.starts_with(&exported.text), "cuts {cuts:?}"),
        }
    });
}

#[tokio::test(start_paused = true)]
async fn a_link_that_brings_no_more_games_ends_the_download() {
    let library = library(50);
    let exported = export(&library, |turn| match turn {
        1 => Link::CutAfter(5_000),
        _ => Link::CutAfter(0),
    })
    .await;
    assert_eq!(exported.outcome.unwrap_err().kind, Some(ErrorKind::Offline));
    assert_eq!(exported.asked.len(), 7);
}

#[tokio::test(start_paused = true)]
async fn a_download_that_received_nothing_or_was_refused_is_not_asked_again() {
    let nothing = export(&library(50), |_| Link::CutAfter(0)).await;
    assert!(nothing.outcome.is_err());
    assert_eq!(nothing.asked, [None]);
    let refused = export(&library(50), |_| Link::Refused(500)).await;
    assert!(refused.outcome.is_err());
    assert_eq!(refused.asked, [None]);
    let refused_later = export(&library(50), |turn| match turn {
        1 => Link::CutAfter(5_000),
        _ => Link::Refused(403),
    })
    .await;
    assert!(refused_later.outcome.is_err());
    assert_eq!(refused_later.asked.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn a_cut_download_waits_while_lichess_still_counts_it_or_is_away() {
    let library = library(50);
    let started = tokio::time::Instant::now();
    let exported = export(&library, |turn| match turn {
        1 => Link::CutAfter(5_000),
        2 => Link::Refused(429),
        3 => Link::Refused(502),
        _ => Link::Whole,
    })
    .await;
    exported.outcome.unwrap();
    assert_eq!(exported.text, whole(&library));
    assert!(started.elapsed() >= std::time::Duration::from_secs(60));
}

#[tokio::test(start_paused = true)]
async fn a_cut_download_outlasts_a_minute_and_a_half_without_a_connection() {
    let library = library(50);
    let started = tokio::time::Instant::now();
    let exported = export(&library, move |turn| match turn {
        1 => Link::CutAfter(5_000),
        _ if started.elapsed() < std::time::Duration::from_secs(90) => Link::Unreachable,
        _ => Link::Whole,
    })
    .await;
    exported.outcome.unwrap();
    assert_eq!(exported.text, whole(&library));
}

#[tokio::test(start_paused = true)]
async fn games_out_of_order_or_without_a_time_are_not_gone_on_from() {
    let mut reversed = library(50);
    reversed.reverse();
    let mut untimed = library(50);
    for game in &mut untimed {
        game.pgn = game.pgn.replace("[UTCTime ", "[Time ");
    }
    for library in [reversed, untimed] {
        let cut = export(&library, |_| Link::CutAfter(5_000)).await;
        assert_eq!(cut.outcome.unwrap_err().kind, Some(ErrorKind::Offline));
        assert_eq!(cut.asked.len(), 1);
        let kept = export(&library, |_| Link::Whole).await;
        kept.outcome.unwrap();
        assert_eq!(kept.text, whole(&library));
    }
}

#[tokio::test(start_paused = true)]
async fn cancel_ends_the_wait_before_a_download_goes_on() {
    let cancel = CancellationToken::new();
    let cancelling = cancel.clone();
    let exported = export_from(
        library(50),
        700,
        move |_| {
            let cancelling = cancelling.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                cancelling.cancel();
            });
            Link::CutAfter(5_000)
        },
        &cancel,
    )
    .await;
    assert!(exported.outcome.is_err());
    assert_eq!(exported.asked.len(), 1);
}
