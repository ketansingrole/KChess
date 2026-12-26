use kchess_contracts::calls;
use kchess_ui::space;
use kchess_ui::text;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use kchess_contracts::Level;
use kchess_contracts::types::{EndgameGoal, RunKind, SlippedTo, YourEndgame, YourEndgames};
use kchess_ui::direction::h_flex;
use kchess_ui_app::runs::Records;

use super::courses::{self, Course, TrainerEvent, card, finished};
use super::endgame_drills::{EndgameDrills, GROUPS, Group};
use super::lesson::Lesson;
use crate::core::AppCore;
use crate::theme::Palette;
use crate::widgets;
use kchess_contracts::types::EndgameView;
use kchess_domain::color::Color;
use kchess_domain::training::endgames::group;
use kchess_domain::training::lessons::ENDGAME_GROUPS;
use kchess_ui::icon;
use kchess_ui_nav::play_layout::{Measured, PAGE_TOP, side_padding};

const WINS: Group = (group::WINS_LET_GO, text::practice::WINS_LET_GO);
const DRAWS: Group = (group::DRAWS_LET_GO, text::practice::DRAWS_LET_GO);

pub(crate) use kchess_domain::training::endgames::EndgameDrill as Drill;

pub(crate) fn drills() -> &'static [Drill] {
    &kchess_domain::training::data::data().endgame_drills
}

fn endgame_course(id: &str) -> Option<&'static Course> {
    courses::in_groups(&ENDGAME_GROUPS)
        .into_iter()
        .find(|course| course.id == id)
}

pub(crate) fn your_drill(endgame: &YourEndgame) -> Drill {
    let dots = if endgame.side == Color::White {
        "."
    } else {
        "..."
    };
    let outcome = match (endgame.goal, endgame.became) {
        (EndgameGoal::Win, SlippedTo::Draw) => text::practice::ONLY_DRAWS,
        _ => text::practice::LOSES,
    };
    Drill {
        id: format!("own:{}", endgame.fen),
        title: endgame.material.clone(),
        group: match endgame.goal {
            EndgameGoal::Win => WINS,
            EndgameGoal::Draw => DRAWS,
        }
        .0
        .to_string(),
        fen: endgame.fen.clone(),
        player: endgame.side,
        goal: endgame.goal,
        level: endgame.date.clone().unwrap_or_default(),
        idea: text::practice::against_you_played_here_which(
            &endgame.opponent,
            endgame.number,
            dots,
            &endgame.san,
            outcome,
        ),
    }
}

pub(crate) struct Endgames {
    lessons: Records,
    drill_summary: Records,
    drills: Option<Entity<EndgameDrills>>,
    yours: Option<YourEndgames>,
    your_drills: Option<Entity<EndgameDrills>>,
    due: Vec<String>,
    due_drills: Option<Entity<EndgameDrills>>,
    opened_on: Vec<String>,
    own: bool,
    reads: crate::loading::Epoch,
    _subscriptions: Vec<Subscription>,
    lesson: Option<Entity<Lesson>>,
    area: Measured,
    child_subscription: Option<Subscription>,
}

impl Endgames {
    pub(crate) fn new(cx: &mut Context<Self>) -> Endgames {
        crate::prefs::observe(cx, |prefs| prefs.endgame_view.clone());
        let databases = cx
            .global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .clone();
        let subscriptions = vec![
            cx.observe(&databases, |this, _, cx| {
                let own = Self::has_own(cx);
                if own != this.own {
                    this.own = own;
                    this.load(cx);
                    cx.notify();
                }
            }),
            cx.observe_global::<crate::prefs::Preferences>(|_, cx| {
                kchess_ui::with_window(cx, Self::make_view);
            }),
        ];
        let mut hub = Endgames {
            lessons: Records::default(),
            drill_summary: Records::default(),
            drills: None,
            yours: None,
            your_drills: None,
            due: Vec::new(),
            due_drills: None,
            opened_on: Vec::new(),
            own: Self::has_own(cx),
            reads: crate::loading::Epoch::default(),
            _subscriptions: subscriptions,
            lesson: None,
            area: Measured::default(),
            child_subscription: None,
        };
        hub.load(cx);
        kchess_ui::with_window(cx, Self::make_view);
        hub
    }

    fn has_own(cx: &App) -> bool {
        use kchess_contracts::types::DatabaseSource;
        cx.global::<kchess_ui_data::game_db::GameDbHandle>()
            .0
            .read(cx)
            .databases(cx)
            .iter()
            .any(|database| database.source == DatabaseSource::Own)
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let core = cx.global::<AppCore>().clone();
        let read = self.reads.start();
        if self.own {
            let yours = core.lookup(calls::GameDbYourEndgames {});
            let task = cx.spawn(async move |this, cx| match yours.await {
                Ok(yours) => {
                    this.update(cx, |this, cx| {
                        if !this.reads.is_current(read) {
                            return;
                        }
                        this.yours = Some(yours);
                        kchess_ui::with_window(cx, Self::make_view);
                        cx.notify();
                    })
                    .ok();
                }
                Err(cause) => crate::log::write(
                    Level::Warn,
                    "endgame-training",
                    &format!("Could not look through your endgames: {}", cause.message),
                ),
            });
            self.reads.hold(task);
        }
        let schedule = core.lookup(calls::RunSchedule {
            kind: RunKind::Endgame,
        });
        let task = cx.spawn(async move |this, cx| match schedule.await {
            Ok(cards) => {
                let now = kchess_games::now_ms() as f64;
                this.update(cx, |this, cx| {
                    if !this.reads.is_current(read) {
                        return;
                    }
                    this.due = cards
                        .into_iter()
                        .filter(|card| card.card.is_due(now))
                        .map(|card| card.variant)
                        .collect();
                    kchess_ui::with_window(cx, Self::make_view);
                    cx.notify();
                })
                .ok();
            }
            Err(cause) => crate::log::write(
                Level::Warn,
                "endgame-training",
                &format!("Could not load the missed endgames: {}", cause.message),
            ),
        });
        self.reads.hold(task);
        self.lessons.load(
            RunKind::Lesson,
            "endgame-training",
            |this: &mut Self| &mut this.lessons,
            cx,
        );
        self.drill_summary.load(
            RunKind::Endgame,
            "endgame-training",
            |this: &mut Self| &mut this.drill_summary,
            cx,
        );
    }

    pub(crate) fn shown_lesson(&self, cx: &App) -> Option<Entity<Lesson>> {
        let view = Self::view(cx);
        self.lesson.clone().filter(
            |lesson| matches!(&view, EndgameView::Course(id) if id == lesson.read(cx).course_id()),
        )
    }

    pub(crate) fn shown_drills(&self, cx: &App) -> Option<Entity<EndgameDrills>> {
        match Self::view(cx) {
            EndgameView::Drills => self.drills.clone(),
            EndgameView::Yours => self.your_drills.clone(),
            EndgameView::Due => self.due_drills.clone(),
            EndgameView::Courses | EndgameView::Course(_) => None,
        }
    }

    fn view(cx: &App) -> EndgameView {
        crate::prefs::get(cx)
            .endgame_view
            .clone()
            .unwrap_or(EndgameView::Courses)
    }

    fn show(view: EndgameView, cx: &mut App) {
        crate::prefs::set(cx, crate::prefs::ViewPreference::EndgameView(Some(view)));
    }

    fn open(view: &str, cx: &mut App) {
        Self::show(EndgameView::from(view.to_owned()), cx);
    }

    fn course_shown(view: &EndgameView) -> Option<&'static Course> {
        match view {
            EndgameView::Course(id) => endgame_course(id),
            _ => None,
        }
    }

    fn make_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = Self::view(cx);
        if let Some(course) = Self::course_shown(&view) {
            let current = self
                .lesson
                .as_ref()
                .is_some_and(|lesson| lesson.read(cx).course_id() == course.id);
            if !current {
                let summary = self.lessons.summary().cloned();
                let lesson = cx.new(|cx| Lesson::new(course.clone(), summary, window, cx));
                self.child_subscription = Some(cx.subscribe(&lesson, Self::on_event));
                self.lesson = Some(lesson);
            }
            return;
        }
        if view == EndgameView::Yours && self.your_drills.is_none() {
            let Some(yours) = self
                .yours
                .as_ref()
                .filter(|yours| yours.tables && !yours.endgames.is_empty())
            else {
                return;
            };
            let only: Vec<Drill> = yours
                .endgames
                .iter()
                .filter(|endgame| self.opened_on.contains(&endgame.fen))
                .map(your_drill)
                .collect();
            let set: Vec<Drill> = if only.is_empty() {
                yours.endgames.iter().map(your_drill).collect()
            } else {
                only
            };
            let drills = cx.new(|cx| EndgameDrills::of(set, vec![WINS, DRAWS], window, cx));
            self.child_subscription = Some(cx.subscribe(&drills, Self::on_event));
            self.your_drills = Some(drills);
        }
        if view == EndgameView::Due {
            let set = self.due_drills();
            if let Some(drills) = &self.due_drills {
                return drills.update(cx, |drills, cx| drills.add(set, cx));
            }
            if set.is_empty() {
                return;
            }
            let groups = GROUPS.into_iter().chain([WINS, DRAWS]).collect();
            let drills = cx.new(|cx| EndgameDrills::of(set, groups, window, cx));
            self.child_subscription = Some(cx.subscribe(&drills, Self::on_event));
            self.due_drills = Some(drills);
        }
        if view == EndgameView::Drills && self.drills.is_none() {
            let drills = cx.new(|cx| EndgameDrills::new(window, cx));
            self.child_subscription = Some(cx.subscribe(&drills, Self::on_event));
            self.drills = Some(drills);
        }
    }

    pub(crate) fn show_due(&mut self, cx: &mut Context<Self>) {
        Self::show(EndgameView::Due, cx);
        self.due_drills = None;
        self.lesson = None;
        self.child_subscription = None;
        self.load(cx);
        kchess_ui::with_window(cx, Self::make_view);
        cx.notify();
    }

    pub(crate) fn show_yours(&mut self, positions: Vec<String>, cx: &mut Context<Self>) {
        Self::show(EndgameView::Yours, cx);
        self.opened_on = positions;
        self.your_drills = None;
        self.lesson = None;
        self.child_subscription = None;
        kchess_ui::with_window(cx, Self::make_view);
        cx.notify();
    }

    fn due_drills(&self) -> Vec<Drill> {
        let yours: Vec<Drill> = self
            .yours
            .iter()
            .flat_map(|yours| yours.endgames.iter().map(your_drill))
            .collect();
        self.due
            .iter()
            .filter_map(|id| {
                drills()
                    .iter()
                    .chain(&yours)
                    .find(|drill| drill.id == *id)
                    .cloned()
            })
            .collect()
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        Self::show(EndgameView::Courses, cx);
        self.drills = None;
        self.your_drills = None;
        self.due_drills = None;
        self.opened_on.clear();
        self.lesson = None;
        self.child_subscription = None;
        self.load(cx);
        cx.notify();
    }

    fn on_event<V>(&mut self, _: Entity<V>, event: &TrainerEvent, cx: &mut Context<Self>) {
        match event {
            TrainerEvent::Back => self.back(cx),
            TrainerEvent::Saved(summary) => {
                self.lessons.adopt(summary.clone());
                cx.notify();
            }
        }
    }

    fn render_no_tables(&self, window: &Window, palette: &Palette) -> AnyElement {
        div()
            .id("your-endgames")
            .test_support()
            .size_full()
            .px(side_padding(window))
            .pt(PAGE_TOP)
            .child(
                widgets::card(palette).child(
                    widgets::empty_state(
                        icon("history"),
                        text::practice::YOUR_ENDGAMES,
                        SharedString::new_static(
                            text::practice::THE_ENDGAME_TABLEBASES_FIND_THE_ENDGAMES.as_str(),
                        ),
                        palette,
                    )
                    .py(space::XXXL)
                    .child(
                        h_flex()
                            .gap(space::S)
                            .child(
                                Button::new("your-endgames-back")
                                    .outline()
                                    .label(text::practice::ALL_COURSES)
                                    .on_click(|_, window, cx| {
                                        Self::show(EndgameView::Courses, cx);
                                        window.refresh();
                                    }),
                            )
                            .child(
                                Button::new("your-endgames-tablebases")
                                    .primary()
                                    .label(text::practice::GET_THE_TABLEBASES)
                                    .on_click(|_, window, cx| {
                                        kchess_ui_nav::shell::open_settings(
                                            kchess_ui_nav::sections::Section::Storage,
                                            window,
                                            cx,
                                        )
                                    }),
                            ),
                    ),
                ),
            )
            .into_any_element()
    }

    fn drill_cards(&self, card_width: Pixels, palette: &Palette) -> Vec<AnyElement> {
        let done = drills()
            .iter()
            .filter(|drill| finished(self.drill_summary.summary(), &drill.id))
            .count();
        let mut cards = vec![
            card(
                EndgameView::Drills.as_str(),
                icon("chess-king"),
                text::practice::ENDGAME_DRILLS.into(),
                text::practice::WIN_OR_HOLD_AGAINST_STOCKFISH.into(),
                Some((done, drills().len())),
                card_width,
                Self::open,
                palette,
            )
            .into_any_element(),
        ];
        if let Some(yours) = self.yours.as_ref().filter(|_| self.own)
            && (!yours.tables || !yours.endgames.is_empty())
        {
            let done = yours
                .endgames
                .iter()
                .filter(|endgame| finished(self.drill_summary.summary(), &your_drill(endgame).id))
                .count();
            cards.push(
                card(
                    EndgameView::Yours.as_str(),
                    icon("history"),
                    text::practice::YOUR_ENDGAMES.into(),
                    if yours.tables {
                        text::practice::WIN_OR_HOLD_WHAT_YOUR_GAMES.into()
                    } else {
                        text::practice::NEEDS_THE_ENDGAME_TABLEBASES.into()
                    },
                    yours.tables.then_some((done, yours.endgames.len())),
                    card_width,
                    Self::open,
                    palette,
                )
                .into_any_element(),
            );
        }
        let due = self.due_drills().len();
        if due > 0 {
            cards.insert(
                0,
                card(
                    EndgameView::Due.as_str(),
                    icon("refresh-cw"),
                    text::MISSED_ENDGAMES.into(),
                    text::practice::due_again(text::Count::from(due)),
                    None,
                    card_width,
                    Self::open,
                    palette,
                )
                .into_any_element(),
            );
        }
        cards
    }

    fn render_courses(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> AnyElement {
        courses::page("endgame-courses", &self.area, window, cx, |columns| {
            let mut sections = courses::course_groups(
                &ENDGAME_GROUPS,
                self.lessons.summary(),
                columns,
                Self::open,
                palette,
            );
            let cards = self.drill_cards(columns.card_width, palette);
            sections.push(courses::group(
                text::practice::DRILLS.as_str(),
                cards,
                columns,
                palette,
            ));
            sections
        })
    }
}

impl Render for Endgames {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let view = Self::view(cx);
        if let Some(course) = Self::course_shown(&view)
            && let Some(lesson) = self
                .lesson
                .as_ref()
                .filter(|lesson| lesson.read(cx).course_id() == course.id)
        {
            return div().size_full().child(lesson.clone()).into_any_element();
        }
        if view == EndgameView::Yours
            && let Some(yours) = &self.yours
        {
            if !yours.tables {
                return self.render_no_tables(window, &palette);
            }
            if !yours.endgames.is_empty()
                && let Some(drills) = self.your_drills.clone()
            {
                return div().size_full().child(drills).into_any_element();
            }
        }
        let made = match view {
            EndgameView::Due => self.due_drills.clone(),
            EndgameView::Drills => self.drills.clone(),
            EndgameView::Courses | EndgameView::Yours | EndgameView::Course(_) => None,
        };
        if let Some(drills) = made {
            return div().size_full().child(drills).into_any_element();
        }
        self.render_courses(window, cx, &palette)
    }
}

#[cfg(test)]
mod tests {
    use super::drills;
    use crate::courses::courses;

    #[test]
    fn your_endgames_drill_keeps_its_id_when_its_game_is_numbered_afresh() {
        use kchess_contracts::types::YourEndgame;
        let endgame = YourEndgame {
            game: "41".into(),
            fen: "8/8/8/8/8/8/1k6/R3K3 w - - 0 1".into(),
            side: kchess_domain::color::Color::White,
            goal: kchess_contracts::types::EndgameGoal::Win,
            san: "Ra2+".into(),
            became: kchess_contracts::types::SlippedTo::Draw,
            material: "KR vs K".into(),
            number: 1,
            opponent: "Bob".into(),
            date: None,
        };
        let renumbered = YourEndgame {
            game: "97".into(),
            ..endgame.clone()
        };
        let elsewhere = YourEndgame {
            fen: "8/8/8/8/8/2k5/8/1Q2K3 w - - 0 1".into(),
            ..endgame.clone()
        };
        assert_eq!(
            super::your_drill(&renumbered).id,
            super::your_drill(&endgame).id
        );
        assert_ne!(
            super::your_drill(&elsewhere).id,
            super::your_drill(&endgame).id
        );
    }

    #[test]
    fn the_shared_courses_and_drills_load() {
        assert!(!drills().is_empty() && !courses().is_empty());
        assert!(courses().iter().all(|course| !course.chapters.is_empty()));
        assert!(
            courses()
                .iter()
                .flat_map(|course| &course.chapters)
                .all(|chapter| !chapter.steps.is_empty())
        );
    }

    #[test]
    fn the_hint_of_your_endgame_says_its_outcome_in_the_chosen_language() {
        use kchess_ui::text::{Language, use_language_on_this_thread};
        let slipped = |became| {
            super::your_drill(&kchess_contracts::types::YourEndgame {
                game: "41".into(),
                fen: "8/8/8/8/8/8/1k6/R3K3 w - - 0 1".into(),
                side: kchess_domain::color::Color::White,
                goal: kchess_contracts::types::EndgameGoal::Win,
                san: "Ra2+".into(),
                became,
                material: "KR vs K".into(),
                number: 1,
                opponent: "Bob".into(),
                date: None,
            })
            .idea
        };
        use_language_on_this_thread(Some(Language::German));
        let (lost, drawn) = (
            slipped(kchess_contracts::types::SlippedTo::Loss),
            slipped(kchess_contracts::types::SlippedTo::Draw),
        );
        use_language_on_this_thread(None);
        assert_eq!(
            lost,
            "Gegen Bob hast du hier 1. Ra2+ gespielt, was verliert."
        );
        assert_eq!(
            drawn,
            "Gegen Bob hast du hier 1. Ra2+ gespielt, was nur Remis ist."
        );
    }
}
