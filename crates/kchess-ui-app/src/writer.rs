use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use gpui_kit::App;

use crate::quit::{BoxedSave, Saved};

pub(crate) trait Store: Send + 'static {
    type Write: Send + 'static;

    fn write(&mut self, write: Self::Write) -> impl Future<Output = ()> + Send + '_;

    fn flush(&mut self, retry: bool) -> impl Future<Output = Saved> + Send + '_;
}

pub(crate) enum Queued<W> {
    Write(W),
    Flush {
        retry: bool,
        done: oneshot::Sender<Saved>,
    },
}

pub(crate) struct Writer<W> {
    queue: mpsc::UnboundedSender<Queued<W>>,
    closed_error: &'static str,
}

impl<W: Send + 'static> Writer<W> {
    pub(crate) fn start<S: Store<Write = W>>(
        store: S,
        closed_error: &'static str,
        cx: &App,
    ) -> Self {
        let (writer, queue) = Self::queued(closed_error);
        cx.background_executor()
            .spawn(write_in_order(store, queue))
            .detach();
        writer
    }

    pub(crate) fn queued(closed_error: &'static str) -> (Self, mpsc::UnboundedReceiver<Queued<W>>) {
        let (queue, receiver) = mpsc::unbounded();
        (
            Writer {
                queue,
                closed_error,
            },
            receiver,
        )
    }

    pub(crate) fn send(&self, write: W) -> bool {
        self.queue.unbounded_send(Queued::Write(write)).is_ok()
    }

    pub(crate) fn flushed(&self) -> BoxedSave {
        self.flush(true)
    }

    pub(crate) fn written(&self) -> BoxedSave {
        self.flush(false)
    }

    fn flush(&self, retry: bool) -> BoxedSave {
        let (done, answer) = oneshot::channel();
        let sent = self
            .queue
            .unbounded_send(Queued::Flush { retry, done })
            .is_ok();
        let closed_error = self.closed_error;
        Box::pin(async move {
            if !sent {
                return Err(closed_error.to_string());
            }
            answer
                .await
                .unwrap_or_else(|_| Err(closed_error.to_string()))
        })
    }
}

pub(crate) async fn write_in_order<S: Store>(
    mut store: S,
    mut queue: mpsc::UnboundedReceiver<Queued<S::Write>>,
) {
    while let Some(queued) = queue.next().await {
        match queued {
            Queued::Write(write) => store.write(write).await,
            Queued::Flush { retry, done } => {
                let saved = store.flush(retry).await;
                let _ = done.send(saved);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Store, Writer, write_in_order};
    use crate::quit::Saved;
    use futures::executor::LocalPool;
    use futures::task::LocalSpawnExt as _;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Kept {
        refuse: Arc<Mutex<bool>>,
        stored: Arc<Mutex<Vec<u32>>>,
        refused: Vec<u32>,
    }

    impl Kept {
        fn send(&mut self, write: u32) {
            if *self.refuse.lock().unwrap() {
                self.refused.push(write);
            } else {
                self.stored.lock().unwrap().push(write);
            }
        }
    }

    impl Store for Kept {
        type Write = u32;

        async fn write(&mut self, write: u32) {
            self.send(write);
        }

        async fn flush(&mut self, retry: bool) -> Saved {
            if retry {
                for write in std::mem::take(&mut self.refused) {
                    self.send(write);
                }
            }
            match self.refused.first() {
                Some(write) => Err(format!("{write} refused")),
                None => Ok(()),
            }
        }
    }

    #[test]
    fn writes_land_in_order_and_a_flush_waits_for_them() {
        let store = Kept::default();
        let (refuse, stored) = (Arc::clone(&store.refuse), Arc::clone(&store.stored));
        let (writer, queue) = Writer::queued("closed");
        let mut pool = LocalPool::new();
        pool.spawner()
            .spawn_local(write_in_order(store, queue))
            .unwrap();
        for write in 0..50 {
            assert!(writer.send(write));
        }
        assert_eq!(pool.run_until(writer.written()), Ok(()));
        assert_eq!(*stored.lock().unwrap(), (0..50).collect::<Vec<_>>());

        *refuse.lock().unwrap() = true;
        writer.send(50);
        assert_eq!(pool.run_until(writer.written()), Err("50 refused".into()));
        *refuse.lock().unwrap() = false;
        assert_eq!(pool.run_until(writer.written()), Err("50 refused".into()));
        assert_eq!(pool.run_until(writer.flushed()), Ok(()));
        assert_eq!(stored.lock().unwrap().last(), Some(&50));

        let closed: Writer<u32> = Writer::queued("The writer stopped").0;
        assert!(!closed.send(1));
        assert_eq!(
            pool.run_until(closed.flushed()),
            Err("The writer stopped".into())
        );
    }
}
