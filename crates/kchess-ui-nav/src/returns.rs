use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use kchess_contracts::calls;
use kchess_ui_app::core::AppCore;
use kchess_ui_app::log::ResultExt as _;

use crate::page::AnyPage;

const FIRST_PAUSE: Duration = Duration::from_secs(5);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);
const STEADY_AFTER: Duration = Duration::from_secs(120);
const MOST_IN_A_ROW: u32 = 8;

pub(crate) struct Returns {
    page: Rc<dyn AnyPage>,
    window: AnyWindowHandle,
    waiting: Option<Task<()>>,
    returned: Option<Instant>,
    in_a_row: u32,
    changed: Option<Subscription>,
}

fn pause_after(returns_in_a_row: u32) -> Duration {
    match returns_in_a_row.checked_sub(1) {
        None => Duration::ZERO,
        Some(doublings) => 2u32
            .checked_pow(doublings)
            .map_or(LONGEST_PAUSE, |times| FIRST_PAUSE.saturating_mul(times))
            .min(LONGEST_PAUSE),
    }
}

impl Returns {
    pub(crate) fn of(page: Rc<dyn AnyPage>, window: &Window, cx: &mut App) -> Entity<Returns> {
        let window = window.window_handle();
        cx.new(|cx| {
            let mut returns = Returns {
                page: page.clone(),
                window,
                waiting: None,
                returned: None,
                in_a_row: 0,
                changed: None,
            };
            returns.follow(page, cx);
            returns
        })
    }

    pub(crate) fn follow(&mut self, page: Rc<dyn AnyPage>, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        self.waiting = None;
        self.in_a_row = 0;
        self.changed = Some(page.observe(
            Box::new(move |cx| {
                this.update(cx, |returns, cx| returns.look(cx)).ok();
            }),
            cx,
        ));
        self.page = page;
        self.look(cx);
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        if !self.page.unanswered(cx) {
            self.waiting = None;
            if self.steady(cx.background_executor().now()) {
                self.in_a_row = 0;
            }
        } else if self.waiting.is_none() && self.in_a_row < MOST_IN_A_ROW {
            self.waiting = Some(self.wait(cx));
        }
    }

    fn steady(&self, now: Instant) -> bool {
        self.returned
            .is_none_or(|returned| now.saturating_duration_since(returned) >= STEADY_AFTER)
    }

    fn wait(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.steady(cx.background_executor().now()) {
            self.in_a_row = 0;
        }
        let pause = pause_after(self.in_a_row);
        let window = self.window;
        cx.spawn(async move |this, cx| {
            if !pause.is_zero() {
                cx.background_executor().timer(pause).await;
            }
            let answers =
                cx.update(|cx| cx.global::<AppCore>().lookup(calls::UntilLichessAnswers {}));
            let answered = answers.await.warn_on_err().is_some();
            let page = this.update(cx, |returns, cx| {
                if let Some(this_one) = returns.waiting.take() {
                    this_one.detach();
                }
                returns.in_a_row += 1;
                returns.returned = Some(cx.background_executor().now());
                if !answered {
                    returns.look(cx);
                }
                returns.page.clone()
            });
            if let (true, Ok(page)) = (answered, page) {
                window
                    .update(cx, |_, window, cx| page.load_unanswered(window, cx))
                    .ok();
            }
        })
    }
}

#[cfg(test)]
mod tests;
