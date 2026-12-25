use std::path::PathBuf;

use gpui_kit::{App, PathPromptOptions, Result, SharedString, Task, Window};

pub fn choose_file(
    prompt: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Task<Option<PathBuf>> {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(prompt.into()),
    });
    window.spawn(cx, async move |cx| {
        let answer = chosen.await.ok()?;
        cx.update(|window, cx| chosen_or_why(answer, window, cx))
            .ok()?
    })
}

fn chosen_or_why(
    answer: Result<Option<Vec<PathBuf>>>,
    window: &mut Window,
    cx: &mut App,
) -> Option<PathBuf> {
    match answer {
        Ok(paths) => paths?.into_iter().next(),
        Err(cause) => {
            crate::notifications::error(None, cause.to_string(), window, cx);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::AppContext as _;

    struct Blank;

    impl gpui_kit::Render for Blank {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    #[gpui_kit::test]
    fn a_file_picker_that_cannot_open_says_why(cx: &mut gpui_kit::TestAppContext) {
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            let script = crate::scripted::start(cx);
            script.answer::<kchess_contracts::calls::RecordNotification>(Vec::new());
            crate::notifications::init(cx);
            script
        });
        let window = cx
            .add_window(|window, cx| gpui_kit::component::Root::new(cx.new(|_| Blank), window, cx));
        cx.update_window(window.into(), |_, window, cx| {
            let missing = std::io::Error::other("no file chooser portal");
            assert_eq!(chosen_or_why(Err(missing.into()), window, cx), None);
            assert!(kchess_ui::notice::spoken(cx).starts_with("no file chooser portal"));
            let chosen = Ok(Some(vec![PathBuf::from("a.json")]));
            assert_eq!(
                chosen_or_why(chosen, window, cx),
                Some(PathBuf::from("a.json"))
            );
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            script.count::<kchess_contracts::calls::RecordNotification>(),
            1,
            "kept with the other errors"
        );
    }
}
