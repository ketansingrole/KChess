use super::*;

pub use kchess_ui_board::live_game::Pause;

impl OnlineState {
    #[doc(hidden)]
    pub fn assistance_allowed(&self) -> bool {
        matches!(self.phase, Phase::Idle | Phase::Finished)
            && self.assistance == Assistance::Allowed
    }

    #[doc(hidden)]
    pub fn pause(&self) -> Option<Pause> {
        if self.assistance_allowed() {
            return None;
        }
        let checking = self.phase == Phase::Checking
            || self
                .game()
                .connection
                .as_ref()
                .is_some_and(OnlineConnection::checking);
        Some(if checking {
            Pause::Checking
        } else if matches!(self.phase, Phase::Idle | Phase::Finished)
            && self.assistance == Assistance::Unverified
        {
            Pause::Unverified
        } else if matches!(self.phase, Phase::Idle | Phase::Finished)
            && self.assistance == Assistance::Arena
        {
            Pause::Arena
        } else {
            Pause::LiveGame
        })
    }

    pub(super) fn read_assistance(&mut self, cx: &mut Context<Self>) {
        let reports_when_asked = self.assistance_reports;
        let status = cx.global::<AppCore>().request(calls::AssistanceStatus {});
        cx.spawn(async move |this, cx| match status.await {
            Ok(assistance) => {
                this.update(cx, |state, cx| {
                    if state.assistance_reports == reports_when_asked {
                        state.assistance = assistance;
                        cx.notify();
                    }
                })
                .ok();
            }
            Err(cause) => log(&format!("reading engine help failed: {cause:#}")),
        })
        .detach();
    }
}

pub(crate) fn check_again(cx: &mut App) {
    let Some(state) = cx
        .try_global::<OnlineHandle>()
        .map(|handle| handle.0.clone())
    else {
        return;
    };
    let failed = state.update(cx, |state, cx| {
        if state.pause() != Some(Pause::Unverified) {
            return false;
        }
        state.check_begun(cx);
        true
    });
    if failed {
        resume(state, cx);
    }
}
