use tokio::sync::mpsc;

use crate::client::ClientEvent;

pub const QUEUED_EVENTS: usize = 1024;

use crate::protocol::Charge;

pub struct QueuedEvent(pub(crate) ClientEvent, pub(crate) Option<Charge>);

impl QueuedEvent {
    pub fn into_parts(self) -> (ClientEvent, usize) {
        (self.0, self.1.as_ref().map_or(0, Charge::bytes))
    }
}

pub struct Events(pub mpsc::Receiver<QueuedEvent>);

impl Events {
    pub async fn recv(&mut self) -> Option<ClientEvent> {
        self.0.recv().await.map(|item| item.0)
    }

    pub fn try_recv(&mut self) -> Result<ClientEvent, mpsc::error::TryRecvError> {
        self.0.try_recv().map(|item| item.0)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

pub(crate) struct EventQueue {
    sender: mpsc::Sender<QueuedEvent>,
    ends_in_resync: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Gone;

pub(crate) fn queue(capacity: usize) -> (EventQueue, Events) {
    let (sender, receiver) = mpsc::channel(capacity.max(2) + 1);
    (
        EventQueue {
            sender,
            ends_in_resync: false,
        },
        Events(receiver),
    )
}

impl EventQueue {
    pub(crate) fn send(&mut self, event: ClientEvent) -> Result<(), Gone> {
        self.charged(event, None)
    }

    pub(crate) fn charged(
        &mut self,
        event: ClientEvent,
        charge: Option<Charge>,
    ) -> Result<(), Gone> {
        if event == ClientEvent::Closed {
            return self.close();
        }
        if self.sender.is_closed() {
            return Err(Gone);
        }
        let next = match self.sender.capacity() {
            0 | 1
                if matches!(
                    event,
                    ClientEvent::Event(kchess_contracts::CoreEvent::HostRequest(_))
                ) =>
            {
                return Err(Gone);
            }
            0 => return Ok(()),
            1 if self.ends_in_resync || droppable(&event) => return Ok(()),
            1 => ClientEvent::Reconnected,
            _ => event,
        };
        self.ends_in_resync = next == ClientEvent::Reconnected;
        let charge = if self.ends_in_resync { None } else { charge };
        self.sender
            .try_send(QueuedEvent(next, charge))
            .map_err(|_| Gone)
    }

    fn close(&mut self) -> Result<(), Gone> {
        match self.sender.try_send(QueuedEvent(ClientEvent::Closed, None)) {
            Ok(()) => Ok(()),
            Err(mpsc::error::TrySendError::Closed(_)) => Err(Gone),
            Err(mpsc::error::TrySendError::Full(_)) => {
                let sender = self.sender.clone();
                tokio::spawn(async move {
                    let _ = sender.send(QueuedEvent(ClientEvent::Closed, None)).await;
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
        let received = drained(&mut events);
        assert_eq!(
            &received[..4],
            &[network(true), network(false), network(true), network(false)]
        );
        assert_eq!(&received[4..], &[ClientEvent::Reconnected]);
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
        assert_eq!(drained(&mut events), [network(true), network(false)]);
        queue.send(network(true)).unwrap();
        assert_eq!(drained(&mut events), [network(true)]);
    }

    #[tokio::test]
    async fn a_partial_drain_does_not_queue_another_resync_behind_the_first() {
        let (mut queue, mut events) = queue(2);
        for _ in 0..3 {
            queue.send(network(true)).unwrap();
        }
        assert_eq!(events.try_recv().unwrap(), network(true));
        queue.send(network(false)).unwrap();
        assert_eq!(
            drained(&mut events),
            [network(true), ClientEvent::Reconnected]
        );
    }

    #[tokio::test]
    async fn closing_is_delivered_even_to_a_full_queue() {
        let (mut queue, mut events) = queue(2);
        queue.send(network(true)).unwrap();
        queue.send(network(false)).unwrap();
        queue.send(network(true)).unwrap();
        queue.send(ClientEvent::Closed).unwrap();
        assert_eq!(events.recv().await, Some(network(true)));
        assert_eq!(events.recv().await, Some(network(false)));
        assert_eq!(events.recv().await, Some(ClientEvent::Reconnected));
        assert_eq!(events.recv().await, Some(ClientEvent::Closed));
    }

    #[tokio::test]
    async fn a_host_request_cannot_be_replaced_with_a_snapshot() {
        let (mut queue, mut events) = queue(2);
        queue.send(network(true)).unwrap();
        queue.send(network(false)).unwrap();
        let ask = kchess_contracts::HostAsk {
            id: 1,
            request: kchess_contracts::HostRequest::Focus,
        };
        assert_eq!(
            queue.send(ClientEvent::Event(CoreEvent::HostRequest(ask))),
            Err(Gone)
        );
        assert_eq!(drained(&mut events), [network(true), network(false)]);
    }

    #[tokio::test]
    async fn a_dropped_reader_is_reported_gone() {
        let (mut queue, events) = queue(2);
        drop(events);
        assert_eq!(queue.send(network(true)), Err(Gone));
    }
}
