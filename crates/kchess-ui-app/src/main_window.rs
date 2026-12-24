use gpui_kit::{AnyWindowHandle, App, Global, Window};

struct MainWindow(AnyWindowHandle);

impl Global for MainWindow {}

pub fn set(window: AnyWindowHandle, cx: &mut App) {
    cx.set_global(MainWindow(window));
}

pub fn get(cx: &App) -> Option<AnyWindowHandle> {
    let windows = cx.windows();
    match cx.try_global::<MainWindow>() {
        Some(MainWindow(main)) => windows.contains(main).then_some(*main),
        None => windows.first().copied(),
    }
}

pub fn active_or_main(cx: &App) -> Option<AnyWindowHandle> {
    cx.active_window().or_else(|| get(cx))
}

pub fn beside_main(window: AnyWindowHandle, cx: &App) -> bool {
    cx.try_global::<MainWindow>()
        .is_some_and(|MainWindow(main)| *main != window && cx.windows().contains(main))
}

pub fn in_main(
    window: &mut Window,
    cx: &mut App,
    work: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    if !beside_main(window.window_handle(), cx) {
        return work(window, cx);
    }
    cx.defer(|cx| {
        if let Some(main) = get(cx) {
            main.update(cx, |_, window, cx| {
                window.activate_window();
                work(window, cx);
            })
            .ok();
        }
    });
}

pub fn close_the_rest(cx: &mut App) {
    if get(cx).is_some() {
        return;
    }
    for window in cx.windows() {
        window
            .update(cx, |_, window, _| window.remove_window())
            .ok();
    }
}

pub fn tell_core_of_focus(window: &Window, cx: &mut App) {
    let this = window.window_handle();
    let focused = window.is_window_active()
        || cx.windows().into_iter().any(|other| {
            other != this
                && other
                    .update(cx, |_, window, _| window.is_window_active())
                    .unwrap_or(false)
        });
    cx.global::<crate::core::AppCore>().bridge.focus(focused);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{AppContext as _, Context, IntoElement, Render, TestAppContext, div};
    use std::cell::RefCell;
    use std::rc::Rc;

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[gpui_kit::test]
    fn work_asked_for_beside_the_main_window_is_done_in_it(cx: &mut TestAppContext) {
        let main: AnyWindowHandle = cx.add_window(|_, _| Blank).into();
        let beside: AnyWindowHandle = cx.add_window(|_, _| Blank).into();
        cx.update(|cx| set(main, cx));
        let ran = Rc::new(RefCell::new(Vec::new()));
        for window in [beside, main] {
            let ran = ran.clone();
            cx.update_window(window, |_, window, cx| {
                in_main(window, cx, move |window, _| {
                    ran.borrow_mut().push(window.window_handle())
                })
            })
            .expect("the window");
            cx.run_until_parked();
        }
        assert_eq!(*ran.borrow(), [main, main]);
    }

    #[gpui_kit::test]
    fn closing_the_main_window_closes_the_ones_beside_it(cx: &mut TestAppContext) {
        let main: AnyWindowHandle = cx.add_window(|_, _| Blank).into();
        let _beside: AnyWindowHandle = cx.add_window(|_, _| Blank).into();
        cx.update(|cx| set(main, cx));
        cx.update(close_the_rest);
        assert_eq!(
            cx.update(|cx| cx.windows().len()),
            2,
            "the main one is open"
        );
        cx.update_window(main, |_, window, _| window.remove_window())
            .expect("the main window");
        cx.run_until_parked();
        assert_eq!(
            cx.update(|cx| get(cx)),
            None,
            "no other window takes its place"
        );
        cx.update(close_the_rest);
        cx.run_until_parked();
        assert!(cx.update(|cx| cx.windows().is_empty()));
    }
}
