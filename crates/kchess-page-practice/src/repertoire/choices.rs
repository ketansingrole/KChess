use super::{Choices, Repertoire, Sources, at_a_rating, check, player_names, your_games};
use crate::studies::StudyHandle;
use crate::widgets::Choice;
use gpui_kit::*;
use kchess_contracts::types::{RepertoireChapter, RepertoireStudy, Study, StudyChapter as Chapter};
use kchess_ui::text;
use kchess_ui_board::game::OpeningChoice;
use shakmaty::Color;

impl Repertoire {
    pub(super) fn studies_of(cx: &App) -> Vec<Study> {
        cx.global::<StudyHandle>().0.read(cx).items().to_vec()
    }

    pub(super) fn opening(cx: &App) -> Option<OpeningChoice> {
        crate::prefs::get(cx).repertoire_opening.clone()
    }

    pub(super) fn color(cx: &App) -> Color {
        crate::prefs::get(cx)
            .repertoire_color
            .map_or(Color::White, Color::from)
    }

    #[doc(hidden)]
    pub fn check_against_databases(&self, window: &mut Window, cx: &mut App) {
        let steps = check::steps(&self.roots, Self::color(cx));
        check::open(steps, self.target(cx), window, cx);
    }

    #[doc(hidden)]
    pub fn check_against_your_games(&self, window: &mut Window, cx: &mut App) {
        let steps = check::every_step(&self.roots);
        let whose = your_games::Whose::Yours;
        your_games::open(steps, self.target(cx), Self::color(cx), whose, window, cx);
    }

    #[doc(hidden)]
    pub fn check_against_player(
        &self,
        database: String,
        name: String,
        window: &mut Window,
        cx: &mut App,
    ) {
        let steps = check::every_step(&self.roots);
        let whose = your_games::Whose::Player { database, name };
        your_games::open(steps, self.target(cx), Self::color(cx), whose, window, cx);
    }

    #[doc(hidden)]
    pub fn check_against_a_rating(&self, window: &mut Window, cx: &mut App) {
        let steps = check::every_step(&self.roots);
        at_a_rating::open(steps, self.target(cx), Self::color(cx), window, cx);
    }

    fn target(&self, cx: &App) -> check::Target {
        let chapters = match self.chapter(cx) {
            Some(chapter) => vec![chapter.clone()],
            None => self
                .study(cx)
                .map(|study| study.chapters.clone())
                .unwrap_or_default(),
        };
        check::Target {
            study: Self::study_id(cx),
            chapters,
        }
    }

    pub(super) fn databases(cx: &App) -> Sources {
        use kchess_contracts::types::DatabaseSource;
        let handle = cx
            .global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .clone();
        let databases = handle.read(cx).databases(cx);
        let players: Vec<(&str, &str, &str)> = databases
            .iter()
            .filter(|database| database.source == DatabaseSource::Player)
            .filter_map(|database| {
                let player = database.player.as_ref()?;
                Some((
                    database.id.as_str(),
                    player.username.as_str(),
                    database.name.as_str(),
                ))
            })
            .collect();
        let players = player_names(&players);
        (
            databases
                .iter()
                .any(|database| database.source != DatabaseSource::Own),
            databases
                .iter()
                .any(|database| database.source == DatabaseSource::Own),
            players,
        )
    }

    fn study_id(cx: &App) -> String {
        crate::prefs::get(cx)
            .repertoire_study
            .as_ref()
            .map(|study| study.as_str().to_owned())
            .unwrap_or_default()
    }

    fn chapter_id(cx: &App) -> String {
        crate::prefs::get(cx)
            .repertoire_chapter
            .as_ref()
            .unwrap_or(&RepertoireChapter::All)
            .as_str()
            .to_owned()
    }

    pub(super) fn drills_opening(cx: &App) -> bool {
        crate::prefs::get(cx).repertoire_study == Some(RepertoireStudy::Opening)
            && Self::opening(cx).is_some()
    }

    pub(super) fn study(&self, cx: &App) -> Option<&Study> {
        let id = Self::study_id(cx);
        self.studies.iter().find(|study| study.id == id)
    }

    pub(super) fn chapter(&self, cx: &App) -> Option<&Chapter> {
        let id = Self::chapter_id(cx);
        self.study(cx)?
            .chapters
            .iter()
            .find(|chapter| chapter.id == id)
    }

    pub(super) fn miss_key(&self, cx: &App) -> String {
        let color = kchess_domain::color::name(Self::color(cx));
        match Self::opening(cx).filter(|_| Self::drills_opening(cx)) {
            Some(opening) => format!(
                "opening:{}:{color}",
                opening.name.chars().take(180).collect::<String>()
            ),
            None => format!("{}:{color}", Self::study_id(cx)),
        }
    }

    pub(super) fn choices(cx: &App) -> Choices {
        let study = Self::study_id(cx);
        Choices {
            edited: cx
                .global::<StudyHandle>()
                .0
                .read(cx)
                .study(&study)
                .map(|study| study.updated_at.clone()),
            study,
            chapter: Self::chapter_id(cx),
            color: Self::color(cx),
            opening: Self::opening(cx),
        }
    }

    pub(super) fn follow_choices(&mut self, cx: &mut Context<Self>) {
        if self.built_for.as_ref() != Some(&Self::choices(cx)) {
            self.refresh_selects_soon(cx);
            self.rebuild(cx);
            cx.notify();
        }
    }

    pub(super) fn refresh_selects_soon(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.stale_selects, true) {
            return;
        }
        kchess_ui::with_window(cx, |this, window, cx| {
            this.stale_selects = false;
            this.refresh_selects(window, cx);
        });
    }

    pub(super) fn refresh_selects(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let choice = |value: &str, label: String| Choice {
            value: value.to_string().into(),
            label: label.into(),
        };
        let mut studies: Vec<Choice> = Self::opening(cx)
            .map(|opening| choice(RepertoireStudy::Opening.as_str(), opening.name))
            .into_iter()
            .collect();
        studies.extend(
            self.studies
                .iter()
                .map(|study| choice(&study.id, study.name.clone())),
        );
        let chosen = SharedString::from(Self::study_id(cx));
        self.study_select.update(cx, |state, cx| {
            state.set_items(studies, window, cx);
            state.set_selected_value(&chosen, window, cx);
        });

        let mut chapters = vec![choice(
            RepertoireChapter::All.as_str(),
            text::practice::ALL_CHAPTERS.into(),
        )];
        if let Some(study) = self.study(cx) {
            chapters.extend(study.chapters.iter().enumerate().map(|(index, chapter)| {
                choice(&chapter.id, format!("{}. {}", index + 1, chapter.name))
            }));
        }
        let chosen = SharedString::from(
            self.chapter(cx)
                .map_or(RepertoireChapter::All.as_str().to_owned(), |chapter| {
                    chapter.id.clone()
                }),
        );
        self.chapter_select.update(cx, |state, cx| {
            state.set_items(chapters, window, cx);
            state.set_selected_value(&chosen, window, cx);
        });
    }
}
