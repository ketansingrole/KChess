use std::fmt::Debug;

use crate::controller::{Controller, EffectId, Issued, Revision};

#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Rng {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    pub fn below(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            0
        } else {
            self.next_u64() % bound
        }
    }

    pub fn per_mille(&mut self, chance: u32) -> bool {
        self.below(1000) < u64::from(chance)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    pub late: u32,
    pub lost: u32,
    pub max_lag: u64,
    pub max_tick_ms: u64,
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
    Lost {
        step: u64,
        effect: EffectId,
    },
    Digest {
        step: u64,
        digest: u64,
    },
}

pub type Choose<C> = Box<dyn Fn(&mut Rng, &C, Revision) -> <C as Controller>::Input>;
pub type Answer<C> =
    Box<dyn Fn(&Issued<<C as Controller>::Effect>) -> Option<<C as Controller>::Input>>;
type Held<C> = Box<dyn Fn(&<C as Controller>::Effect) -> bool>;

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
    held: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Injection {
    Lose,
    Delay(u64),
}

pub struct Sim<C: Controller> {
    seed: u64,
    rng: Rng,
    faults: Faults,
    world: World<C>,
    controller: C,
    seen: Vec<Revision>,
    step: u64,
    now_ms: u64,
    pending: Vec<Delivery<C::Input>>,
    hold: Option<Held<C>>,
    injections: Vec<Injection>,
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
            seed,
            rng: Rng::seeded(seed),
            faults,
            world,
            controller,
            seen: vec![revision; clients.max(1)],
            step: 0,
            now_ms: 0,
            pending: Vec::new(),
            hold: None,
            injections: Vec::new(),
            journal: Vec::new(),
        }
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    pub fn controller(&self) -> &C {
        &self.controller
    }

    pub fn journal(&self) -> &[Entry] {
        &self.journal
    }

    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    pub fn hold(&mut self, held: impl Fn(&C::Effect) -> bool + 'static) {
        self.hold = Some(Box::new(held));
    }

    pub fn release(&mut self) {
        self.hold = None;
        for delivery in &mut self.pending {
            delivery.held = false;
        }
    }

    pub fn lose_next_answer(&mut self) {
        self.injections.push(Injection::Lose);
    }

    pub fn delay_next_answer(&mut self, steps: u64) {
        self.injections.push(Injection::Delay(steps));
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

    pub fn seen(&self, client: ClientId) -> Revision {
        self.seen[client.0]
    }

    fn advance(&mut self) {
        self.step += 1;
        self.now_ms += self.rng.below(self.faults.max_tick_ms + 1);
    }

    fn tick(&mut self) {
        self.advance();
        self.deliver_due();
        let client = ClientId(self.rng.below(self.seen.len() as u64) as usize);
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
            .partition(|delivery| delivery.due <= step && !delivery.held);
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
            self.schedule(issued, input);
        }
    }

    fn schedule(&mut self, issued: &Issued<C::Effect>, input: C::Input) {
        let effect = issued.id;
        let injected = (!self.injections.is_empty()).then(|| self.injections.remove(0));
        let lost = match injected {
            Some(Injection::Lose) => true,
            Some(Injection::Delay(_)) => false,
            None => self.rng.per_mille(self.faults.lost),
        };
        if lost {
            self.journal.push(Entry::Lost {
                step: self.step,
                effect,
            });
            return;
        }
        let lag = match injected {
            Some(Injection::Delay(steps)) => steps,
            _ if self.rng.per_mille(self.faults.late) => {
                1 + self.rng.below(self.faults.max_lag + 1)
            }
            _ => 0,
        };
        let due = self.step + 1 + lag;
        if lag > 0 {
            self.journal.push(Entry::Late {
                step: self.step,
                effect,
                due,
            });
        }
        let held = self.hold.as_ref().is_some_and(|held| held(&issued.effect));
        self.pending.push(Delivery {
            due,
            effect,
            input,
            held,
        });
    }
}

#[cfg(test)]
mod tests;
