use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(u64);

impl SessionId {
    pub fn new(raw: u64) -> SessionId {
        SessionId(raw)
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "session {}", self.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Revision(u64);

impl Revision {
    pub const FIRST: Revision = Revision(0);

    pub fn next(self) -> Revision {
        Revision(self.0.saturating_add(1))
    }
}

impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "revision {}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EffectId {
    pub session: SessionId,
    pub revision: Revision,
    pub index: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Issued<E> {
    pub id: EffectId,
    pub effect: E,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict<R> {
    Applied,
    Unchanged,
    Refused(R),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome<E, R> {
    pub revision: Revision,
    pub verdict: Verdict<R>,
    pub effects: Vec<Issued<E>>,
}

impl<E, R> Outcome<E, R> {
    pub fn issued(
        session: SessionId,
        revision: Revision,
        verdict: Verdict<R>,
        effects: Vec<E>,
    ) -> Outcome<E, R> {
        let effects = (0u32..)
            .zip(effects)
            .map(|(index, effect)| Issued {
                id: EffectId {
                    session,
                    revision,
                    index,
                },
                effect,
            })
            .collect();
        Outcome {
            revision,
            verdict,
            effects,
        }
    }

    pub fn applied(&self) -> bool {
        matches!(self.verdict, Verdict::Applied)
    }
}

pub trait Controller {
    type Input;
    type Context;
    type Effect;
    type Refusal;

    fn session(&self) -> SessionId;

    fn revision(&self) -> Revision;

    fn step(
        &mut self,
        input: Self::Input,
        context: &Self::Context,
    ) -> Outcome<Self::Effect, Self::Refusal>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_are_numbered_in_order_within_their_session_and_revision() {
        let session = SessionId::new(4);
        let revision = Revision::FIRST.next();
        let outcome: Outcome<&str, ()> =
            Outcome::issued(session, revision, Verdict::Applied, vec!["save", "sound"]);
        let ids: Vec<_> = outcome.effects.iter().map(|issued| issued.id).collect();
        assert_eq!(
            ids,
            [0, 1].map(|index| EffectId {
                session,
                revision,
                index
            })
        );
        assert!(outcome.applied());
        let other = Outcome::<&str, ()>::issued(
            SessionId::new(5),
            revision,
            Verdict::Applied,
            vec!["save"],
        );
        assert_ne!(other.effects[0].id, outcome.effects[0].id);
    }

    #[test]
    fn revisions_only_move_forward() {
        assert!(Revision::FIRST < Revision::FIRST.next());
        assert_eq!(Revision(u64::MAX).next(), Revision(u64::MAX));
    }
}
