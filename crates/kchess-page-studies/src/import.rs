use super::*;
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

pub(super) const INVALID_IMPORT: kchess_ui::text::Message =
    text::studies::PASTE_VALID_PGN_WITH_UP_TO;
pub(super) const VARIANT_IMPORT: kchess_ui::text::Message =
    text::studies::A_CHAPTER_IS_IN_A_VARIANT;

pub(super) fn import_chapters(
    text: &str,
) -> Result<Vec<(String, String)>, kchess_ui::text::Message> {
    let chapters: Vec<(String, String)> = kchess_domain::position::pgn_games(text)
        .into_iter()
        .enumerate()
        .map(|(index, game)| {
            let name = game
                .headers
                .iter()
                .find(|(name, _)| name == "ChapterName")
                .map_or_else(
                    || text::studies::chapter(index + 1),
                    |(_, value)| value.clone(),
                );
            (name, game.pgn)
        })
        .collect();
    if any_not_analysable(&chapters) {
        return Err(VARIANT_IMPORT);
    }
    let valid = !chapters.is_empty()
        && chapters.len() <= MAX_CHAPTERS
        && chapters
            .iter()
            .all(|(_, pgn)| TreeNode::from_pgn(pgn).is_some());
    if valid {
        Ok(chapters)
    } else {
        Err(INVALID_IMPORT)
    }
}

fn any_not_analysable(chapters: &[(String, String)]) -> bool {
    chapters
        .iter()
        .any(|(_, pgn)| !crate::game::pgn_analysable(pgn))
}

pub(super) fn import_name(first: &str) -> Option<String> {
    let tree = TreeNode::from_pgn(first)?;
    let header = |key: &str| {
        tree.header(key)
            .filter(|value| !value.is_empty() && *value != "?")
            .map(str::to_string)
    };
    match (
        header(kchess_domain::pgn::tag::WHITE),
        header(kchess_domain::pgn::tag::BLACK),
    ) {
        (Some(white), Some(black)) => Some(format!("{white} – {black}")),
        _ => header(kchess_domain::pgn::tag::EVENT),
    }
}

impl StudiesPage {
    pub(crate) fn open_import(window: &mut Window, cx: &mut App) {
        Self::open_import_with(None, window, cx);
    }

    pub fn open_import_with(pgn: Option<String>, window: &mut Window, cx: &mut App) {
        let import = cx.new(|cx| ImportStudy::new(window, cx));
        if let Some(pgn) = pgn {
            import.update(cx, |import, cx| {
                import
                    .text
                    .update(cx, |text, cx| text.set_value(pgn, window, cx));
            });
        }
        crate::widgets::open_dialog(window, cx, move |dialog, _, _| {
            dialog
                .title(text::studies::IMPORT_A_STUDY)
                .w(DialogSize::Medium)
                .child(import.clone())
        });
    }
}

pub(super) struct ImportStudy {
    name: Entity<InputState>,
    text: Entity<TextareaState>,
    error: Option<kchess_contracts::said::Said>,
    saving: bool,
    _subscription: Subscription,
}

impl ImportStudy {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> ImportStudy {
        let name = cx.new(|cx| {
            InputState::new(window, cx).placeholder_in_language(
                text::studies::NAME_OPTIONAL_TAKEN_FROM_THE_PGN,
                window,
                cx,
            )
        });
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(8)
                .placeholder("[Event \"…\"]\n1. e4 e5 2. Nf3 { The main idea } Nc6 (2... d6) *")
        });
        let subscription = cx.observe(&text, |_, _, cx| cx.notify());
        ImportStudy {
            name,
            text,
            error: None,
            saving: false,
            _subscription: subscription,
        }
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let text = self.text.read(cx).value().trim().to_string();
        let chapters = match import_chapters(&text) {
            Ok(chapters) => chapters,
            Err(problem) => {
                self.error = Some(problem.into());
                cx.notify();
                return;
            }
        };
        let library = StudiesPage::library(cx);
        let given = self.name.read(cx).value().trim().to_string();
        let name = if given.is_empty() {
            import_name(&chapters[0].1).unwrap_or_else(|| {
                library
                    .read(cx)
                    .fresh_name(text::studies::IMPORTED_STUDY.as_str())
            })
        } else {
            given
        };
        let answer = library.read(cx).command(StudyCommandFields::SaveChapters {
            name,
            chapters: chapters
                .iter()
                .map(|(name, pgn)| ChapterInput {
                    name: name.clone(),
                    pgn: pgn.clone(),
                })
                .collect(),
            id: None,
        });
        self.saving = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = answer.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(result) => {
                    this.saving = false;
                    library.update(cx, |library, cx| {
                        library.apply(&result);
                        cx.notify();
                    });
                    window.close_dialog(cx);
                    let id = result.id.unwrap_or_default();
                    window.push_notice(
                        widgets::action_notification(
                            Notice::success(text::studies::STUDY_IMPORTED),
                            "open-imported",
                            text::DROP_TO_OPEN.as_str(),
                            move |window, cx| StudiesPage::open(id.clone(), window, cx),
                        ),
                        cx,
                    );
                }
                Err(cause) => {
                    crate::log::write(Level::Warn, "studies", &format!("Import failed: {cause}"));
                    this.saving = false;
                    this.error = Some(cause);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

impl Render for ImportStudy {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.text.read(cx).value().trim().is_empty();
        v_flex()
            .gap(space::M)
            .child(
                div()
                    .text_size(font::LARGE)
                    .text_color(palette.text_muted)
                    .child(text::studies::PASTE_PGN_CHAPTERS),
            )
            .child(Input::new(&self.name).aria_label(text::studies::STUDY_NAME))
            .child(Textarea::new(&self.text).aria_label("PGN"))
            .child(widgets::dialog_footer(
                self.error
                    .as_ref()
                    .map(|error| ("import-study-error", text::said(error).into())),
                None,
                [
                    Button::new("import-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("import-run")
                        .primary()
                        .label(text::studies::IMPORT)
                        .disabled(empty || self.saving)
                        .on_click(cx.listener(|this, _, window, cx| this.run(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}
