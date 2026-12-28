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
const MOST_REFUSALS: u32 = 60;

enum Unanswered {
    Silent,
    Refused,
}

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
        let mut refusals = 0;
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
            let answered = ASK.run_after_a_failure(
                |why| {
                    refusals += u32::from(matches!(why, Unanswered::Refused));
                    refusals < MOST_REFUSALS
                },
                || self.ask(url.clone()),
            );
            let asked = async {
                if answered.await.is_err() {
                    std::future::pending::<()>().await;
                }
            };
            tokio::select! {
                _ = answers.changed() => return Ok(()),
                () = self.lifetime.cancelled() => return Err(super::aborted()),
                () = asked => return Ok(()),
                () = back_online => {}
            }
        }
    }

    async fn ask(self: &Arc<Self>, url: reqwest::Url) -> std::result::Result<(), Unanswered> {
        let place = self
            .admit(Lane::Background, &CancellationToken::new())
            .await
            .map_err(|_| Unanswered::Silent)?;
        let kept_waiting = self.kept_waiting.notified();
        if !lock(&self.lanes).waiting.is_empty() {
            return Err(Unanswered::Silent);
        }
        let response = tokio::select! {
            () = kept_waiting => return Err(Unanswered::Silent),
            asked = self.http.head(url).timeout(ASK_TIMEOUT).send() => {
                asked.map_err(|_| Unanswered::Silent)?
            }
        };
        if self.heard(&response) {
            return Ok(());
        }
        drop(place);
        if response.status().as_u16() == 429 {
            tokio::time::sleep(super::cooldown_for(response.headers())).await;
        }
        Err(Unanswered::Refused)
    }
}
