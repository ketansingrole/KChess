use gpui_kit::Context;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Keyed, RunInput, RunInputFields, RunKind, RunRecord, RunSaved, RunSummary,
};
use kchess_contracts::{CoreError, Level};

use crate::core::AppCore;
use crate::loading::Epoch;

pub fn best(summary: Option<&RunSummary>, variant: &str) -> Option<f64> {
    Some(summary?.best.get(variant)?.score)
}

#[derive(Default)]
pub struct Records {
    summary: Option<RunSummary>,
    requests: Epoch,
}

impl Records {
    pub fn new(summary: Option<RunSummary>) -> Self {
        Self {
            summary,
            requests: Epoch::default(),
        }
    }

    pub fn summary(&self) -> Option<&RunSummary> {
        self.summary.as_ref()
    }

    pub fn best(&self, variant: &str) -> Option<f64> {
        best(self.summary.as_ref(), variant)
    }

    pub fn adopt(&mut self, summary: RunSummary) {
        self.requests.invalidate();
        self.summary = Some(summary);
    }

    pub fn load<V: 'static>(
        &mut self,
        kind: RunKind,
        area: &'static str,
        slot: impl Fn(&mut V) -> &mut Records + 'static,
        cx: &mut Context<V>,
    ) {
        let turn = self.requests.start();
        let summary = cx.global::<AppCore>().lookup(calls::RunSummary { kind });
        let task = cx.spawn(async move |this, cx| match summary.await {
            Ok(summary) => {
                this.update(cx, |view, cx| {
                    let records = slot(view);
                    if records.requests.is_current(turn) {
                        records.summary = Some(summary);
                        cx.notify();
                    }
                })
                .ok();
            }
            Err(cause) => crate::log::write(
                Level::Warn,
                area,
                &format!("Could not load saved runs: {}", cause.message),
            ),
        });
        self.requests.hold(task);
    }

    pub fn save<V: 'static>(
        &mut self,
        run: RunInputFields,
        area: &'static str,
        slot: impl Fn(&mut V) -> &mut Records + 'static,
        saved: impl FnOnce(&mut V, Result<RunSaved, CoreError>, &mut Context<V>) + 'static,
        cx: &mut Context<V>,
    ) {
        let turn = self.requests.start();
        let run = RunInputFields {
            key: run.key.or_else(|| Some(crate::saves::key())),
            ..run
        };
        let core = cx.global::<AppCore>().clone();
        cx.spawn(async move |this, cx| {
            let answer = crate::saves::resent_until_answered(&core, cx, || {
                calls::build(|| {
                    Ok(calls::SaveRun {
                        run: RunInput::new(run.clone())?,
                    })
                })
            })
            .await;
            if let Err(cause) = &answer {
                crate::log::write(
                    Level::Warn,
                    area,
                    &format!("Could not save the run: {}", cause.message),
                );
            }
            this.update(cx, |view, cx| {
                let records = slot(view);
                if !records.requests.is_current(turn) {
                    return;
                }
                if let Ok(answer) = &answer {
                    records.summary = Some(answer.summary.clone());
                }
                saved(view, answer, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

pub(crate) use kchess_contracts::types::RunDetailValue as Detail;

pub fn input<const N: usize>(
    kind: RunKind,
    variant: impl Into<String>,
    score: f64,
    detail: [(&str, Detail); N],
) -> RunInputFields {
    RunInputFields {
        key: None,
        kind,
        variant: variant.into(),
        score,
        detail: Keyed(
            detail
                .into_iter()
                .filter(|(_, value)| value.as_f64().is_none_or(f64::is_finite))
                .map(|(name, value)| (name.to_string(), value))
                .collect(),
        ),
    }
}

pub fn number(run: &RunRecord, name: &str) -> Option<f64> {
    run.detail.get(name)?.as_f64()
}

pub fn text<'a>(run: &'a RunRecord, name: &str) -> Option<&'a str> {
    run.detail.get(name)?.as_str()
}
