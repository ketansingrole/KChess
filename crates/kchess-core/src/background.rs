use std::future::Future;

use kchess_contracts::error::Result;
use kchess_contracts::types::{JobKind, JobOwner};

use crate::admission::Class;
use crate::core::Core;
use crate::jobs::Reporter;

pub(crate) struct Run<S, D> {
    pub(crate) kind: JobKind,
    pub(crate) stop: S,
    pub(crate) stopped: D,
}

impl Core {
    pub(crate) async fn run_job<T, S, D, W>(
        &self,
        run: Run<S, D>,
        work: impl FnOnce(Reporter) -> W,
    ) -> Result<T>
    where
        S: FnOnce(),
        D: FnOnce(&T) -> bool,
        W: Future<Output = Result<T>>,
    {
        let ticket = self.jobs.admit(run.kind, JobOwner::Profile);
        let Some(_permit) = ticket.admitted(&self.admission, Class::Background).await else {
            let aborted = crate::tasks::aborted();
            ticket.finish(&Err(aborted.clone()));
            return Err(aborted);
        };
        let work = work(ticket.reporter());
        tokio::pin!(work);
        let outcome = tokio::select! {
            outcome = &mut work => outcome,
            () = ticket.cancelled() => {
                (run.stop)();
                work.await
            }
        };
        let ended = match &outcome {
            Ok(value) if ticket.is_cancelled() && (run.stopped)(value) => {
                Err(crate::tasks::aborted())
            }
            Ok(_) => Ok(()),
            Err(cause) if cause.aborted && !ticket.is_cancelled() => {
                self.jobs.cancel(ticket.id());
                Err(cause.clone())
            }
            Err(cause) => Err(cause.clone()),
        };
        ticket.finish(&ended);
        outcome
    }
}
