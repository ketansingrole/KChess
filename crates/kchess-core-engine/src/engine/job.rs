use std::collections::BTreeSet;
use std::future::Future;
use std::sync::Arc;

use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use super::uci::{error_summary, search_cancelled};
use crate::host::{Host, Level};
use crate::tasks::aborted as signal_aborted;
use kchess_contracts::error::{CoreError, Result};

#[derive(Default)]
pub(crate) struct Line {
    queue: Arc<watch::Sender<Queue>>,
    issued: u64,
}

#[derive(Default)]
struct Queue {
    serving: u64,
    left: BTreeSet<u64>,
}

impl Line {
    pub(crate) fn join(&mut self) -> Place {
        let ticket = self.issued;
        self.issued += 1;
        Place {
            queue: Arc::clone(&self.queue),
            ticket,
        }
    }
}

pub(crate) struct Place {
    queue: Arc<watch::Sender<Queue>>,
    ticket: u64,
}

impl Place {
    pub(crate) async fn turn(&mut self) {
        let ticket = self.ticket;
        let _ = self
            .queue
            .subscribe()
            .wait_for(|queue| queue.serving == ticket)
            .await;
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let ticket = self.ticket;
        self.queue.send_modify(|queue| {
            if queue.serving != ticket {
                queue.left.insert(ticket);
                return;
            }
            queue.serving += 1;
            while queue.left.remove(&queue.serving) {
                queue.serving += 1;
            }
        });
    }
}

pub(crate) async fn configured(
    token: &CancellationToken,
    configured: impl Future<Output = Result<String>>,
) -> Result<String> {
    tokio::select! {
        biased;
        _ = token.cancelled() => Err(signal_aborted()),
        result = configured => result,
    }
}

pub(crate) fn still_wanted(token: &CancellationToken, epoch: u64, current: u64) -> Result<()> {
    if token.is_cancelled() {
        return Err(signal_aborted());
    }
    if epoch != current {
        return Err(search_cancelled());
    }
    Ok(())
}

pub(crate) fn rules_option(fairy: Option<&'static str>) -> (&'static str, &'static str) {
    match fairy {
        Some(variant) => ("UCI_Variant", variant),
        None => ("UCI_Chess960", "true"),
    }
}

pub(crate) fn position_command(fen: Option<&str>, moves: &[String]) -> String {
    let mut position = match fen {
        Some(fen) => format!("position fen {fen}"),
        None => "position startpos".to_string(),
    };
    if !moves.is_empty() {
        position.push_str(" moves ");
        position.push_str(&moves.join(" "));
    }
    position
}

pub(crate) fn interrupted(
    host: &dyn Host,
    area: &str,
    (stopped, failed): (&str, &str),
    context: &str,
    cause: &CoreError,
    token: &CancellationToken,
) -> bool {
    let interrupted = token.is_cancelled() || cause.aborted;
    let (level, label) = if interrupted {
        (Level::Debug, stopped)
    } else {
        (Level::Warn, failed)
    };
    host.log(
        level,
        area,
        &format!("{label}: {context} {}", error_summary(cause)),
    );
    interrupted
}

#[cfg(test)]
mod tests {
    use super::Line;

    #[tokio::test]
    async fn a_place_dropped_in_line_does_not_let_the_next_start_early() {
        let mut line = Line::default();
        let mut running = line.join();
        running.turn().await;
        let waiting = line.join();
        let mut last = line.join();
        let after = tokio::spawn(async move { last.turn().await });
        drop(waiting);
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
        assert!(
            !after.is_finished(),
            "started while the running job had not ended"
        );
        drop(running);
        after.await.unwrap();
    }
}
