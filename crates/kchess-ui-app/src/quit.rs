use std::sync::Arc;

use gpui_kit::{App, Global, PromptLevel};
use kchess_contracts::Level;
use kchess_ui::text;

use crate::core::AppCore;

#[derive(Default)]
pub(crate) struct QuitFlushes(Vec<Flush>);

type Flush = Box<dyn Fn(&mut App) -> Option<BoxedSave>>;

pub(crate) type Saved = Result<(), String>;

pub type BoxedSave = std::pin::Pin<Box<dyn Future<Output = Saved>>>;

impl Global for QuitFlushes {}

pub fn on_quit(cx: &mut App, flush: impl Fn(&mut App) -> Option<BoxedSave> + 'static) {
    cx.default_global::<QuitFlushes>().0.push(Box::new(flush));
}

pub(crate) fn all_saved(saves: Vec<BoxedSave>) -> BoxedSave {
    Box::pin(async move {
        let failures: Vec<String> = futures::future::join_all(saves)
            .await
            .into_iter()
            .filter_map(Result::err)
            .collect();
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("\n"))
        }
    })
}

#[derive(Default)]
pub(crate) struct QuitLast(Vec<Last>);

type Last = Box<dyn Fn(&mut App) -> Option<Box<dyn FnOnce()>>>;

impl Global for QuitLast {}

pub fn after_quit(cx: &mut App, last: impl Fn(&mut App) -> Option<Box<dyn FnOnce()>> + 'static) {
    cx.default_global::<QuitLast>().0.push(Box::new(last));
}

#[derive(Default)]
struct Quitting {
    preparing: bool,
    discarded: bool,
    saved: bool,
}

impl Global for Quitting {}

fn flush_all(cx: &mut App) -> Vec<BoxedSave> {
    let flushes = std::mem::take(&mut cx.default_global::<QuitFlushes>().0);
    let pending = flushes.iter().rev().filter_map(|flush| flush(cx)).collect();
    let mut kept = flushes;
    kept.append(&mut cx.default_global::<QuitFlushes>().0);
    cx.default_global::<QuitFlushes>().0 = kept;
    pending
}

const SAVE_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

enum Waited {
    Saved(Saved),
    Unanswered(BoxedSave),
}

async fn wait_saved(save: BoxedSave, deadline: impl Future<Output = ()>) -> Waited {
    let deadline = std::pin::pin!(deadline);
    match futures::future::select(save, deadline).await {
        futures::future::Either::Left((saved, _)) => Waited::Saved(saved),
        futures::future::Either::Right(((), save)) => Waited::Unanswered(save),
    }
}

pub fn prepare_quit(
    cx: &mut App,
    without: &'static str,
    then: impl FnOnce(&mut App) + 'static,
    cancelled: impl FnOnce(&mut App) + 'static,
) {
    if std::mem::replace(&mut cx.default_global::<Quitting>().preparing, true) {
        return cx.defer(cancelled);
    }
    cx.default_global::<Quitting>().discarded = false;
    cx.spawn(async move |cx| {
        let mut unanswered: Option<BoxedSave> = None;
        loop {
            let save = match unanswered.take() {
                Some(save) => save,
                None => all_saved(cx.update(flush_all)),
            };
            let deadline = cx.background_executor().timer(SAVE_WAIT);
            let saved = match wait_saved(save, deadline).await {
                Waited::Saved(saved) => saved,
                Waited::Unanswered(save) => {
                    unanswered = Some(save);
                    Err(text::services::SAVING_IS_TAKING_LONGER_THAN_EXPECTED.to_string())
                }
            };
            let Err(cause) = saved else {
                cx.update(|cx| {
                    cx.default_global::<Quitting>().preparing = false;
                    then(cx);
                });
                return;
            };
            crate::log::write(
                Level::Warn,
                "app",
                &format!("Saving before quitting failed: {cause}"),
            );
            let answer = cx.update(|cx| {
                let window = crate::main_window::active_or_main(cx)?;
                window
                    .update(cx, |_, window, cx| {
                        window.prompt(
                            PromptLevel::Warning,
                            text::services::SOME_CHANGES_COULD_NOT_BE_SAVED.as_str(),
                            Some(&cause),
                            &[text::TRY_AGAIN.as_str(), without, text::CANCEL.as_str()],
                            cx,
                        )
                    })
                    .ok()
            });
            let asked = answer.is_some();
            let choice = match answer {
                Some(answer) => answer.await.unwrap_or(2),
                None => 1,
            };
            match choice {
                0 => continue,
                1 => {
                    cx.update(|cx| {
                        let quitting = cx.default_global::<Quitting>();
                        quitting.preparing = false;
                        quitting.discarded = asked;
                        then(cx);
                    });
                    return;
                }
                _ => {
                    cx.update(|cx| {
                        cx.default_global::<Quitting>().preparing = false;
                        cancelled(cx);
                    });
                    return;
                }
            }
        }
    })
    .detach();
}

pub fn quit_saved(cx: &mut App) {
    cx.default_global::<Quitting>().saved = true;
    cx.quit();
}

fn saves_again(saved: bool, discarded: bool) -> bool {
    !saved || discarded
}

pub fn quit(cx: &mut App) -> impl Future<Output = ()> + 'static + use<> {
    crate::crashes::closed();
    let quitting = cx.default_global::<Quitting>();
    let (saved, discarded) = (std::mem::take(&mut quitting.saved), quitting.discarded);
    let pending = if saves_again(saved, discarded) {
        flush_all(cx)
    } else {
        Vec::new()
    };
    let last = std::mem::take(&mut cx.default_global::<QuitLast>().0);
    let last: Vec<Box<dyn FnOnce()>> = last.iter().filter_map(|last| last(cx)).collect();
    let bridge = Arc::clone(&cx.global::<AppCore>().bridge);
    finish(pending, move || bridge.close(), last, discarded)
}

async fn finish(
    pending: Vec<BoxedSave>,
    close: impl FnOnce(),
    last: Vec<Box<dyn FnOnce()>>,
    discarded: bool,
) {
    let saved = all_saved(pending).await;
    close();
    if let Err(cause) = saved
        && !discarded
    {
        crate::log::write(
            Level::Warn,
            "app",
            &format!("Unsaved work kept the update from installing: {cause}"),
        );
        return;
    }
    for work in last {
        work();
    }
}

#[cfg(test)]
mod tests {
    use super::{BoxedSave, Waited, finish, flush_all, on_quit, wait_saved};
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    #[test]
    fn an_unanswered_save_is_reported_at_the_deadline_and_kept_for_a_retry() {
        let mut cx = Context::from_waker(Waker::noop());
        let (answered, answer) = futures::channel::oneshot::channel::<()>();
        let save: BoxedSave = Box::pin(async move {
            let _ = answer.await;
            Ok(())
        });
        let mut waiting = std::pin::pin!(wait_saved(save, std::future::ready(())));
        let Poll::Ready(Waited::Unanswered(save)) = waiting.as_mut().poll(&mut cx) else {
            panic!("an unanswered save must end the wait at the deadline");
        };
        let mut retry = std::pin::pin!(wait_saved(save, std::future::pending()));
        assert!(retry.as_mut().poll(&mut cx).is_pending());
        let _ = answered.send(());
        assert!(matches!(
            retry.as_mut().poll(&mut cx),
            Poll::Ready(Waited::Saved(Ok(())))
        ));
    }

    #[test]
    fn work_after_quitting_waits_for_every_save_and_the_core() {
        let order = Rc::new(RefCell::new(Vec::new()));
        let (saved, save) = futures::channel::oneshot::channel::<()>();
        let pending: Vec<BoxedSave> = vec![Box::pin(async move {
            let _ = save.await;
            Ok(())
        })];
        let closed = Rc::clone(&order);
        let installed = Rc::clone(&order);
        let mut quitting = std::pin::pin!(finish(
            pending,
            move || closed.borrow_mut().push("close"),
            vec![Box::new(move || installed.borrow_mut().push("install"))],
            false,
        ));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(quitting.as_mut().poll(&mut cx).is_pending());
        assert!(order.borrow().is_empty());
        let _ = saved.send(());
        assert_eq!(quitting.as_mut().poll(&mut cx), Poll::Ready(()));
        assert_eq!(*order.borrow(), ["close", "install"]);
    }

    #[test]
    fn a_failed_save_keeps_the_update_from_installing() {
        for (discarded, expected) in [(false, vec!["close"]), (true, vec!["close", "install"])] {
            let order = Rc::new(RefCell::new(Vec::new()));
            let pending: Vec<BoxedSave> = vec![
                Box::pin(async { Err("study: disk full".to_string()) }),
                Box::pin(async { Err("session: disk full".to_string()) }),
            ];
            let closed = Rc::clone(&order);
            let installed = Rc::clone(&order);
            let mut quitting = std::pin::pin!(finish(
                pending,
                move || closed.borrow_mut().push("close"),
                vec![Box::new(move || installed.borrow_mut().push("install"))],
                discarded,
            ));
            let mut cx = Context::from_waker(Waker::noop());
            assert_eq!(quitting.as_mut().poll(&mut cx), Poll::Ready(()));
            assert_eq!(*order.borrow(), expected);
        }
    }

    #[gpui_kit::test]
    fn quitting_without_the_saves_is_chosen_again_for_each_quit(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            cx.default_global::<super::Quitting>().discarded = true;
            super::prepare_quit(cx, "Quit without saving", |_| {}, |_| {});
        });
        let discarded = cx.update(|cx| cx.default_global::<super::Quitting>().discarded);
        assert!(!discarded);
    }

    #[gpui_kit::test]
    fn pages_flush_before_the_services_they_save_through(cx: &mut gpui_kit::TestAppContext) {
        let order = Rc::new(RefCell::new(Vec::new()));
        cx.update(|cx| {
            for name in ["service", "page"] {
                let order = Rc::clone(&order);
                on_quit(cx, move |_| {
                    order.borrow_mut().push(name);
                    None
                });
            }
            assert!(flush_all(cx).is_empty());
        });
        assert_eq!(*order.borrow(), ["page", "service"]);
    }
}
