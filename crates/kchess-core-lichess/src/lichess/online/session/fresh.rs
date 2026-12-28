use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use kchess_contracts::error::ErrorKind;
use kchess_core_base::connectivity::{Connectivity, Follower, Moves};
use tokio_util::sync::CancellationToken;

use super::StreamRead;
use crate::host::{Host, Level};
use crate::lichess::online::requests::{Emitter, Listen, StreamRequest};
use crate::lichess::online::state::{Lane, OnlineSession};

const TRIES: u32 = 4;

pub(super) struct Fresh {
    connectivity: Option<Arc<Connectivity>>,
    moves: Moves,
    asked: Option<tokio::sync::watch::Receiver<()>>,
    _follower: Option<Follower>,
}

impl Fresh {
    pub(super) fn new(host: &Arc<dyn Host>, options: &Listen) -> Fresh {
        let connectivity = host.connectivity().filter(|_| options.reconnect);
        let follower = connectivity.as_ref().and_then(|connectivity| {
            if options.lane == Lane::Game {
                Some(connectivity.follow(Arc::clone(host)))
            } else {
                connectivity.watch(Arc::clone(host));
                None
            }
        });
        Fresh {
            moves: Moves::of(connectivity.as_deref()),
            connectivity,
            asked: options.look_again.clone(),
            _follower: follower,
        }
    }

    fn opening(&mut self) {
        if let Some(connectivity) = &self.connectivity {
            connectivity.glance();
        }
        self.moves.forget();
        if let Some(asked) = &mut self.asked {
            asked.mark_unchanged();
        }
    }

    async fn wanted(&mut self) {
        let asked = async {
            match &mut self.asked {
                Some(asked) => {
                    if asked.changed().await.is_err() {
                        std::future::pending().await
                    }
                }
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            () = self.moves.next() => {}
            () = asked => {}
        }
    }
}

pub(super) struct Opening {
    pub(super) replaces: bool,
    opened: CancellationToken,
    heard: Arc<AtomicBool>,
}

impl Opening {
    fn new(heard: &Arc<AtomicBool>, replaces: bool) -> Opening {
        Opening {
            replaces,
            opened: CancellationToken::new(),
            heard: Arc::clone(heard),
        }
    }

    pub(super) fn opened(&self) {
        self.opened.cancel();
    }

    pub(super) fn heard(&self) {
        self.heard.store(true, Ordering::SeqCst);
    }

    pub(super) fn has_heard(&self) -> bool {
        self.heard.load(Ordering::SeqCst)
    }
}

enum Replacing {
    Opened,
    Ended(StreamRead),
    Outdated,
}

fn game_over() -> StreamRead {
    StreamRead {
        outcome: Ok(()),
        received: true,
        malformed: false,
    }
}

impl OnlineSession {
    pub(super) async fn read_and_replace(
        &self,
        request: &StreamRequest,
        cancel: &CancellationToken,
        emit: &Emitter,
        options: &Listen,
        fresh: &mut Fresh,
    ) -> StreamRead {
        fresh.opening();
        let heard = Arc::new(AtomicBool::new(false));
        let read = |opening: Opening| {
            Box::pin(async move {
                self.read_once(request, cancel, emit, options, &opening)
                    .await
            })
        };
        let mut current = read(Opening::new(&heard, false));
        'reading: loop {
            tokio::select! {
                biased;
                ended = &mut current => return ended,
                () = fresh.wanted() => {}
            }
            let mut ended = None;
            let mut failures = 0;
            loop {
                if options.over() {
                    return game_over();
                }
                let opening = Opening::new(&heard, true);
                let opened = opening.opened.clone();
                let mut next = read(opening);
                let replacing = loop {
                    tokio::select! {
                        biased;
                        () = opened.cancelled() => break Replacing::Opened,
                        read = &mut current, if ended.is_none() => {
                            if cancel.is_cancelled() || options.over() {
                                return read;
                            }
                            ended = Some(read);
                        }
                        read = &mut next => break Replacing::Ended(read),
                        () = fresh.wanted() => break Replacing::Outdated,
                    }
                };
                let failed = match replacing {
                    Replacing::Opened if options.over() => return game_over(),
                    Replacing::Opened => {
                        current = next;
                        continue 'reading;
                    }
                    Replacing::Outdated => continue,
                    Replacing::Ended(read) if opened.is_cancelled() => return read,
                    Replacing::Ended(read) => read.outcome,
                };
                if let Some(ended) = ended {
                    return ended;
                }
                failures += 1;
                let try_again = failed.as_ref().is_err_and(|cause| {
                    cause.is_transient() && cause.kind != Some(ErrorKind::RateLimited)
                });
                if failures == TRIES || !try_again {
                    continue 'reading;
                }
                self.log(
                    Level::Debug,
                    format!("Stream not replaced yet: {} {failures}", options.account),
                );
                tokio::select! {
                    biased;
                    ended = &mut current => return ended,
                    () = fresh.wanted() => {}
                    () = tokio::time::sleep(self.inner.backoff.after(failures)) => {}
                }
            }
        }
    }
}
