use std::io::BufRead;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex};

use super::deep::DeepBuilder;
use super::tree::{Stats, TreeBuilder};
use super::{import, interest};
use kchess_contracts::error::{CoreError, Result};
use kchess_domain::gamedb::{self, Stored};
use kchess_domain::pgn::{PgnItem, PgnReader};
use kchess_domain::result::GameResult;

const BATCH_GAMES: usize = 64;
const BATCH_BYTES: u64 = 256 * 1024;

#[derive(Default)]
pub(super) struct Passed {
    pub(super) moves: Vec<(u64, u16)>,
    pub(super) structures: Vec<u32>,
}

impl Passed {
    pub(super) fn of(outcome: GameResult, fen: Option<&str>, code: &[u8], depth: u32) -> Passed {
        let mut passed = Passed::default();
        if outcome == GameResult::Unknown {
            return passed;
        }
        let Some(start) = gamedb::start_of(fen) else {
            return passed;
        };
        let depth = usize::try_from(depth).unwrap_or(usize::MAX);
        passed.moves.reserve_exact(code.len().min(depth));
        gamedb::walk_line(&start, code, |pos, m| {
            if passed.moves.len() < depth {
                let mv = gamedb::pack_move(m);
                passed.moves.push((gamedb::position_key(pos), mv));
            } else {
                let key = gamedb::structure_key(pos);
                if passed.structures.last() != Some(&key) {
                    passed.structures.push(key);
                }
            }
            true
        });
        passed
    }

    pub(super) fn index(
        &self,
        tree: &mut TreeBuilder,
        deep: &mut DeepBuilder,
        id: i64,
        stats: &Stats,
    ) -> Result<()> {
        for &(key, mv) in &self.moves {
            tree.add(key, mv, stats)?;
        }
        for &key in &self.structures {
            deep.add(key, id)?;
        }
        Ok(())
    }
}

pub(super) struct Ready {
    pub stored: Stored,
    pub passed: Passed,
    pub interest: u16,
}

impl Ready {
    fn of(item: PgnItem, depth: u32) -> Option<Ready> {
        let stored = match item {
            PgnItem::Game(game) => gamedb::store(&game).ok()?,
            PgnItem::TooLarge => return None,
        };
        let fen = stored.fen.as_deref();
        let passed = Passed::of(stored.outcome, fen, &stored.moves, depth);
        let rating = import::rating(&stored);
        let interest = interest::score(fen, &stored.moves, stored.outcome, rating);
        Some(Ready {
            stored,
            passed,
            interest,
        })
    }
}

type Asked<A, R> = (Vec<A>, Sender<Vec<R>>);
type Answers<R> = SyncSender<Result<Receiver<Vec<R>>>>;

fn read<A, R>(
    items: impl Iterator<Item = Result<(A, u64)>>,
    ask: &SyncSender<Asked<A, R>>,
    answers: &Answers<R>,
) -> Option<()> {
    let send = |batch: Vec<A>| {
        let (answer, answered) = channel();
        ask.send((batch, answer)).ok()?;
        answers.send(Ok(answered)).ok()
    };
    let mut batch = Vec::with_capacity(BATCH_GAMES);
    let mut batch_bytes = 0;
    for item in items {
        match item {
            Ok((item, bytes)) => {
                batch.push(item);
                batch_bytes += bytes;
            }
            Err(error) => {
                send(batch)?;
                return answers.send(Err(error)).ok();
            }
        }
        if batch.len() == BATCH_GAMES || batch_bytes >= BATCH_BYTES {
            send(std::mem::replace(
                &mut batch,
                Vec::with_capacity(BATCH_GAMES),
            ))?;
            batch_bytes = 0;
        }
    }
    send(batch)
}

fn prepare<A, R>(asked: &Mutex<Receiver<Asked<A, R>>>, work: &impl Fn(A) -> R) {
    loop {
        let next = crate::tasks::lock(asked).recv();
        let Ok((items, answer)) = next else {
            return;
        };
        answer.send(items.into_iter().map(work).collect()).ok();
    }
}

pub(super) fn in_order<A: Send, R: Send>(
    items: impl Iterator<Item = Result<(A, u64)>> + Send,
    work: impl Fn(A) -> R + Sync,
    mut each: impl FnMut(R) -> Result<()>,
) -> Result<()> {
    let workers = kchess_host::env::cores();
    let (ask, asked) = sync_channel::<Asked<A, R>>(workers);
    let (answers, in_order) = sync_channel(workers * 2);
    let asked = Arc::new(Mutex::new(asked));
    let work = &work;
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let asked = Arc::clone(&asked);
            scope.spawn(move || prepare(&asked, work));
        }
        drop(asked);
        scope.spawn(move || read(items, &ask, &answers));
        for answer in in_order {
            let batch = answer?.recv().map_err(|_| {
                CoreError::new(kchess_contracts::said::THE_IMPORT_STOPPED_TRY_AGAIN)
            })?;
            for ready in batch {
                each(ready)?;
            }
        }
        Ok(())
    })
}

pub(super) fn games(
    input: impl BufRead + Send,
    depth: u32,
    each: impl FnMut(Option<Ready>) -> Result<()>,
) -> Result<()> {
    let mut reader = PgnReader::new(input);
    let items = std::iter::from_fn(move || {
        let before = reader.bytes_read();
        let item = reader.next()?;
        Some(match item {
            Ok(item) => Ok((item, reader.bytes_read() - before)),
            Err(cause) => Err(CoreError::caused_by(
                kchess_contracts::said::COULD_NOT_READ_THAT_FILE,
                cause,
            )),
        })
    });
    in_order(items, |item| Ready::of(item, depth), each)
}

pub(super) fn games_of(text: &str, depth: u32) -> impl Iterator<Item = Option<Ready>> {
    PgnReader::new(text.as_bytes())
        .filter_map(std::io::Result::ok)
        .map(move |item| Ready::of(item, depth))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufReader, Read};

    fn numbered(games: usize) -> String {
        (0..games)
            .map(|game| {
                if game % 7 == 3 {
                    format!("[Round \"{game}\"]\n[Variant \"Atomic\"]\n\n1. e4 *\n\n")
                } else {
                    format!("[Round \"{game}\"]\n[Result \"1-0\"]\n\n1. e4 e5 1-0\n\n")
                }
            })
            .collect()
    }

    #[test]
    fn games_come_in_the_files_order_with_the_unusable_ones_in_their_place() {
        let mut seen = Vec::new();
        games(numbered(1_000).as_bytes(), 40, |ready| {
            seen.push(ready.and_then(|ready| ready.stored.round));
            Ok(())
        })
        .unwrap();
        let expected: Vec<Option<String>> = (0..1_000)
            .map(|game| (game % 7 != 3).then(|| game.to_string()))
            .collect();
        assert_eq!(seen, expected);
    }

    #[test]
    fn an_error_while_writing_ends_the_reading() {
        let mut taken = 0;
        let error = games(numbered(20_000).as_bytes(), 40, |_| {
            taken += 1;
            if taken == 100 {
                return Err(CoreError::new(kchess_contracts::said::IMPORT_CANCELLED));
            }
            Ok(())
        })
        .unwrap_err();
        assert_eq!(taken, 100);
        assert_eq!(
            error.message,
            CoreError::new(kchess_contracts::said::IMPORT_CANCELLED).message
        );
    }

    #[test]
    fn a_file_that_fails_part_way_gives_its_games_and_then_the_error() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
                Err(std::io::Error::other("unplugged"))
            }
        }
        let text = numbered(300);
        let input = BufReader::new(text.as_bytes().chain(Broken));
        let mut taken = 0;
        let error = games(input, 40, |_| {
            taken += 1;
            Ok(())
        })
        .unwrap_err();
        assert!(error.detail.unwrap_or_default().contains("unplugged"));
        assert!(taken >= 299, "{taken}");
    }
}
