use gpui_kit::*;
use kchess_contracts::types::{
    Job, JobDetail, JobId, JobKind, ProfileArea, TablebasePhase, TablebaseProgress,
};
use kchess_contracts::voice::{Phase, Progress};

use crate::core::{AppCore, ClientEvent, CoreEvent};
use crate::widgets::format_bytes;
use kchess_ui::text;

pub struct Downloads {
    tablebases: Option<TablebaseProgress>,
    speech: Option<Progress>,
    stockfish: bool,
    human_model: bool,
    running: Running,
    _jobs: Option<Subscription>,
    _heard: Subscription,
    _speech_changed: Subscription,
}

#[derive(Clone)]
pub struct DownloadsHandle(pub Entity<Downloads>);

impl Global for DownloadsHandle {}

pub fn handle(cx: &mut App) -> Entity<Downloads> {
    if let Some(handle) = cx.try_global::<DownloadsHandle>() {
        return handle.0.clone();
    }
    let events = cx.global::<AppCore>().events.clone();
    let downloads = cx.new(|cx: &mut Context<Downloads>| Downloads {
        tablebases: None,
        speech: None,
        stockfish: false,
        human_model: false,
        running: Running::default(),
        _jobs: follow_jobs(cx),
        _speech_changed: speech_changed(cx),
        _heard: cx.subscribe(&events, |this, _, event: &ClientEvent, cx| {
            if let ClientEvent::Event(CoreEvent::VoiceModelProgress(progress)) = event {
                this.heard_speech(progress, cx)
            }
        }),
    });
    cx.set_global(DownloadsHandle(downloads.clone()));
    if let Some(jobs) = kchess_ui_app::jobs::jobs(cx) {
        downloads.update(cx, |downloads, cx| downloads.read_jobs(jobs, cx));
    }
    downloads
}

impl Downloads {
    pub fn tablebases(&self) -> Option<&TablebaseProgress> {
        self.tablebases.as_ref()
    }

    pub fn tablebases_started(&mut self, received: u64, total: u64, cx: &mut Context<Self>) {
        self.tablebases = Some(TablebaseProgress {
            phase: TablebasePhase::Downloading,
            received,
            total,
            message: None,
        });
        cx.notify();
    }

    pub fn tablebases_ended(&mut self, cx: &mut Context<Self>) {
        self.tablebases = None;
        cx.notify();
    }

    pub fn tablebases_line(&self) -> Option<(Option<f32>, String)> {
        let progress = self.tablebases.as_ref()?;
        Some(line(progress.received, progress.total))
    }

    pub fn speech(&self) -> Option<&Progress> {
        self.speech.as_ref()
    }

    fn heard_speech(&mut self, progress: &Progress, cx: &mut Context<Self>) {
        self.speech = Some(progress.clone());
        cx.notify();
    }

    pub fn speech_ended(&mut self, cx: &mut Context<Self>) {
        self.speech = None;
        cx.notify();
    }

    pub fn speech_line(&self) -> Option<(Option<f32>, String)> {
        self.speech.as_ref().map(speech_line)
    }

    pub fn human_model(&self) -> bool {
        self.human_model
    }

    pub fn stockfish(&self) -> bool {
        self.stockfish
    }

    pub fn stockfish_started(&mut self, cx: &mut Context<Self>) {
        self.stockfish = true;
        cx.notify();
    }

    pub fn stockfish_ended(&mut self, cx: &mut Context<Self>) {
        self.stockfish = false;
        cx.notify();
    }
}

#[derive(Default)]
struct Running {
    tablebases: Option<JobId>,
    speech: Option<JobId>,
}

fn follow_jobs(cx: &mut Context<Downloads>) -> Option<Subscription> {
    let jobs = kchess_ui_app::jobs::jobs(cx)?;
    Some(cx.observe(&jobs, Downloads::read_jobs))
}

impl Downloads {
    fn read_jobs(&mut self, jobs: Entity<kchess_ui_app::jobs::Jobs>, cx: &mut Context<Self>) {
        let running = jobs.read(cx).running().cloned().collect::<Vec<_>>();
        self.jobs_changed(&running, cx);
    }

    fn jobs_changed(&mut self, running: &[Job], cx: &mut Context<Self>) {
        let running = |kind| running.iter().find(|job| job.kind == kind);
        match running(JobKind::TablebaseDownload) {
            Some(job) => {
                self.running.tablebases = Some(job.id);
                match &job.detail {
                    Some(JobDetail::Tablebases(progress)) if !progress.phase.is_terminal() => {
                        self.tablebases = Some(progress.clone());
                        cx.notify();
                    }
                    _ if self.tablebases.is_none() => {
                        self.tablebases_started(job.done, job.total.unwrap_or(0), cx);
                    }
                    _ => {}
                }
            }
            None => {
                if self.running.tablebases.take().is_some() {
                    self.tablebases_ended(cx);
                }
            }
        }
        let human_model = running(JobKind::HumanModelDownload).is_some();
        if std::mem::replace(&mut self.human_model, human_model) != human_model {
            cx.notify();
        }
        match running(JobKind::VoiceModel) {
            Some(job) => {
                self.running.speech = Some(job.id);
                if let Some(JobDetail::VoiceModel(progress)) = &job.detail {
                    self.heard_speech(progress, cx);
                }
            }
            None => {
                if self.running.speech.take().is_some() {
                    self.speech_ended(cx);
                }
            }
        }
    }
}

fn speech_changed(cx: &mut Context<Downloads>) -> Subscription {
    let downloads = cx.entity().downgrade();
    crate::core::profile_changes(cx, &[ProfileArea::VoiceModel], move |cx| {
        downloads
            .update(cx, |downloads, cx| downloads.speech_ended(cx))
            .ok();
    })
}

pub fn line(received: u64, total: u64) -> (Option<f32>, String) {
    let share = (total > 0).then(|| (received as f64 / total as f64).min(1.) as f32);
    (
        share,
        text::settings::downloading_of(format_bytes(received as f64), format_bytes(total as f64)),
    )
}

pub fn speech_line(progress: &Progress) -> (Option<f32>, String) {
    match progress.phase {
        Phase::Checking => (None, text::settings::CHECKING_THE_SPEECH_MODEL.to_string()),
        Phase::Preparing => (
            None,
            text::settings::PREPARING_OFFLINE_SPEECH_RECOGNITION.to_string(),
        ),
        Phase::Downloading => {
            let total = progress.total.filter(|total| *total > 0);
            (
                total.map(|total| (progress.received as f64 / total as f64).min(1.) as f32),
                match total {
                    Some(total) => text::settings::downloading_of(
                        format_bytes(progress.received as f64),
                        format_bytes(total as f64),
                    ),
                    None => text::settings::downloading(format_bytes(progress.received as f64)),
                },
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use kchess_contracts::CoreEvent;
    use kchess_contracts::calls;
    use kchess_contracts::types::{
        Job, JobDetail, JobId, JobKind, JobOwner, JobPhase, Revised, TablebasePhase,
        TablebaseProgress,
    };
    use kchess_contracts::voice::{Phase, Progress};
    use kchess_ui_app::scripted::Script;

    use super::handle;

    fn job(kind: JobKind, phase: JobPhase, done: u64, total: Option<u64>) -> Job {
        Job {
            id: JobId(7),
            kind,
            owner: JobOwner::Profile,
            phase,
            cancellable: true,
            done,
            total,
            detail: None,
        }
    }

    fn started(cx: &mut TestAppContext, jobs: Vec<Job>) -> Script {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            kchess_ui_app::scripted::start(cx)
        });
        script.answer::<calls::WatchJobs>(Revised {
            revision: 1,
            value: jobs,
        });
        cx.update(|cx| {
            kchess_ui_app::jobs::init(cx);
            handle(cx);
        });
        cx.run_until_parked();
        script
    }

    fn revised(cx: &mut TestAppContext, script: &Script, revision: u64, jobs: Vec<Job>) {
        cx.update(|cx| {
            script.emit(
                cx,
                CoreEvent::JobsRevised(Revised {
                    revision,
                    value: jobs,
                }),
            )
        });
        cx.run_until_parked();
    }

    fn tablebases(cx: &mut TestAppContext) -> Option<Option<f32>> {
        cx.update(|cx| {
            handle(cx)
                .read(cx)
                .tablebases_line()
                .map(|(share, _)| share)
        })
    }

    #[gpui_kit::test]
    fn a_window_opened_during_a_download_shows_it_at_once(cx: &mut TestAppContext) {
        let running = job(
            JobKind::TablebaseDownload,
            JobPhase::Running,
            250,
            Some(1000),
        );
        let script = started(cx, vec![running]);
        assert_eq!(tablebases(cx), Some(Some(0.25)));
        let ended = job(
            JobKind::TablebaseDownload,
            JobPhase::Finished,
            1000,
            Some(1000),
        );
        revised(cx, &script, 2, vec![ended]);
        assert_eq!(tablebases(cx), None);
    }

    #[gpui_kit::test]
    fn every_window_knows_while_the_human_play_model_downloads(cx: &mut TestAppContext) {
        let running = job(JobKind::HumanModelDownload, JobPhase::Running, 0, None);
        let script = started(cx, vec![running]);
        let downloading =
            |cx: &mut TestAppContext| cx.update(|cx| handle(cx).read(cx).human_model());
        assert!(downloading(cx));
        revised(cx, &script, 2, vec![]);
        assert!(!downloading(cx));
    }

    #[gpui_kit::test]
    fn a_download_that_ended_while_disconnected_is_not_shown_after_reconnecting(
        cx: &mut TestAppContext,
    ) {
        let running = job(
            JobKind::TablebaseDownload,
            JobPhase::Running,
            250,
            Some(1000),
        );
        let script = started(cx, vec![running]);
        let further = Job {
            detail: Some(JobDetail::Tablebases(TablebaseProgress {
                phase: TablebasePhase::Downloading,
                received: 500,
                total: 1000,
                message: None,
            })),
            ..job(
                JobKind::TablebaseDownload,
                JobPhase::Running,
                500,
                Some(1000),
            )
        };
        revised(cx, &script, 2, vec![further]);
        assert_eq!(tablebases(cx), Some(Some(0.5)));
        script.answer::<calls::WatchJobs>(Revised {
            revision: 5,
            value: vec![],
        });
        cx.update(|cx| {
            let events = cx.global::<kchess_ui_app::core::AppCore>().events.clone();
            events.update(cx, |_, cx| {
                cx.emit(kchess_ui_app::core::ClientEvent::Reconnected)
            });
        });
        cx.run_until_parked();
        assert_eq!(tablebases(cx), None);
    }

    #[gpui_kit::test]
    fn a_download_started_here_is_not_cleared_by_an_older_list(cx: &mut TestAppContext) {
        let script = started(cx, vec![]);
        cx.update(|cx| {
            handle(cx).update(cx, |downloads, cx| {
                downloads.tablebases_started(0, 1000, cx)
            })
        });
        revised(cx, &script, 2, vec![]);
        assert_eq!(tablebases(cx), Some(Some(0.)));
    }

    #[gpui_kit::test]
    fn a_late_download_observer_reads_the_current_jobs(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let script = kchess_ui_app::scripted::start(cx);
            script.answer::<calls::WatchJobs>(Revised {
                revision: 1,
                value: vec![job(
                    JobKind::TablebaseDownload,
                    JobPhase::Running,
                    20,
                    Some(100),
                )],
            });
            kchess_ui_app::jobs::init(cx);
        });
        cx.run_until_parked();
        assert_eq!(tablebases(cx), Some(Some(0.2)));
    }

    #[gpui_kit::test]
    fn a_window_opened_while_the_speech_model_is_prepared_says_so(cx: &mut TestAppContext) {
        let preparing = Job {
            detail: Some(JobDetail::VoiceModel(Progress {
                phase: Phase::Preparing,
                received: 100,
                total: Some(100),
            })),
            ..job(JobKind::VoiceModel, JobPhase::Running, 100, Some(100))
        };
        started(cx, vec![preparing]);
        let phase = cx.update(|cx| handle(cx).read(cx).speech().map(|speech| speech.phase));
        assert_eq!(phase, Some(Phase::Preparing));
    }

    #[gpui_kit::test]
    fn a_failed_speech_model_download_stops_showing_in_every_window(cx: &mut TestAppContext) {
        let script = started(
            cx,
            vec![job(JobKind::VoiceModel, JobPhase::Running, 0, None)],
        );
        cx.update(|cx| {
            script.emit(
                cx,
                CoreEvent::VoiceModelProgress(Progress {
                    phase: Phase::Downloading,
                    received: 10,
                    total: Some(100),
                }),
            )
        });
        cx.run_until_parked();
        let speech =
            |cx: &mut TestAppContext| cx.update(|cx| handle(cx).read(cx).speech().is_some());
        assert!(speech(cx));
        revised(
            cx,
            &script,
            2,
            vec![job(
                JobKind::VoiceModel,
                JobPhase::Failed {
                    message: kchess_contracts::said::READ,
                },
                0,
                None,
            )],
        );
        assert!(!speech(cx));
    }
}
