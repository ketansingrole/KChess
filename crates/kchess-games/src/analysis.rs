use kchess_contracts::CoreError;
use kchess_contracts::said::Said;
use kchess_contracts::types::{
    AnalysisRequestFields, AnalysisUpdate, CloudEval, EngineLine, EngineStatus, LichessEngineChoice,
};
use kchess_domain::records::context::analysis_context;
use kchess_domain::rules::lines_possible;
use kchess_domain::variant::Variant;

use crate::evaluations::Evaluations;

#[derive(Clone, Debug, PartialEq)]
pub struct Subject {
    pub root_fen: String,
    pub moves: Vec<String>,
    pub fen: String,
    pub threat_fen: Option<String>,
    pub variant: Option<Variant>,
}

impl Subject {
    pub fn searched_fen(&self) -> &str {
        self.threat_fen.as_deref().unwrap_or(&self.fen)
    }

    pub fn context(&self) -> String {
        match &self.threat_fen {
            Some(fen) => analysis_context::<&str>(fen, &[]),
            None => self.played_context(),
        }
    }

    pub fn played_context(&self) -> String {
        analysis_context(&self.root_fen, &self.moves)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub engine_on: bool,
    pub lines: usize,
    pub infinite: bool,
    pub allowed: bool,
    pub beside: bool,
    pub over: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    Search(Box<AnalysisRequestFields>),
    Settled,
    Rest { release_engine: bool },
}

pub struct AnalysisEngine {
    ready: Option<bool>,
    identity: Option<String>,
    remote: Option<LichessEngineChoice>,
    evaluations: Evaluations,
    second: String,
    second_evaluations: Evaluations,
}

impl AnalysisEngine {
    pub fn new(evaluations_kept: usize) -> AnalysisEngine {
        AnalysisEngine {
            ready: None,
            identity: None,
            remote: None,
            evaluations: Evaluations::new(evaluations_kept),
            second: String::new(),
            second_evaluations: Evaluations::new(evaluations_kept),
        }
    }

    pub fn local_ready(&self) -> Option<bool> {
        self.ready
    }

    pub fn remote(&self) -> Option<&LichessEngineChoice> {
        self.remote.as_ref()
    }

    pub fn ready(&self) -> bool {
        self.ready == Some(true) || self.remote.is_some()
    }

    pub fn status(&mut self, status: Option<EngineStatus>) {
        self.ready = Some(status.as_ref().is_some_and(|status| status.ready));
        let identity = status.and_then(|status| status.identity);
        if identity != self.identity {
            self.identity = identity;
            self.evaluations.clear();
        }
    }

    pub fn choose_remote(&mut self, choice: Option<LichessEngineChoice>) -> bool {
        if choice == self.remote {
            return false;
        }
        self.remote = choice;
        self.evaluations.clear();
        true
    }

    pub fn choose_second(&mut self, path: &str) {
        if self.second != path {
            self.second = path.to_string();
            self.second_evaluations.clear();
        }
    }

    fn current(&self) -> Option<String> {
        match &self.remote {
            Some(choice) => Some(format!("lichess:{}", choice.id)),
            None => self.identity.clone(),
        }
    }

    pub fn plan(&self, subject: &Subject, wanted: &Wanted) -> Plan {
        if !wanted.engine_on || !wanted.allowed || !self.ready() || wanted.over {
            return Plan::Rest {
                release_engine: !wanted.engine_on,
            };
        }
        let lines = wanted.lines.clamp(1, 5);
        let possible = lines_possible(
            subject.variant.unwrap_or_default(),
            subject.searched_fen(),
            lines,
        );
        let settled =
            self.evaluations
                .settled(&subject.context(), self.current().as_deref(), possible)
                && (!wanted.beside
                    || self
                        .second_evaluations
                        .finished(&subject.context(), possible));
        if settled && !wanted.infinite {
            return Plan::Settled;
        }
        let (root_fen, moves) = match &subject.threat_fen {
            Some(fen) => (fen.clone(), Vec::new()),
            None => (subject.root_fen.clone(), subject.moves.clone()),
        };
        Plan::Search(Box::new(AnalysisRequestFields {
            fen: subject.searched_fen().to_string(),
            lines: u32::try_from(lines).unwrap_or(1),
            infinite: Some(wanted.infinite),
            root_fen: Some(root_fen),
            moves: Some(moves),
            client_id: None,
            variant: subject.variant,
            lichess_engine: self.remote.clone(),
            beside: wanted.beside.then_some(true),
        }))
    }

    pub fn remember(&mut self, update: &AnalysisUpdate) {
        if update.beside {
            self.second_evaluations.remember(update);
        } else {
            self.evaluations.remember(update);
        }
    }

    pub fn forget(&mut self) {
        self.evaluations.clear();
        self.second_evaluations.clear();
    }

    pub fn kept(&self, context: &str) -> Option<&AnalysisUpdate> {
        self.evaluations.get(context)
    }

    pub fn shown<'a>(
        &'a self,
        live: Option<&'a AnalysisUpdate>,
        subject: &Subject,
    ) -> Option<&'a AnalysisUpdate> {
        shown_of(&self.evaluations, live, subject)
    }

    pub fn shown_beside<'a>(
        &'a self,
        live: Option<&'a AnalysisUpdate>,
        subject: &Subject,
    ) -> Option<&'a AnalysisUpdate> {
        shown_of(&self.second_evaluations, live, subject)
    }
}

fn shown_of<'a>(
    kept: &'a Evaluations,
    live: Option<&'a AnalysisUpdate>,
    subject: &Subject,
) -> Option<&'a AnalysisUpdate> {
    let context = subject.context();
    live.filter(|live| live.fen == subject.searched_fen() && live.context == context)
        .or_else(|| kept.get(&context))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CloudTurn(u64);

#[derive(Default)]
pub struct CloudLookup {
    turn: u64,
    fen: String,
    found: Option<CloudEval>,
    asking: bool,
    error: Option<CoreError>,
}

impl CloudLookup {
    pub fn begin(&mut self, fen: &str) -> CloudTurn {
        let found = self.found.take().filter(|found| found.fen == fen);
        *self = CloudLookup {
            turn: self.turn + 1,
            fen: fen.to_string(),
            found,
            asking: false,
            error: None,
        };
        CloudTurn(self.turn)
    }

    pub fn stop(&mut self) {
        *self = CloudLookup {
            turn: self.turn + 1,
            ..CloudLookup::default()
        };
    }

    pub fn asked(&mut self, turn: CloudTurn) -> bool {
        let current = turn.0 == self.turn;
        self.asking |= current;
        current
    }

    pub fn answered(
        &mut self,
        turn: CloudTurn,
        answer: Result<Option<CloudEval>, CoreError>,
    ) -> bool {
        if turn.0 != self.turn {
            return false;
        }
        self.asking = false;
        match answer {
            Ok(found) => self.found = found.filter(|found| found.fen == self.fen),
            Err(error) => self.error = Some(error),
        }
        true
    }

    pub fn asking(&self) -> bool {
        self.asking
    }

    pub fn error(&self) -> Option<&Said> {
        self.error.as_ref().map(|error| &error.said)
    }

    pub fn unanswered(&self) -> bool {
        self.error.as_ref().is_some_and(CoreError::is_unanswered)
    }

    pub fn of(&self, fen: &str) -> Option<&CloudEval> {
        self.found.as_ref().filter(|found| found.fen == fen)
    }

    pub fn lines(&self, fen: &str) -> Vec<EngineLine> {
        self.of(fen)
            .into_iter()
            .flat_map(|found| &found.lines)
            .map(|line| EngineLine {
                rank: line.rank,
                depth: line.depth as f64,
                cp: line.cp.map(|cp| cp as f64),
                mate: line.mate.map(|mate| mate as f64),
                pv: line.pv.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
