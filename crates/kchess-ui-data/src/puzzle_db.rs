use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui::theme::icon_size;
use kchess_ui_app::log::ResultExt as _;

use crate::core::AppCore;
use crate::theme::{Palette, radii};
use crate::widgets::{self, format_bytes};
use kchess_contracts::types::{Job, JobDetail, PuzzleDbPhase, PuzzleDbProgress, PuzzleDbStatus};
use kchess_ui::icon;
use kchess_ui_app::live::Live;

pub struct PuzzleDb {
    status: Entity<Live<calls::PuzzleDbStatus>>,
    progress: Option<PuzzleDbProgress>,
    running: Option<kchess_contracts::types::JobId>,
    action_failure: Option<kchess_contracts::said::Said>,
    _subscriptions: Vec<Subscription>,
}

#[derive(Clone)]
pub struct PuzzleDbHandle(pub Entity<PuzzleDb>);

impl Global for PuzzleDbHandle {}

pub fn init(cx: &mut App) {
    let status = Live::new(calls::PuzzleDbStatus {}, "puzzle-db", cx);
    let db = cx.new(|cx: &mut Context<PuzzleDb>| PuzzleDb {
        status: status.clone(),
        progress: None,
        running: None,
        action_failure: None,
        _subscriptions: vec![cx.observe(&status, |_, _, cx| cx.notify())]
            .into_iter()
            .chain(follow_jobs(cx))
            .collect(),
    });
    cx.set_global(PuzzleDbHandle(db));
}

fn follow_jobs(cx: &mut Context<PuzzleDb>) -> Option<Subscription> {
    let jobs = kchess_ui_app::jobs::jobs(cx)?;
    Some(cx.observe(&jobs, |db, jobs, cx| {
        let running = jobs
            .read(cx)
            .running()
            .find(|job| job.kind == kchess_contracts::types::JobKind::PuzzleDbDownload)
            .cloned();
        db.job_running(running.as_ref(), cx);
    }))
}

impl PuzzleDb {
    fn job_running(&mut self, running: Option<&Job>, cx: &mut Context<Self>) {
        match running {
            Some(job) => {
                self.running = Some(job.id);
                let progress = match &job.detail {
                    Some(JobDetail::PuzzleDb(progress)) if !progress.phase.is_terminal() => {
                        Some(progress.clone())
                    }
                    _ => self.progress.clone(),
                };
                self.progress = Some(progress.unwrap_or(PuzzleDbProgress {
                    phase: PuzzleDbPhase::Downloading,
                    received: 0,
                    kept: 0,
                    total: None,
                    message: None,
                }));
                cx.notify();
            }
            None => {
                if self.running.take().is_some() && self.progress.is_some() {
                    self.progress = None;
                    self.status.update(cx, |status, cx| {
                        status.edit(|status| status.busy = false, cx);
                        status.refresh(cx);
                    });
                    cx.notify();
                }
            }
        }
    }

    pub fn status<'a>(&self, cx: &'a App) -> &'a PuzzleDbStatus {
        static NONE: std::sync::LazyLock<PuzzleDbStatus> =
            std::sync::LazyLock::new(PuzzleDbStatus::default);
        self.status.read(cx).value().unwrap_or(&NONE)
    }

    pub fn installed(&self, cx: &App) -> bool {
        self.status(cx).installed
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.action_failure = None;
        self.status.update(cx, |status, cx| status.refresh(cx));
        cx.notify();
    }

    fn adopt(&mut self, status: PuzzleDbStatus, cx: &mut Context<Self>) {
        self.status.update(cx, |live, cx| live.adopt(status, cx));
    }

    fn failed(&mut self, cause: &kchess_contracts::CoreError) {
        self.action_failure = Some(crate::loading::failed("puzzle-db", cause));
    }

    fn install(&mut self, cx: &mut Context<Self>) {
        self.action_failure = None;
        self.progress = Some(PuzzleDbProgress {
            phase: PuzzleDbPhase::Downloading,
            received: 0,
            kept: 0,
            total: None,
            message: None,
        });
        cx.notify();
        let install = cx.global::<AppCore>().request(calls::PuzzleDbInstall {});
        // gpui-lints: allow(unguarded_answer) one install at a time: `progress` hides the button until it ends
        cx.spawn(async move |this, cx| {
            let result = install.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(status) => this.adopt(status, cx),
                    Err(cause) => this.failed(&cause),
                }
                let another_download_runs = this.action_failure.is_some() && this.running.is_some();
                if !another_download_runs {
                    this.progress = None;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        let cancel = cx.global::<AppCore>().request(calls::PuzzleDbCancel {});
        cx.background_executor()
            .spawn(async move {
                cancel.await.warn_on_err();
            })
            .detach();
    }

    fn ask_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let db = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            text::data::DELETE_THE_PUZZLE_DATABASE,
            text::data::THIS_REMOVES_THE_PUZZLES_STORED_ON,
            text::data::DELETE,
            move |_, cx| {
                db.update(cx, |db, cx| db.delete(cx)).ok();
            },
        );
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        self.action_failure = None;
        let delete = cx.global::<AppCore>().request(calls::PuzzleDbDelete {});
        // gpui-lints: allow(unguarded_answer) a delete the person asked for; its answer is the database's status, never stale
        cx.spawn(async move |this, cx| {
            let result = delete.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(status) => {
                        this.adopt(status, cx);
                        this.progress = None;
                    }
                    Err(cause) => this.failed(&cause),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn shown_error(&self, cx: &App) -> Option<SharedString> {
        self.action_failure
            .as_ref()
            .map(|error| kchess_ui::text::said(error).into())
            .or_else(|| self.status.read(cx).error())
    }

    pub fn progress_line(&self) -> (Option<f32>, String) {
        let progress = self.progress.clone().unwrap_or(PuzzleDbProgress {
            phase: PuzzleDbPhase::Downloading,
            received: 0,
            kept: 0,
            total: None,
            message: None,
        });
        let received = progress.received as f64;
        let total = progress.total.map(|total| total as f64);
        let text = match progress.phase {
            PuzzleDbPhase::Importing => text::data::SAVING_PUZZLES.to_string(),
            PuzzleDbPhase::Failed => progress.message.map_or_else(
                || text::data::THE_DOWNLOAD_FAILED.to_string(),
                |said| text::said(&said),
            ),
            PuzzleDbPhase::Downloading | PuzzleDbPhase::Done | PuzzleDbPhase::Cancelled => {
                match total {
                    Some(total) => text::data::downloading_bytes_of(
                        format_bytes(received),
                        format_bytes(total),
                    ),
                    None => text::data::downloading_bytes(format_bytes(received)),
                }
            }
        };
        let kept = progress.kept as f64;
        let share = total
            .filter(|total| *total > 0.)
            .map(|total| (received / total).min(1.) as f32);
        let text = if kept > 0. {
            text::data::picked_so_far(&text, text::puzzles_count(text::Count::of(kept)))
        } else {
            text
        };
        (share, text)
    }

    fn installed_line(&self, cx: &App) -> String {
        let status = self.status(cx);
        let mut line = text::data::on_disk(
            text::puzzles_count(text::Count::of(status.count as f64)),
            format_bytes(status.bytes as f64),
        );
        if let Some(at) = status.imported_at {
            let day = crate::dates::local_format(at as f64, kchess_ui::locale::Form::NumericDate);
            line.push_str(&text::data::downloaded(&day));
        }
        line
    }

    pub fn busy(&self, cx: &App) -> bool {
        self.status(cx).busy
            || self
                .progress
                .as_ref()
                .is_some_and(|progress| !progress.phase.is_terminal())
    }
}

const PUZZLE_DATABASE_TAKES: u64 = 400 * 1024 * 1024;

fn install(handle: &Entity<PuzzleDb>) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let handle = handle.downgrade();
    move |_, window, cx| {
        let handle = handle.clone();
        crate::room::with_room(
            Some(PUZZLE_DATABASE_TAKES),
            text::data::DOWNLOAD_ANYWAY.as_str(),
            window,
            cx,
            move |_, cx| {
                handle.update(cx, |db, cx| db.install(cx)).ok();
            },
        );
    }
}

pub fn row(cx: &App) -> widgets::DownloadRow {
    let handle = cx.global::<PuzzleDbHandle>().0.clone();
    let this = handle.read(cx);
    let act = |run| act(&handle, run);
    let row = |detail: String| {
        widgets::DownloadRow::new(
            "storage-puzzles",
            icon("puzzle"),
            text::PAGE_PUZZLES,
            detail,
        )
        .error("storage-puzzles-error", this.shown_error(cx))
    };
    if this.busy(cx) {
        let (share, text) = this.progress_line();
        return row(text).progress(share).action(
            Button::new("db-cancel")
                .ghost()
                .small()
                .icon(icon("x"))
                .label(text::CANCEL)
                .on_click(act(|db, _, cx| db.cancel(cx))),
        );
    }
    if this.status(cx).installed {
        return row(this.installed_line(cx))
            .action(
                Button::new("db-refresh")
                    .ghost()
                    .small()
                    .icon(icon("refresh-cw"))
                    .label(text::data::UPDATE)
                    .tooltip(text::data::DOWNLOAD_A_FRESH_SAMPLE_300_MB)
                    .on_click(install(&handle)),
            )
            .action(
                Button::new("db-delete")
                    .ghost()
                    .small()
                    .size(kchess_ui::widgets::ICON_TARGET)
                    .icon(icon("trash-2"))
                    .accessibility_label(text::data::DELETE_THE_PUZZLES)
                    .on_click(act(|db, window, cx| db.ask_delete(window, cx))),
            );
    }
    row(text::data::ABOUT_300_MB_FOR_OFFLINE_PUZZLES.into()).action(
        Button::new("db-install")
            .outline()
            .small()
            .icon(icon("download"))
            .label(text::data::DOWNLOAD)
            .on_click(install(&handle)),
    )
}

fn act(
    handle: &Entity<PuzzleDb>,
    run: fn(&mut PuzzleDb, &mut Window, &mut Context<PuzzleDb>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
    let handle = handle.downgrade();
    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
        handle.update(cx, |db, cx| run(db, window, cx)).ok();
    }
}

fn installed(handle: &Entity<PuzzleDb>, line: String, palette: &Palette) -> AnyElement {
    v_flex()
        .gap(space::S)
        .child(
            h_flex()
                .gap(space::S)
                .text_size(font::LARGE)
                .child(
                    icon("circle-check")
                        .size(icon_size::MEDIUM)
                        .text_color(palette.success),
                )
                .child(line),
        )
        .child(
            h_flex()
                .gap(space::S)
                .flex_wrap()
                .child(
                    Button::new("db-refresh")
                        .outline()
                        .small()
                        .icon(icon("refresh-cw"))
                        .label(text::data::DOWNLOAD_A_FRESH_SAMPLE_300_MB)
                        .on_click(install(handle)),
                )
                .child(
                    Button::new("db-delete")
                        .danger()
                        .small()
                        .icon(icon("trash-2"))
                        .label(text::data::DELETE)
                        .on_click(act(handle, |db, window, cx| db.ask_delete(window, cx))),
                ),
        )
        .into_any_element()
}

pub fn card(compact: bool, cx: &App, palette: &Palette) -> impl IntoElement + use<> {
    let handle = cx.global::<PuzzleDbHandle>().0.clone();
    let this = handle.read(cx);
    let act = |run| act(&handle, run);
    let hint = |text: String| widgets::caption(text, palette);
    let body: AnyElement = if this.busy(cx) {
        let (share, text) = this.progress_line();
        v_flex()
            .gap(space::S)
            .child(widgets::progress_bar("puzzle-db-progress", share, palette))
            .child(hint(text))
            .child(
                h_flex().child(
                    Button::new("db-cancel")
                        .outline()
                        .small()
                        .icon(icon("x"))
                        .label(text::CANCEL)
                        .on_click(act(|db, _, cx| db.cancel(cx))),
                ),
            )
            .into_any_element()
    } else if this.status(cx).installed {
        installed(&handle, this.installed_line(cx), palette)
    } else {
        v_flex()
            .gap(space::S)
            .child(hint(text::data::ABOUT_300_MB_DOWNLOAD_KEEPS_100.into()))
            .child(
                h_flex().child(
                    Button::new("db-install")
                        .primary()
                        .icon(icon("download"))
                        .label(text::data::DOWNLOAD_PUZZLE_DATABASE)
                        .on_click(install(&handle)),
                ),
            )
            .into_any_element()
    };
    v_flex()
        .w_full()
        .max_w(px(440.))
        .gap(space::XS)
        .when(!compact, |card| {
            card.p(space::L)
                .border_1()
                .border_color(palette.border)
                .rounded(radii::BOX)
                .bg(palette.bg)
                .child(
                    div()
                        .text_label()
                        .text_color(palette.highlighted)
                        .child(text::data::PUZZLE_DATABASE),
                )
                .child(hint(
                    text::data::FOR_OFFLINE_PUZZLES_STORM_STREAK_AND.into(),
                ))
        })
        .child(div().when(!compact, |body| body.mt(space::S)).child(body))
        .children(this.shown_error(cx).map(|error| {
            div()
                .text_size(font::SMALL)
                .text_color(palette.error)
                .child(error)
        }))
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Context, TestAppContext};
    use kchess_contracts::CoreEvent;
    use kchess_contracts::calls;
    use kchess_contracts::types::{
        Job, JobDetail, JobId, JobKind, JobOwner, JobPhase, PuzzleDbPhase, PuzzleDbProgress,
        PuzzleDbStatus, Revised,
    };

    use super::{PuzzleDbHandle, init};

    fn jobs(revision: u64, phase: JobPhase) -> Revised<Vec<Job>> {
        Revised {
            revision,
            value: vec![Job {
                id: JobId(3),
                kind: JobKind::PuzzleDbDownload,
                owner: JobOwner::Profile,
                phase,
                cancellable: true,
                done: 0,
                total: None,
                detail: Some(JobDetail::PuzzleDb(PuzzleDbProgress {
                    phase: PuzzleDbPhase::Importing,
                    received: 100,
                    kept: 40,
                    total: Some(100),
                    message: None,
                })),
            }],
        }
    }

    fn busy(cx: &mut TestAppContext) -> bool {
        cx.update(|cx| cx.global::<PuzzleDbHandle>().0.read(cx).progress.is_some())
    }

    #[gpui_kit::test]
    fn a_puzzle_download_that_ended_out_of_sight_stops_showing(cx: &mut TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            kchess_ui_app::scripted::start(cx)
        });
        script.answer::<calls::WatchJobs>(jobs(1, JobPhase::Running));
        script.answer::<calls::PuzzleDbStatus>(PuzzleDbStatus::default());
        cx.update(|cx| {
            kchess_ui_app::jobs::init(cx);
            init(cx);
        });
        cx.run_until_parked();
        assert!(busy(cx), "a download already running shows");
        let (share, text) =
            cx.update(|cx| cx.global::<PuzzleDbHandle>().0.read(cx).progress_line());
        assert_eq!(share, Some(1.));
        assert!(
            text.contains("40"),
            "a window opened late knows how many puzzles were kept: {text}"
        );
        cx.update(|cx| script.emit(cx, CoreEvent::JobsRevised(jobs(2, JobPhase::Cancelled))));
        cx.run_until_parked();
        assert!(!busy(cx));
    }

    fn started(cx: &mut TestAppContext, status: PuzzleDbStatus) -> kchess_ui_app::scripted::Script {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            kchess_ui_app::scripted::start(cx)
        });
        script.answer::<calls::PuzzleDbStatus>(status);
        cx.update(|cx| {
            kchess_ui_app::jobs::init(cx);
            init(cx);
        });
        cx.run_until_parked();
        script
    }

    fn act(cx: &mut TestAppContext, work: fn(&mut super::PuzzleDb, &mut Context<super::PuzzleDb>)) {
        let db = cx.update(|cx| cx.global::<PuzzleDbHandle>().0.clone());
        db.update(cx, work);
        cx.run_until_parked();
    }

    fn shown(cx: &mut TestAppContext) -> (bool, bool, Option<String>) {
        cx.update(|cx| {
            let db = cx.global::<PuzzleDbHandle>().0.read(cx);
            let error = db.shown_error(cx).map(|error| error.to_string());
            (db.installed(cx), db.busy(cx), error)
        })
    }

    #[gpui_kit::test]
    fn the_puzzles_are_downloaded_and_deleted(cx: &mut TestAppContext) {
        let script = started(cx, PuzzleDbStatus::default());
        assert_eq!(shown(cx), (false, false, None));
        let ready = PuzzleDbStatus {
            installed: true,
            count: 3,
            bytes: 2048,
            ..Default::default()
        };
        script.answer::<calls::PuzzleDbInstall>(ready);
        act(cx, super::PuzzleDb::install);
        assert_eq!(shown(cx), (true, false, None));
        script.fail::<calls::PuzzleDbDelete>("The disk is full");
        act(cx, super::PuzzleDb::delete);
        assert_eq!(shown(cx), (true, false, Some("The disk is full".into())));
        script.answer::<calls::PuzzleDbDelete>(PuzzleDbStatus::default());
        act(cx, super::PuzzleDb::delete);
        assert_eq!(shown(cx), (false, false, None));
    }

    #[gpui_kit::test]
    fn a_puzzle_download_refused_at_once_says_why_and_can_be_tried_again(cx: &mut TestAppContext) {
        let script = started(cx, PuzzleDbStatus::default());
        script.fail::<calls::PuzzleDbInstall>("No connection");
        act(cx, super::PuzzleDb::install);
        assert_eq!(shown(cx), (false, false, Some("No connection".into())));
    }
}
