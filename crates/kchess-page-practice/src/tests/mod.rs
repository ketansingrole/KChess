mod drills;
mod endgames;
mod guess;
mod repertoire;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use std::time::Duration;
mod mistakes;

use gpui_kit::Pixels;
use kchess_contracts::calls;
use kchess_contracts::types::{Library, RunKind, RunSaved, RunSummary};
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::page::PageTab as _;
use serde_json::json;

use super::{PracticePage, Tab};

pub(super) struct Practice {
    driver: PageWindow<PracticePage>,
}

impl Practice {
    pub(super) fn after(&mut self, time: Duration) {
        self.wait(time);
    }

    pub(super) fn tab(&mut self) -> Tab {
        self.read_with(|_, cx| Tab::stored(cx))
    }

    fn banner(&mut self) -> Option<(String, String)> {
        self.drawn(|window, _| {
            use gpui_kit::test::TestWindowExt as _;
            window.try_find("status-banner").map(|banner| {
                (
                    banner.label().unwrap_or_default().to_string(),
                    banner.description().unwrap_or_default().to_string(),
                )
            })
        })
    }

    fn actions(&mut self) -> Vec<crate::Action> {
        self.read_with(|page, cx| page.actions(cx))
    }
}

impl std::ops::Deref for Practice {
    type Target = PageWindow<PracticePage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Practice {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn size() -> gpui_kit::Size<Pixels> {
    gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1000.))
}

pub(super) fn summary(kind: RunKind, variant: &str, best: f64) -> RunSummary {
    serde_json::from_value(json!({
        "kind": kind, "best": { variant: { "score": best, "playedAt": 0 } },
        "recent": [], "total": 1,
    }))
    .expect("a summary")
}

pub(super) fn open(
    cx: &mut gpui_kit::TestAppContext,
    tab: Tab,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Practice {
    open_with(cx, tab, &Library::default(), script)
}

pub(super) fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    tab: Tab,
    library: &Library,
    script: impl FnOnce(&kchess_ui_app::scripted::Script),
) -> Practice {
    let (mut app, core) = Started::scripted(cx);
    core.answer::<calls::SetViewPreference>(())
        .on::<calls::RunSummary>(|call| Ok(summary(call.kind, "none", 0.)))
        .on::<calls::SaveRun>(|call| {
            Ok(RunSaved {
                summary: summary(call.run.kind, &call.run.variant, call.run.score),
                is_best: true,
            })
        });
    script(&core);
    app.with_window(|_, cx| {
        crate::studies::init(library, cx);
        tab.store(cx);
    });
    app.cx().run_until_parked();
    let mut driver = PageWindow::open(app, core, size(), PracticePage::new);
    driver.show();
    Practice { driver }
}

#[gpui_kit::test]
fn other_pages_open_practice_at_what_they_asked(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let mut app = kchess_ui_board::testing::Started::new(cx);
    let (page, shell) = app.with_window(|window, cx| {
        crate::studies::init(&Default::default(), cx);
        let page = cx.new(|cx| PracticePage::new(window, cx));
        let shell = std::rc::Rc::new(kchess_ui_nav::testing::OnlyPage::of(page.clone()));
        cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone()));
        (page, shell)
    });
    let tab = app.with_window(|window, cx| {
        super::open_tab(Tab::Knight, window, cx);
        Tab::stored(cx)
    });
    assert_eq!(tab, Tab::Knight);
    let (tab, guessing) = app.with_window(|window, cx| {
        super::guess_moves("1. e4 e5 *", None, window, cx);
        (Tab::stored(cx), page.read(cx).guess().is_some())
    });
    assert_eq!((tab, guessing), (Tab::Guess, true));

    let tab = app.with_window(|window, cx| {
        let positions = vec!["8/8/8/8/8/8/8/K6k w - - 0 1".to_string()];
        kchess_ui_nav::link::follow(Link::YourEndgames(positions), window, cx);
        Tab::stored(cx)
    });
    assert_eq!(tab, Tab::Endgames);
    let tab = app.with_window(|window, cx| {
        let query = kchess_contracts::types::InsightsQueryFields {
            account: "Nobody".into(),
            speed: None,
            rated: None,
            days: None,
            variant: None,
        };
        let tactic = kchess_contracts::types::MissedTactic::MissedFork;
        kchess_ui_nav::link::follow(Link::PractiseTactic { query, tactic }, window, cx);
        Tab::stored(cx)
    });
    assert_eq!(tab, Tab::Mistakes);

    let (tab, opening, study) = app.with_window(|window, cx| {
        let choice = kchess_contracts::types::OpeningChoice {
            name: "Sicilian Defense".into(),
            moves: vec!["e2e4".into(), "c7c5".into()],
        };
        kchess_ui_nav::link::follow(Link::TrainOpening(choice), window, cx);
        let prefs = crate::prefs::get(cx);
        (
            Tab::stored(cx),
            prefs.repertoire_opening.clone().map(|choice| choice.name),
            prefs.repertoire_study.clone(),
        )
    });
    assert_eq!(tab, Tab::Openings);
    assert_eq!(opening.as_deref(), Some("Sicilian Defense"));
    assert_eq!(study.map(|study| json!(study)), Some(json!("opening")));
    let opened = shell.opened.borrow();
    assert_eq!(
        opened[..2],
        [
            "Practice",
            r#"Practice:GuessMoves { pgn: "1. e4 e5 *", side: None }"#
        ]
    );
    assert!(
        opened[2].starts_with("Practice:YourEndgames("),
        "{opened:?}"
    );
    assert!(
        opened[3].starts_with("Practice:PractiseTactic {"),
        "{opened:?}"
    );
    assert!(
        opened[4].starts_with("Practice:TrainOpening("),
        "{opened:?}"
    );
    drop(opened);
    let places = app.with_window(|_, cx| PracticePage::places(cx).len());
    assert_eq!(places, Tab::ALL.len());
}

#[gpui_kit::test]
fn the_tab_bar_switches_and_keeps_the_tab(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, Tab::Colors, |_| {});
    assert_eq!(page.tab(), Tab::Colors);
    assert!(!page.read_with(|page, cx| page.zen(cx)));
    for (index, tab) in Tab::ALL.iter().enumerate().take(4) {
        page.click(("practice-tabs", index));
        assert_eq!(page.tab(), *tab);
        assert_eq!(
            page.read_with(|page, cx| page.zen(cx)),
            *tab != Tab::Colors,
            "{tab:?}"
        );
        assert!(page.actions().is_empty());
    }
}
