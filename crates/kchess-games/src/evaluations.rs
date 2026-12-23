use std::collections::{HashMap, VecDeque};

use kchess_contracts::types::{AnalysisReason, AnalysisUpdate};

pub(crate) struct Evaluations {
    by_context: HashMap<String, AnalysisUpdate>,
    oldest_first: VecDeque<String>,
    capacity: usize,
}

impl Evaluations {
    pub(crate) fn new(capacity: usize) -> Evaluations {
        Evaluations {
            by_context: HashMap::new(),
            oldest_first: VecDeque::new(),
            capacity,
        }
    }

    pub(crate) fn get(&self, context: &str) -> Option<&AnalysisUpdate> {
        self.by_context.get(context)
    }

    pub(crate) fn clear(&mut self) {
        self.by_context.clear();
        self.oldest_first.clear();
    }

    pub(crate) fn remember(&mut self, update: &AnalysisUpdate) {
        let key = update.context.clone();
        let lines = update.lines.len();
        if lines == 0 || update.error.is_some() || update.reason == Some(AnalysisReason::Failed) {
            return;
        }
        if let Some(known) = self.by_context.get(&key) {
            let completed = Some(AnalysisReason::Completed);
            if known.reason == completed
                && update.reason != completed
                && known.engine == update.engine
            {
                return;
            }
            if known.depth > update.depth && known.lines.len() >= lines {
                return;
            }
        }
        self.oldest_first.retain(|entry| *entry != key);
        self.oldest_first.push_back(key.clone());
        self.by_context.insert(key, update.clone());
        while self.oldest_first.len() > self.capacity {
            if let Some(oldest) = self.oldest_first.pop_front() {
                self.by_context.remove(&oldest);
            }
        }
    }

    pub(crate) fn finished(&self, context: &str, lines: usize) -> bool {
        self.get(context).is_some_and(|known| {
            known.reason == Some(AnalysisReason::Completed) && known.lines.len() >= lines
        })
    }

    pub(crate) fn settled(&self, context: &str, engine: Option<&str>, lines: usize) -> bool {
        self.finished(context, lines)
            && self
                .get(context)
                .is_some_and(|known| Some(known.engine.as_str()) == engine)
    }
}
