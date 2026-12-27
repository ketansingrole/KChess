use kchess_contracts::calls;
use kchess_contracts::types::{
    AnalysisReason, AnalysisRequest, AnalysisRequestFields, AnalysisUpdate, EngineLine,
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::*;
use kchess_contracts::{CoreError, Level};

use crate::core::AppCore;
use crate::game::tree::analysis_context;

static NEXT_CLIENT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn next_client() -> u64 {
    let now = crate::dates::now_millis().max(0) as u64;
    let _ = NEXT_CLIENT.compare_exchange(0, now, Ordering::Relaxed, Ordering::Relaxed);
    NEXT_CLIENT.fetch_add(1, Ordering::Relaxed) + 1
}

fn context_of(request: &AnalysisRequestFields) -> String {
    let root = request.root_fen.as_deref().unwrap_or(&request.fen);
    analysis_context(root, request.moves.as_deref().unwrap_or_default())
}

pub(crate) fn stop_analysis(
    client: Option<u64>,
    release: bool,
    source: &'static str,
    cx: &mut App,
) -> Task<()> {
    let Some(client) = client else {
        return Task::ready(());
    };
    let stop = cx.global::<AppCore>().request(calls::build(|| {
        Ok(calls::StopAnalysis {
            kill: release.then_some(true),
            client: Some(kchess_contracts::check::Bounded::new(client)?),
        })
    }));
    cx.background_executor().spawn(async move {
        if let Err(cause) = stop.await {
            crate::log::write(
                Level::Warn,
                source,
                &format!("stopping analysis failed: {}", cause.message),
            );
        }
    })
}

pub fn stop_engine(scope: &'static str, cx: &App) {
    let stop = cx.global::<AppCore>().request(calls::StopEngine {});
    cx.background_executor()
        .spawn(async move {
            if let Err(cause) = stop.await {
                crate::log::write(
                    Level::Warn,
                    scope,
                    &format!("Stopping the engine failed: {}", cause.message),
                );
            }
        })
        .detach();
}

pub(crate) fn start_error(cause: CoreError) -> Option<kchess_contracts::said::Said> {
    (!cause.aborted).then_some(cause.said)
}

#[derive(Default)]
pub struct Beside {
    pub update: Option<AnalysisUpdate>,
    pub error: Option<kchess_contracts::said::Said>,
    pub busy: bool,
}

impl Beside {
    fn receive(&mut self, update: &AnalysisUpdate) {
        self.error.clone_from(&update.error);
        self.update = self.error.is_none().then(|| update.clone());
        self.busy = !update.done;
    }
}

#[derive(Default)]
pub struct PositionEngine {
    wanted: Option<AnalysisRequestFields>,
    context: String,
    client_id: u64,
    started: Option<u64>,
    latest_id: u64,
    pub update: Option<AnalysisUpdate>,
    pub error: Option<kchess_contracts::said::Said>,
    pub busy: bool,
    pub beside: Beside,
    _start: Option<Task<()>>,
}

impl PositionEngine {
    pub fn search<V: 'static>(
        &mut self,
        request: Option<AnalysisRequestFields>,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        if request == self.wanted {
            return;
        }
        self.restart(request, engine, cx);
    }

    pub fn search_unless_running<V: 'static>(
        &mut self,
        request: Option<AnalysisRequestFields>,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        if self.running() && request == self.wanted {
            return;
        }
        self.restart(request, engine, cx);
    }

    fn running(&self) -> bool {
        self.wanted.is_some() && (self.busy || (self.beside.busy && self.completed()))
    }

    fn completed(&self) -> bool {
        self.update
            .as_ref()
            .is_some_and(|update| update.reason == Some(AnalysisReason::Completed))
    }

    pub fn disown(&mut self) {
        self.wanted = None;
        self.update = None;
    }

    pub fn retry<V: 'static>(
        &mut self,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        self.restart(self.wanted.clone(), engine, cx);
    }

    fn restart<V: 'static>(
        &mut self,
        request: Option<AnalysisRequestFields>,
        engine: fn(&mut V) -> &mut PositionEngine,
        cx: &mut Context<V>,
    ) {
        let Some(mut request) = request else {
            self.stop(false, cx);
            return;
        };
        let id = self.forget(Some(&request));
        request.client_id = Some(id);
        self.started = Some(id);
        let core = cx.global::<AppCore>().clone();
        self._start = Some(cx.spawn(async move |this, cx| {
            let start = core.request(calls::build(|| {
                Ok(calls::StartAnalysis {
                    request: AnalysisRequest::new(request)?,
                })
            }));
            let Err(cause) = start.await else {
                return;
            };
            this.update(cx, |owner, cx| {
                let engine = engine(owner);
                if engine.client_id != id {
                    return;
                }
                engine.busy = false;
                engine.beside.busy = false;
                cx.notify();
                let Some(error) = start_error(cause) else {
                    return;
                };
                crate::log::write(
                    Level::Warn,
                    "position-engine",
                    &format!("starting analysis failed: {error}"),
                );
                engine.error = Some(error);
            })
            .ok();
        }));
    }

    pub fn stop<V: 'static>(&mut self, release: bool, cx: &mut Context<V>) {
        self.forget(None);
        self._start = None;
        stop_analysis(self.started, release, "position-engine", cx).detach();
    }

    fn forget(&mut self, request: Option<&AnalysisRequestFields>) -> u64 {
        let id = next_client();
        self.client_id = id;
        self.latest_id = 0;
        self.context = request.map(context_of).unwrap_or_default();
        self.wanted = request.cloned();
        self.update = None;
        self.error = None;
        self.busy = request.is_some();
        self.beside = Beside {
            busy: request.is_some_and(|request| request.beside == Some(true)),
            ..Beside::default()
        };
        id
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn started(&self) -> Option<u64> {
        self.started
    }

    pub fn receive(&mut self, update: &AnalysisUpdate) -> bool {
        let Some(wanted) = &self.wanted else {
            return false;
        };
        if update.client_id != i64::try_from(self.client_id).ok()
            || wanted.fen != update.fen
            || update.context != self.context
            || update.id < self.latest_id
        {
            return false;
        }
        self.latest_id = update.id;
        if update.beside {
            self.beside.receive(update);
            return true;
        }
        self.error.clone_from(&update.error);
        self.update = self.error.is_none().then(|| update.clone());
        self.busy = !update.done;
        true
    }

    pub fn searching(&self) -> bool {
        self.busy && self.error.is_none()
    }

    pub fn best(&self) -> Option<&EngineLine> {
        self.update.as_ref()?.lines.first()
    }

    pub fn lines(&self) -> &[EngineLine] {
        self.update
            .as_ref()
            .map_or(&[], |update| update.lines.as_slice())
    }
}

const LOOK_START: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct EngineLook {
    ends: Option<Task<()>>,
    reported: bool,
    long: Duration,
}

impl EngineLook {
    pub fn start<V: 'static>(
        &mut self,
        long: Duration,
        done: fn(&mut V, &mut Context<V>),
        cx: &mut Context<V>,
    ) {
        self.long = long;
        self.reported = false;
        self.ends = Some(kchess_ui_app::timer::after(LOOK_START, cx, done));
    }

    pub fn reported<V: 'static>(&mut self, done: fn(&mut V, &mut Context<V>), cx: &mut Context<V>) {
        if self.ends.is_some() && !self.reported {
            self.reported = true;
            self.ends = Some(kchess_ui_app::timer::after(self.long, cx, done));
        }
    }

    pub fn clear(&mut self) {
        self.ends = None;
        self.reported = false;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn running(&self) -> bool {
        self.ends.is_some()
    }
}

#[cfg(test)]
mod tests {
    use kchess_contracts::types::{AnalysisReason, AnalysisRequestFields, AnalysisUpdate};

    use gpui_kit::AppContext as _;
    use kchess_contracts::calls;

    use super::{PositionEngine, context_of};
    use crate::testing::Started;

    #[derive(Default)]
    struct Searching {
        engine: PositionEngine,
    }

    fn engine_of(page: &mut Searching) -> &mut PositionEngine {
        &mut page.engine
    }

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    const AFTER_E4: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

    fn request(fen: &str, moves: &[&str]) -> AnalysisRequestFields {
        AnalysisRequestFields {
            fen: fen.into(),
            lines: 1,
            infinite: Some(true),
            root_fen: Some(START.into()),
            moves: Some(moves.iter().map(|uci| (*uci).to_string()).collect()),
            client_id: None,
            variant: None,
            lichess_engine: None,
            beside: None,
        }
    }

    fn update(
        engine: &PositionEngine,
        client: u64,
        wanted: &AnalysisRequestFields,
        id: u64,
        done: bool,
    ) -> AnalysisUpdate {
        AnalysisUpdate {
            id,
            fen: wanted.fen.clone(),
            depth: 10.0,
            nps: None,
            lines: Vec::new(),
            done,
            context: engine.context.clone(),
            client_id: i64::try_from(client).ok(),
            reason: None,
            engine: "Stockfish".into(),
            error: None,
            beside: false,
        }
    }

    #[test]
    fn a_late_result_for_the_position_left_is_not_shown_on_the_new_one() {
        let mut engine = PositionEngine::default();
        let first = request(START, &[]);
        let was = engine.forget(Some(&first));
        let late = update(&engine, was, &first, 1, false);
        let second = request(AFTER_E4, &["e2e4"]);
        let now = engine.forget(Some(&second));
        assert!(!engine.receive(&late));
        assert!(engine.update.is_none());
        assert!(engine.receive(&update(&engine, now, &second, 1, false)));
    }

    #[test]
    fn the_same_position_reached_by_another_line_is_another_search() {
        let through_e4 = request(AFTER_E4, &["e2e4"]);
        let set_up = AnalysisRequestFields {
            root_fen: Some(AFTER_E4.into()),
            moves: Some(Vec::new()),
            ..through_e4.clone()
        };
        assert_ne!(context_of(&through_e4), context_of(&set_up));
        let mut engine = PositionEngine::default();
        let client = engine.forget(Some(&through_e4));
        let other_line = AnalysisUpdate {
            context: context_of(&set_up),
            ..update(&engine, client, &through_e4, 1, false)
        };
        assert!(!engine.receive(&other_line));
    }

    #[test]
    fn the_second_engines_report_never_replaces_the_firsts() {
        let mut engine = PositionEngine::default();
        let wanted = AnalysisRequestFields {
            beside: Some(true),
            ..request(START, &[])
        };
        let client = engine.forget(Some(&wanted));
        assert!(engine.beside.busy);
        let first = update(&engine, client, &wanted, 1, false);
        let second = AnalysisUpdate {
            engine: "lc0".into(),
            beside: true,
            done: true,
            ..first.clone()
        };
        assert!(engine.receive(&first));
        assert!(engine.receive(&second));
        assert_eq!(engine.update, Some(first));
        assert_eq!(engine.beside.update, Some(second));
        assert!(engine.busy && !engine.beside.busy);
        engine.forget(None);
        assert_eq!(engine.beside.update, None);
    }

    #[test]
    fn an_older_update_of_the_same_search_does_not_replace_a_newer_one() {
        let mut engine = PositionEngine::default();
        let wanted = request(START, &[]);
        let client = engine.forget(Some(&wanted));
        assert!(engine.receive(&update(&engine, client, &wanted, 2, true)));
        assert!(!engine.receive(&update(&engine, client, &wanted, 1, false)));
        assert!(!engine.busy);
    }

    #[gpui_kit::test]
    fn a_retry_starts_the_wanted_search_again_once(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script) = Started::scripted(cx);
        script
            .answer::<calls::StartAnalysis>(1)
            .answer::<calls::StopAnalysis>(());
        let page = app.with_window(|_, cx| cx.new(|_| Searching::default()));
        let wanted = request(START, &[]);
        let search = wanted.clone();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.engine.search(Some(search), engine_of, cx)
            })
        });
        app.cx().run_until_parked();
        let again = wanted.clone();
        app.with_window(|_, cx| {
            page.update(cx, |page, cx| {
                page.engine.search(Some(again), engine_of, cx)
            })
        });
        app.cx().run_until_parked();
        assert_eq!(script.count::<calls::StartAnalysis>(), 1);
        app.with_window(|_, cx| page.update(cx, |page, cx| page.engine.retry(engine_of, cx)));
        app.cx().run_until_parked();
        assert_eq!(script.count::<calls::StartAnalysis>(), 2);
    }

    #[test]
    fn a_search_runs_until_the_first_engine_ends_badly_or_both_have_answered() {
        let wanted = AnalysisRequestFields {
            beside: Some(true),
            ..request(START, &[])
        };
        let after = |first: Option<AnalysisReason>, second: Option<AnalysisReason>| {
            let mut engine = PositionEngine::default();
            assert!(!engine.running());
            let client = engine.forget(Some(&wanted));
            assert!(engine.running(), "before its first report");
            for (beside, reason) in [(false, first), (true, second)] {
                let report = AnalysisUpdate {
                    beside,
                    reason,
                    done: reason.is_some(),
                    error: (reason == Some(AnalysisReason::Failed))
                        .then(|| kchess_contracts::said::Said::data("It stopped")),
                    ..update(&engine, client, &wanted, 1, false)
                };
                assert!(engine.receive(&report));
            }
            engine.running()
        };
        let [completed, interrupted, failed] = [
            AnalysisReason::Completed,
            AnalysisReason::Interrupted,
            AnalysisReason::Failed,
        ]
        .map(Some);
        assert!(after(None, None));
        assert!(after(None, failed));
        assert!(after(completed, None));
        assert!(!after(completed, completed));
        assert!(!after(interrupted, None));
        assert!(!after(failed, None));
    }
}
