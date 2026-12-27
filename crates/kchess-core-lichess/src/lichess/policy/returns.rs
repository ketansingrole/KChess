use std::sync::Arc;
use std::time::Duration;

use kchess_contracts::error::Result;
use tokio_util::sync::CancellationToken;

use super::{Lane, Policy, lock};
use kchess_core_base::retry::{Backoff, Retry};

const ASK: Retry = Retry {
    backoff: Backoff {
        first: Duration::from_secs(2),
        most: Duration::from_secs(30),
    },
    budget: Duration::MAX,
};
const ASK_TIMEOUT: Duration = Duration::from_secs(10);

struct Silent;

impl Policy {
    pub(super) fn heard(&self, response: &reqwest::Response) -> bool {
        let status = response.status();
        let works = !status.is_server_error() && status.as_u16() != 429;
        if works {
            self.answers.send_modify(|answers| *answers += 1);
        }
        works
    }

    pub(crate) async fn until_an_answer(self: &Arc<Self>, url: reqwest::Url) -> Result<()> {
        let mut answers = self.answers.subscribe();
        let connectivity = self.host.connectivity();
        if let Some(connectivity) = &connectivity {
            connectivity.watch(Arc::clone(&self.host));
        }
        loop {
            let back_online = async {
                match &connectivity {
                    Some(connectivity) => connectivity.back_online().await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = answers.changed() => return Ok(()),
                () = self.lifetime.cancelled() => return Err(super::aborted()),
                _ = ASK.run_after_a_failure(|Silent| true, || self.ask(url.clone())) => return Ok(()),
                () = back_online => {}
            }
        }
    }

    async fn ask(self: &Arc<Self>, url: reqwest::Url) -> std::result::Result<(), Silent> {
        let _place = self
            .admit(Lane::Background, &CancellationToken::new())
            .await
            .map_err(|_| Silent)?;
        let kept_waiting = self.kept_waiting.notified();
        if !lock(&self.lanes).waiting.is_empty() {
            return Err(Silent);
        }
        tokio::select! {
            () = kept_waiting => Err(Silent),
            asked = self.http.head(url).timeout(ASK_TIMEOUT).send() => match asked {
                Ok(response) if self.heard(&response) => Ok(()),
                _ => Err(Silent),
            },
        }
    }
}
