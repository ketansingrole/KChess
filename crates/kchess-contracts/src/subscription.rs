use std::sync::atomic::{AtomicU64, Ordering};

use crate::types::Revised;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Subscription(u64);

pub const MOST_HELD: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Follow<T> {
    Unsubscribed,
    Waiting {
        subscription: Subscription,
        held: Vec<Revised<T>>,
        overflowed: bool,
    },
    Live(Revised<T>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Followed {
    Changed,
    Unchanged,
    Resync,
}

impl<T: Clone> Follow<T> {
    pub fn new() -> Follow<T> {
        Follow::Unsubscribed
    }

    pub fn subscribing(&mut self) -> Subscription {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let subscription = Subscription(NEXT.fetch_add(1, Ordering::Relaxed));
        *self = Follow::Waiting {
            subscription,
            held: Vec::new(),
            overflowed: false,
        };
        subscription
    }

    pub fn waiting_for(&self, attempt: Subscription) -> bool {
        matches!(self, Follow::Waiting { subscription, .. } if *subscription == attempt)
    }

    pub fn reset(&mut self) {
        *self = Follow::Unsubscribed;
    }

    pub fn latest(&self) -> Option<&Revised<T>> {
        match self {
            Follow::Live(current) => Some(current),
            _ => None,
        }
    }

    pub fn value(&self) -> Option<&T> {
        self.latest().map(|current| &current.value)
    }

    pub fn revision(&self) -> Option<u64> {
        self.latest().map(|current| current.revision)
    }

    pub fn snapshot(&mut self, attempt: Subscription, snapshot: Revised<T>) -> Followed {
        if !self.waiting_for(attempt) {
            return Followed::Unchanged;
        }
        let Follow::Waiting {
            held, overflowed, ..
        } = self
        else {
            return Followed::Unchanged;
        };
        if *overflowed {
            self.reset();
            return Followed::Resync;
        }
        let mut current = snapshot;
        for revised in std::mem::take(held) {
            if revised.revision > current.revision {
                current = revised;
            }
        }
        *self = Follow::Live(current);
        Followed::Changed
    }

    pub fn revised(&mut self, revised: Revised<T>) -> Followed {
        match self {
            Follow::Unsubscribed => Followed::Unchanged,
            Follow::Waiting {
                held, overflowed, ..
            } => {
                if held.len() >= MOST_HELD {
                    *overflowed = true;
                    held.clear();
                } else if !*overflowed {
                    held.push(revised);
                }
                Followed::Unchanged
            }
            Follow::Live(current) if revised.revision <= current.revision => Followed::Unchanged,
            Follow::Live(current) => {
                *current = revised;
                Followed::Changed
            }
        }
    }
}

impl<T: Clone> Default for Follow<T> {
    fn default() -> Follow<T> {
        Follow::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(revision: u64, value: &'static str) -> Revised<&'static str> {
        Revised { revision, value }
    }

    #[test]
    fn a_change_during_registration_is_seen_exactly_once() {
        for snapshot_saw_it in [false, true] {
            let mut follow = Follow::new();
            let attempt = follow.subscribing();
            assert_eq!(follow.revised(at(4, "offline")), Followed::Unchanged);
            let snapshot = if snapshot_saw_it {
                at(4, "offline")
            } else {
                at(3, "online")
            };
            assert_eq!(follow.snapshot(attempt, snapshot), Followed::Changed);
            assert_eq!(follow.value(), Some(&"offline"));
            assert_eq!(follow.revision(), Some(4));
            assert_eq!(follow.revised(at(4, "offline")), Followed::Unchanged);
        }
    }

    #[test]
    fn an_older_answer_never_overwrites_a_newer_event() {
        let mut follow = Follow::new();
        let attempt = follow.subscribing();
        follow.revised(at(7, "offline"));
        follow.revised(at(8, "online"));
        follow.snapshot(attempt, at(6, "offline"));
        assert_eq!(follow.value(), Some(&"online"));
        assert_eq!(follow.revised(at(5, "offline")), Followed::Unchanged);
        assert_eq!(follow.value(), Some(&"online"));
    }

    #[test]
    fn events_from_before_a_reset_are_ignored_until_a_new_subscription() {
        let mut follow = Follow::new();
        let attempt = follow.subscribing();
        follow.snapshot(attempt, at(9, "online"));
        follow.reset();
        assert_eq!(follow.revised(at(10, "offline")), Followed::Unchanged);
        assert_eq!(follow.value(), None);
        let attempt = follow.subscribing();
        follow.snapshot(attempt, at(0, "online"));
        assert_eq!(follow.revised(at(1, "offline")), Followed::Changed);
        assert_eq!(follow.value(), Some(&"offline"));
    }

    #[test]
    fn too_many_held_events_ask_for_one_fresh_snapshot() {
        let mut follow = Follow::new();
        let attempt = follow.subscribing();
        for revision in 0..=MOST_HELD as u64 {
            follow.revised(at(revision, "busy"));
        }
        assert_eq!(follow.snapshot(attempt, at(1, "busy")), Followed::Resync);
        assert_eq!(follow, Follow::Unsubscribed);
        let attempt = follow.subscribing();
        assert_eq!(
            follow.snapshot(attempt, at(200, "settled")),
            Followed::Changed
        );
        assert_eq!(follow.value(), Some(&"settled"));
    }

    #[test]
    fn an_answer_with_no_subscription_waiting_changes_nothing() {
        let mut follow: Follow<&str> = Follow::new();
        let attempt = follow.subscribing();
        follow.reset();
        assert_eq!(
            follow.snapshot(attempt, at(1, "online")),
            Followed::Unchanged
        );
        let attempt = follow.subscribing();
        follow.snapshot(attempt, at(1, "online"));
        assert_eq!(
            follow.snapshot(attempt, at(2, "offline")),
            Followed::Unchanged
        );
        assert_eq!(follow.value(), Some(&"online"));
    }

    #[test]
    fn an_old_snapshot_cannot_finish_a_new_registration() {
        for old_first in [true, false] {
            let mut follow = Follow::new();
            let old = follow.subscribing();
            follow.reset();
            let new = follow.subscribing();
            if old_first {
                assert_eq!(follow.snapshot(old, at(90, "old")), Followed::Unchanged);
                assert!(follow.waiting_for(new));
            }
            assert_eq!(follow.snapshot(new, at(1, "new")), Followed::Changed);
            assert_eq!(follow.snapshot(old, at(90, "old")), Followed::Unchanged);
            assert_eq!(follow.revised(at(3, "current")), Followed::Changed);
            assert_eq!(follow.value(), Some(&"current"));
        }
    }
}
