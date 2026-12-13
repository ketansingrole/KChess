use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use kchess_games::controller::{Controller, Issued, Outcome, SessionId};
use tokio::sync::{mpsc, oneshot, watch};

use crate::tasks::{Scope, lock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lifecycle {
    Active,
    Closing,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Closed,
    Full,
}

pub type Performed<I> = Pin<Box<dyn Future<Output = Option<I>> + Send>>;

pub trait Perform<C: Controller>: Send + Sync + 'static {
    fn perform(&self, issued: Issued<C::Effect>) -> Performed<C::Input>;
}

type Answer<C> = Outcome<<C as Controller>::Effect, <C as Controller>::Refusal>;

struct Envelope<C: Controller> {
    input: C::Input,
    answer: Option<oneshot::Sender<Answer<C>>>,
}

pub struct Owner<C: Controller> {
    shared: Arc<Shared<C>>,
}

impl<C: Controller> Clone for Owner<C> {
    fn clone(&self) -> Self {
        Owner {
            shared: self.shared.clone(),
        }
    }
}

struct Shared<C: Controller> {
    session: SessionId,
    intake: std::sync::Mutex<Option<mpsc::Sender<Envelope<C>>>>,
    closing: Arc<AtomicBool>,
    lifecycle: watch::Sender<Lifecycle>,
    children: Scope,
    stepping: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl<C> Owner<C>
where
    C: Controller + Send + 'static,
    C::Input: Send + 'static,
    C::Context: Send + 'static,
    C::Effect: Clone + Send + 'static,
    C::Refusal: Send + 'static,
{
    pub fn open(
        controller: C,
        capacity: usize,
        context: impl Fn() -> C::Context + Send + 'static,
        perform: impl Perform<C>,
    ) -> Owner<C> {
        let capacity = capacity.max(1);
        let session = controller.session();
        let (intake, inputs) = mpsc::channel(capacity);
        let (feedback, fed) = mpsc::unbounded_channel();
        let (effects, issued) = mpsc::channel(capacity);
        let shared = Arc::new(Shared {
            session,
            intake: std::sync::Mutex::new(Some(intake)),
            closing: Arc::new(AtomicBool::new(false)),
            lifecycle: watch::Sender::new(Lifecycle::Active),
            children: Scope::default(),
            stepping: std::sync::Mutex::new(None),
        });
        let worker = shared.children.clone();
        let performer = Arc::new(perform);
        let spawned = worker
            .enter(|| crate::tasks::spawn(perform_in_order::<C>(issued, feedback, performer)));
        drop(spawned);
        let stepping = crate::tasks::spawn(step_in_order(
            controller,
            context,
            inputs,
            fed,
            effects,
            shared.closing.clone(),
        ));
        *lock(&shared.stepping) = Some(stepping);
        Owner { shared }
    }

    pub fn session(&self) -> SessionId {
        self.shared.session
    }

    pub fn lifecycle(&self) -> Lifecycle {
        *self.shared.lifecycle.borrow()
    }

    fn intake(&self) -> Result<mpsc::Sender<Envelope<C>>, Refused> {
        lock(&self.shared.intake).clone().ok_or(Refused::Closed)
    }

    pub async fn send(&self, input: C::Input) -> Result<Answer<C>, Refused> {
        let (answer, answered) = oneshot::channel();
        let envelope = Envelope {
            input,
            answer: Some(answer),
        };
        self.intake()?
            .send(envelope)
            .await
            .map_err(|_| Refused::Closed)?;
        answered.await.map_err(|_| Refused::Closed)
    }

    pub fn offer(&self, input: C::Input) -> Result<oneshot::Receiver<Answer<C>>, Refused> {
        let (answer, answered) = oneshot::channel();
        let envelope = Envelope {
            input,
            answer: Some(answer),
        };
        self.intake()?
            .try_send(envelope)
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => Refused::Full,
                mpsc::error::TrySendError::Closed(_) => Refused::Closed,
            })?;
        Ok(answered)
    }

    pub async fn close(&self) {
        let first = !self.shared.closing.swap(true, Ordering::SeqCst);
        if first {
            self.shared.lifecycle.send_replace(Lifecycle::Closing);
            lock(&self.shared.intake).take();
            self.shared.children.close().await;
            let stepping = lock(&self.shared.stepping).take();
            if let Some(stepping) = stepping {
                let _ = stepping.await;
            }
            self.shared.lifecycle.send_replace(Lifecycle::Closed);
            return;
        }
        let mut lifecycle = self.shared.lifecycle.subscribe();
        let _ = lifecycle
            .wait_for(|state| *state == Lifecycle::Closed)
            .await;
    }
}

async fn step_in_order<C>(
    mut controller: C,
    context: impl Fn() -> C::Context,
    mut inputs: mpsc::Receiver<Envelope<C>>,
    mut fed: mpsc::UnboundedReceiver<C::Input>,
    effects: mpsc::Sender<Issued<C::Effect>>,
    closing: Arc<AtomicBool>,
) where
    C: Controller,
    C::Effect: Clone,
{
    let mut feeding = true;
    loop {
        let envelope = tokio::select! {
            biased;
            envelope = inputs.recv() => match envelope {
                Some(envelope) => envelope,
                None => break,
            },
            input = fed.recv(), if feeding => match input {
                Some(input) => Envelope { input, answer: None },
                None => {
                    feeding = false;
                    continue;
                }
            },
        };
        if closing.load(Ordering::SeqCst) {
            continue;
        }
        let outcome = controller.step(envelope.input, &context());
        let issued: Vec<_> = outcome.effects.clone();
        for issued in issued {
            if effects.send(issued).await.is_err() {
                break;
            }
        }
        if let Some(answer) = envelope.answer {
            let _ = answer.send(outcome);
        }
    }
    drop(controller);
}

async fn perform_in_order<C: Controller>(
    mut issued: mpsc::Receiver<Issued<C::Effect>>,
    feedback: mpsc::UnboundedSender<C::Input>,
    performer: Arc<impl Perform<C>>,
) {
    while let Some(effect) = issued.recv().await {
        if let Some(input) = performer.perform(effect).await
            && feedback.send(input).is_err()
        {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
