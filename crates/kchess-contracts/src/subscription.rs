use crate::types::Revised;

pub const MOST_HELD: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub enum Follow<T> {
    Unsubscribed,
    Waiting {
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

    pub fn subscribing(&mut self) {
        *self = Follow::Waiting {
            held: Vec::new(),
            overflowed: false,
        };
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

    pub fn snapshot(&mut self, snapshot: Revised<T>) -> Followed {
        let Follow::Waiting { held, overflowed } = self else {
            return Followed::Unchanged;
        };
        if *overflowed {
            self.subscribing();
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
            Follow::Waiting { held, overflowed } => {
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
            follow.subscribing();
            assert_eq!(follow.revised(at(4, "offline")), Followed::Unchanged);
            let snapshot = if snapshot_saw_it {
                at(4, "offline")
            } else {
                at(3, "online")
            };
            assert_eq!(follow.snapshot(snapshot), Followed::Changed);
            assert_eq!(follow.value(), Some(&"offline"));
            assert_eq!(follow.revision(), Some(4));
            assert_eq!(follow.revised(at(4, "offline")), Followed::Unchanged);
        }
    }

    #[test]
    fn an_older_answer_never_overwrites_a_newer_event() {
        let mut follow = Follow::new();
        follow.subscribing();
        follow.revised(at(7, "offline"));
        follow.revised(at(8, "online"));
        follow.snapshot(at(6, "offline"));
        assert_eq!(follow.value(), Some(&"online"));
        assert_eq!(follow.revised(at(5, "offline")), Followed::Unchanged);
        assert_eq!(follow.value(), Some(&"online"));
    }

    #[test]
    fn events_from_before_a_reset_are_ignored_until_a_new_subscription() {
        let mut follow = Follow::new();
        follow.subscribing();
        follow.snapshot(at(9, "online"));
        follow.reset();
        assert_eq!(follow.revised(at(10, "offline")), Followed::Unchanged);
        assert_eq!(follow.value(), None);
        follow.subscribing();
        follow.snapshot(at(0, "online"));
        assert_eq!(follow.revised(at(1, "offline")), Followed::Changed);
        assert_eq!(follow.value(), Some(&"offline"));
    }

    #[test]
    fn too_many_held_events_ask_for_one_fresh_snapshot() {
        let mut follow = Follow::new();
        follow.subscribing();
        for revision in 0..=MOST_HELD as u64 {
            follow.revised(at(revision, "busy"));
        }
        assert_eq!(follow.snapshot(at(1, "busy")), Followed::Resync);
        assert!(
            matches!(follow, Follow::Waiting { ref held, overflowed: false } if held.is_empty())
        );
        assert_eq!(follow.snapshot(at(200, "settled")), Followed::Changed);
        assert_eq!(follow.value(), Some(&"settled"));
    }

    #[test]
    fn an_answer_with_no_subscription_waiting_changes_nothing() {
        let mut follow: Follow<&str> = Follow::new();
        assert_eq!(follow.snapshot(at(1, "online")), Followed::Unchanged);
        follow.subscribing();
        follow.snapshot(at(1, "online"));
        assert_eq!(follow.snapshot(at(2, "offline")), Followed::Unchanged);
        assert_eq!(follow.value(), Some(&"online"));
    }
}
