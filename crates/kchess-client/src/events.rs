use tokio::sync::mpsc;

use crate::client::ClientEvent;

pub const QUEUED_EVENTS: usize = 1024;

pub type Events = mpsc::Receiver<ClientEvent>;

pub(crate) struct EventQueue {
    sender: mpsc::Sender<ClientEvent>,
    missed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Gone;

pub(crate) fn queue(capacity: usize) -> (EventQueue, Events) {
    let (sender, receiver) = mpsc::channel(capacity.max(2));
    (
        EventQueue {
            sender,
            missed: false,
        },
        receiver,
    )
}

impl EventQueue {
    pub(crate) fn send(&mut self, event: ClientEvent) -> Result<(), Gone> {
        if event == ClientEvent::Closed {
            return self.close();
        }
        if self.missed {
            match self.sender.try_send(ClientEvent::Reconnected) {
                Ok(()) => self.missed = false,
                Err(mpsc::error::TrySendError::Full(_)) => return Ok(()),
                Err(mpsc::error::TrySendError::Closed(_)) => return Err(Gone),
            }
            if event == ClientEvent::Reconnected {
                return Ok(());
            }
        }
        match self.sender.try_send(event) {
            Ok(()) => Ok(()),
            Err(mpsc::error::TrySendError::Closed(_)) => Err(Gone),
            Err(mpsc::error::TrySendError::Full(event)) => {
                if !droppable(&event) {
                    self.missed = true;
                }
                Ok(())
            }
        }
    }

    fn close(&mut self) -> Result<(), Gone> {
        match self.sender.try_send(ClientEvent::Closed) {
            Ok(()) => Ok(()),
            Err(mpsc::error::TrySendError::Closed(_)) => Err(Gone),
            Err(mpsc::error::TrySendError::Full(_)) => {
                let sender = self.sender.clone();
                tokio::spawn(async move {
                    let _ = sender.send(ClientEvent::Closed).await;
                });
                Ok(())
            }
        }
    }
}

fn droppable(event: &ClientEvent) -> bool {
    event
        .core()
        .is_some_and(kchess_contracts::CoreEvent::coalesced)
}

#[cfg(test)]
mod tests {
    use kchess_contracts::CoreEvent;
    use kchess_contracts::types::{NetworkState, TablebasePhase, TablebaseProgress};

    use super::*;

    fn network(online: bool) -> ClientEvent {
        ClientEvent::Event(CoreEvent::Network(NetworkState { online }))
    }

    fn drained(events: &mut Events) -> Vec<ClientEvent> {
        let mut drained = Vec::new();
        while let Ok(event) = events.try_recv() {
            drained.push(event);
        }
        drained
    }

    #[tokio::test]
    async fn a_stalled_reader_holds_at_most_the_queue_and_is_told_to_resync_once() {
        let (mut queue, mut events) = queue(4);
        for index in 0..100 {
            queue.send(network(index % 2 == 0)).unwrap();
        }
        assert_eq!(drained(&mut events).len(), 4);
        queue.send(network(true)).unwrap();
        queue.send(network(false)).unwrap();
        assert_eq!(
            drained(&mut events),
            [ClientEvent::Reconnected, network(true), network(false)]
        );
        queue.send(network(true)).unwrap();
        assert_eq!(drained(&mut events), [network(true)]);
    }

    #[tokio::test]
    async fn dropped_progress_alone_needs_no_resync() {
        let (mut queue, mut events) = queue(2);
        queue.send(network(true)).unwrap();
        queue.send(network(false)).unwrap();
        let progress = ClientEvent::Event(CoreEvent::TablebaseProgress(TablebaseProgress {
            phase: TablebasePhase::Downloading,
            received: 1,
            total: 2,
            message: None,
        }));
        queue.send(progress).unwrap();
        drained(&mut events);
        queue.send(network(true)).unwrap();
        assert_eq!(drained(&mut events), [network(true)]);
    }

    #[tokio::test]
    async fn closing_is_delivered_even_to_a_full_queue() {
        let (mut queue, mut events) = queue(2);
        queue.send(network(true)).unwrap();
        queue.send(network(false)).unwrap();
        queue.send(ClientEvent::Closed).unwrap();
        assert_eq!(events.recv().await, Some(network(true)));
        assert_eq!(events.recv().await, Some(network(false)));
        assert_eq!(events.recv().await, Some(ClientEvent::Closed));
    }

    #[tokio::test]
    async fn a_dropped_reader_is_reported_gone() {
        let (mut queue, events) = queue(2);
        drop(events);
        assert_eq!(queue.send(network(true)), Err(Gone));
    }
}
