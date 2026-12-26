use std::fmt::Debug;

use kchess_testkit::random::Rng;

use crate::controller::{Controller, EffectId, Issued, Revision};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    pub late: usize,
    pub max_lag: usize,
    pub max_tick_ms: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientId(pub usize);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Sent {
        step: u64,
        at_ms: u64,
        client: ClientId,
        seen: Revision,
        input: String,
    },
    Answered {
        step: u64,
        effect: EffectId,
        input: String,
    },
    Stepped {
        step: u64,
        verdict: String,
        revision: Revision,
        effects: Vec<EffectId>,
    },
    Late {
        step: u64,
        effect: EffectId,
        due: u64,
    },
    Digest {
        step: u64,
        digest: u64,
    },
}

pub type Choose<C> = Box<dyn Fn(&mut Rng, &C, Revision) -> <C as Controller>::Input>;
pub type Answer<C> =
    Box<dyn Fn(&Issued<<C as Controller>::Effect>) -> Option<<C as Controller>::Input>>;

pub struct World<C: Controller> {
    pub context: Box<dyn Fn(u64) -> C::Context>,
    pub choose: Choose<C>,
    pub answer: Answer<C>,
    pub digest: Box<dyn Fn(&C) -> u64>,
}

struct Delivery<I> {
    due: u64,
    effect: EffectId,
    input: I,
}

pub struct Sim<C: Controller> {
    rng: Rng,
    faults: Faults,
    world: World<C>,
    controller: C,
    seen: Vec<Revision>,
    step: u64,
    now_ms: u64,
    pending: Vec<Delivery<C::Input>>,
    delays: Vec<u64>,
    journal: Vec<Entry>,
}

impl<C> Sim<C>
where
    C: Controller,
    C::Input: Debug,
    C::Refusal: Debug,
{
    pub fn new(
        seed: u64,
        clients: usize,
        faults: Faults,
        controller: C,
        world: World<C>,
    ) -> Sim<C> {
        let revision = controller.revision();
        Sim {
            rng: Rng::new(seed),
            faults,
            world,
            controller,
            seen: vec![revision; clients.max(1)],
            step: 0,
            now_ms: 0,
            pending: Vec::new(),
            delays: Vec::new(),
            journal: Vec::new(),
        }
    }

    pub fn controller(&self) -> &C {
        &self.controller
    }

    pub fn journal(&self) -> &[Entry] {
        &self.journal
    }

    pub fn delay_next_answer(&mut self, steps: u64) {
        self.delays.push(steps);
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    pub fn run(&mut self, steps: u64) {
        for _ in 0..steps {
            self.tick();
        }
    }

    pub fn settle(&mut self, steps: u64) {
        for _ in 0..steps {
            self.advance();
            self.deliver_due();
        }
    }

    pub fn send(&mut self, client: ClientId, input: C::Input) {
        let seen = self.seen[client.0];
        self.journal.push(Entry::Sent {
            step: self.step,
            at_ms: self.now_ms,
            client,
            seen,
            input: format!("{input:?}"),
        });
        self.apply(input);
        self.seen[client.0] = self.controller.revision();
    }

    fn advance(&mut self) {
        self.step += 1;
        self.now_ms += self.rng.below(self.faults.max_tick_ms + 1) as u64;
    }

    fn tick(&mut self) {
        self.advance();
        self.deliver_due();
        let client = ClientId(self.rng.below(self.seen.len()));
        let input = (self.world.choose)(&mut self.rng, &self.controller, self.seen[client.0]);
        self.send(client, input);
        let current = self.controller.revision();
        for (index, seen) in self.seen.iter_mut().enumerate() {
            if index != client.0 && self.rng.below(2) == 0 {
                *seen = current;
            }
        }
        let digest = (self.world.digest)(&self.controller);
        self.journal.push(Entry::Digest {
            step: self.step,
            digest,
        });
    }

    fn deliver_due(&mut self) {
        let step = self.step;
        let (due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|delivery| delivery.due <= step);
        self.pending = waiting;
        for delivery in due {
            self.journal.push(Entry::Answered {
                step,
                effect: delivery.effect,
                input: format!("{:?}", delivery.input),
            });
            self.apply(delivery.input);
        }
    }

    fn apply(&mut self, input: C::Input) {
        let context = (self.world.context)(self.now_ms);
        let outcome = self.controller.step(input, &context);
        self.journal.push(Entry::Stepped {
            step: self.step,
            verdict: format!("{:?}", outcome.verdict),
            revision: outcome.revision,
            effects: outcome.effects.iter().map(|issued| issued.id).collect(),
        });
        for issued in &outcome.effects {
            let Some(input) = (self.world.answer)(issued) else {
                continue;
            };
            self.schedule(issued.id, input);
        }
    }

    fn schedule(&mut self, effect: EffectId, input: C::Input) {
        let lag = if !self.delays.is_empty() {
            self.delays.remove(0)
        } else if self.rng.below(1000) < self.faults.late {
            1 + self.rng.below(self.faults.max_lag + 1) as u64
        } else {
            0
        };
        let due = self.step + 1 + lag;
        if lag > 0 {
            self.journal.push(Entry::Late {
                step: self.step,
                effect,
                due,
            });
        }
        self.pending.push(Delivery { due, effect, input });
    }
}

#[cfg(test)]
mod tests;
