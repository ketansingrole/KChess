use gpui_kit::ElementId;
use gpui_kit::test::TestWindowExt as _;
use kchess_contracts::types::{
    DescriptionBlock, OpeningDescription, PopularityMonth, PositionLookup, PositionLookupKind,
    SavedLookup,
};
use kchess_contracts::{ErrorKind, calls};
use kchess_ui_app::fixtures::{hold_accounts, signed_in};
use kchess_ui_board::analysis::Open;
use kchess_ui_board::testing::{PageWindow, RecordingBoard, Started};
use kchess_ui_nav::link::Link;

use super::{Action, OpeningChoice, OpeningsPage};

const KIESERITZKY: &str = "King's Gambit Accepted: Kieseritzky Gambit";

const KIESERITZKY_LINE: [&str; 9] = [
    "e2e4", "e7e5", "f2f4", "e5f4", "g1f3", "g7g5", "h2h4", "g5g4", "f3e5",
];

fn description() -> OpeningDescription {
    OpeningDescription {
        title: "Kieseritzky Gambit".into(),
        url: "https://en.wikibooks.org/wiki/Chess_Opening_Theory".into(),
        blocks: vec![
            DescriptionBlock {
                heading: false,
                text: "White gives a pawn for quick play.".into(),
            },
            DescriptionBlock {
                heading: true,
                text: "History".into(),
            },
        ],
        fetched_at: 0,
    }
}

fn year() -> Vec<PopularityMonth> {
    (1..=12)
        .map(|month| PopularityMonth {
            month: format!("2025-{month:02}"),
            share: 0.1,
            games: 100,
        })
        .collect()
}

struct Openings {
    driver: PageWindow<OpeningsPage>,
    board: RecordingBoard,
}

impl std::ops::Deref for Openings {
    type Target = PageWindow<OpeningsPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Openings {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Openings {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::OpeningDescription>(Some(description()))
        .answer::<calls::OpeningPopularity>(year());
    app.cx().run_until_parked();
    let board = app.with_window(|_, cx| RecordingBoard::install(cx));
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(1600.));
    let driver = PageWindow::open(app, script, size, OpeningsPage::new);
    let mut openings = Openings { driver, board };
    openings.show();
    openings
}

fn no_games() -> PositionLookup {
    PositionLookup {
        saved: SavedLookup {
            kind: PositionLookupKind::Opening,
            fen: super::STANDARD_FEN.into(),
            fetched_at: 0,
            total: Some(0),
            opening: None,
            category: None,
            dtz: None,
            games: None,
            moves: Vec::new(),
        },
        cached: false,
        stale: false,
        message: None,
    }
}

impl Openings {
    fn lookups(&self) -> [usize; 3] {
        [
            self.script.count::<calls::PositionLookup>(),
            self.script.count::<calls::OpeningPopularity>(),
            self.script.count::<calls::OpeningDescription>(),
        ]
    }

    fn type_text(&mut self, text: &str) {
        self.drawn(|window, cx| window.input(text, cx));
        self.wait(std::time::Duration::from_millis(200));
    }

    fn reveal(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        for step in (0..40).map(|_| -300.).chain((0..80).map(|_| 300.)) {
            if self.visible(id.clone()) {
                return;
            }
            self.drawn(|window, cx| {
                let by = gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(step));
                window.scroll("openings", gpui_kit::ScrollDelta::Pixels(by), cx);
            });
        }
        panic!("{id:?} never came into view");
    }

    fn open_kieseritzky(&mut self) {
        self.click_label("Search openings");
        self.type_text("kieseritzky");
        self.click(format!("result-{KIESERITZKY}"));
        assert_eq!(self.label("opening-title").as_deref(), Some(KIESERITZKY));
    }
}

#[gpui_kit::test]
fn a_search_opens_a_line_that_steps_back_and_is_described(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings.open_kieseritzky();
    assert_eq!(
        openings.label(("opening-move", 0usize)).as_deref(),
        Some("e4")
    );
    assert_eq!(
        openings.label(("opening-move", 8usize)).as_deref(),
        Some("Ne5")
    );
    let asked = openings.script.calls::<calls::OpeningDescription>();
    assert_eq!(
        asked.last().expect("a description asked")[0],
        serde_json::json!(KIESERITZKY_LINE)
    );
    assert!(openings.visible("description-more"));
    assert_eq!(openings.read(|page| page.popularity_months), 12);
    assert_eq!(openings.read(|page| page.popularity_san.clone()), "Ne5");

    openings.click(("opening-move", 2usize));
    assert_eq!(
        openings.label("opening-title").as_deref(),
        Some("King's Gambit")
    );
    assert!(!openings.visible(("opening-move", 3usize)));
    assert_eq!(openings.read(|page| page.popularity_san.clone()), "f4");

    openings.on_page(|page, window, cx| page.act(Action::AllOpenings, window, cx));
    assert!(!openings.visible("opening-title"));
    assert!(!openings.visible(format!("result-{KIESERITZKY}")));
}

#[gpui_kit::test]
fn a_typed_move_the_position_cannot_take_is_refused(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings.open_kieseritzky();
    openings.click_label("Enter a chess move in SAN or UCI");
    openings.type_text("Ka8");
    openings.press("enter");
    assert_eq!(
        openings.label("move-box-message").as_deref(),
        Some("Enter a legal move, such as Nf3 or g1f3")
    );
    assert!(!openings.visible(("opening-move", 9usize)));

    openings.click_label("Enter a chess move in SAN or UCI");
    openings.press("secondary-a");
    openings.type_text("Nf6");
    openings.press("enter");
    assert_eq!(
        openings.label(("opening-move", 9usize)).as_deref(),
        Some("Nf6")
    );
}

#[gpui_kit::test]
fn the_openings_just_seen_are_listed_and_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    assert!(!openings.visible(format!("recent-{KIESERITZKY}")));
    openings.open_kieseritzky();
    openings.click(("opening-move", 2usize));
    openings.on_page(|page, window, cx| page.act(Action::AllOpenings, window, cx));
    assert!(openings.visible("recent-King's Gambit"));
    assert!(openings.visible(format!("recent-{KIESERITZKY}")));
    let recent: Vec<String> = openings.read_with(|_, cx| {
        OpeningsPage::recent(cx)
            .into_iter()
            .map(|choice| choice.name)
            .collect()
    });
    assert_eq!(recent, ["King's Gambit", KIESERITZKY]);

    openings.remake();
    assert!(openings.visible("recent-King's Gambit"));
    openings.click(format!("recent-{KIESERITZKY}"));
    assert_eq!(
        openings.label("opening-title").as_deref(),
        Some(KIESERITZKY)
    );
}

#[gpui_kit::test]
fn a_line_is_trained_analysed_and_drilled_with_puzzles(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings.reveal("train-Sicilian Defense");
    openings.click("train-Sicilian Defense");
    openings.open_kieseritzky();
    openings.click(("opening-move", 2usize));
    openings.click("train-line");
    openings.click("train-puzzles");
    openings.click("analyse-line");
    let line = |moves: &[&str]| moves.iter().map(|uci| uci.to_string()).collect::<Vec<_>>();
    assert_eq!(
        openings.opened(),
        [
            format!(
                "Practice:{:?}",
                Link::TrainOpening(OpeningChoice {
                    name: "Sicilian Defense".into(),
                    moves: line(&["e2e4", "c7c5"]),
                })
            ),
            format!(
                "Practice:{:?}",
                Link::TrainOpening(OpeningChoice {
                    name: "King's Gambit".into(),
                    moves: line(&KIESERITZKY_LINE[..3]),
                })
            ),
            format!("Puzzles:{:?}", Link::OpeningPuzzles("King's Gambit".into())),
        ]
    );
    assert_eq!(
        *openings.board.opened(),
        [Open::Line(line(&KIESERITZKY_LINE[..3]))]
    );
}

#[gpui_kit::test]
fn a_line_whose_lookups_fail_is_shown_without_them(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings
        .script
        .fail::<calls::OpeningDescription>("Wikibooks is unreachable.")
        .fail::<calls::OpeningPopularity>("Lichess is unreachable.")
        .fail::<calls::PositionLookup>("Lichess is unreachable.");
    openings
        .app
        .with_window(|_, cx| hold_accounts(signed_in(&["alice"]), cx));
    openings.open_kieseritzky();
    assert!(openings.visible(("opening-move", 8usize)));
    assert!(!openings.visible("description-more"));
    assert_eq!(openings.read(|page| page.popularity_months), 0);
    openings.wait(std::time::Duration::from_secs(1));
    assert!(openings.visible("explorer-retry"));
    let looked = openings.script.count::<calls::PositionLookup>();
    assert!(looked > 0);
    openings.click("explorer-retry");
    assert!(openings.script.count::<calls::PositionLookup>() > looked);

    openings
        .script
        .answer::<calls::OpeningDescription>(Some(description()))
        .answer::<calls::OpeningPopularity>(year()[..6].to_vec());
    openings.click(("opening-move", 2usize));
    assert!(openings.visible("description-more"));
    assert_eq!(openings.read(|page| page.popularity_months), 0);
}

#[gpui_kit::test]
fn leaving_a_line_cancels_its_popularity_in_the_core(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::AppContext as _;
    let unreachable = Some("http://127.0.0.1:9".to_string());
    let mut app = Started::with_lichess(cx, unreachable);
    let page = app.with_window(|window, cx| cx.new(|cx| OpeningsPage::new(window, cx)));
    let popularity = app.with_window(|_, cx| {
        cx.global::<super::AppCore>()
            .bridge
            .hold(<calls::OpeningPopularity as kchess_contracts::calls::CoreCall>::METHOD)
    });
    let mut show = |moves: &[&str]| {
        let moves = Some(moves.iter().map(ToString::to_string).collect());
        app.with_window(|window, cx| {
            page.update(cx, |page, cx| page.show_line(moves, window, cx));
        });
        app.wait_for(
            "only the shown line's popularity to be asked for",
            |_, _| popularity.held() == 1,
        );
    };
    show(&["e2e4"]);
    show(&["e2e4", "e7e5"]);
    app.with_window(|window, cx| {
        page.update(cx, |page, cx| page.show_line(None, window, cx));
    });
    app.wait_for("the closed line's popularity to be cancelled", |_, _| {
        popularity.held() == 0
    });
}

impl Openings {
    fn remake(&mut self) {
        self.reopen(None, OpeningsPage::new);
        self.show();
    }
}

#[gpui_kit::test]
fn a_line_left_unanswered_fills_in_once_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings
        .script
        .fail_as::<calls::OpeningDescription>(ErrorKind::Offline)
        .fail_as::<calls::OpeningPopularity>(ErrorKind::TimedOut)
        .fail_as::<calls::PositionLookup>(ErrorKind::Unavailable);
    openings.open_kieseritzky();
    openings.wait(std::time::Duration::from_secs(1));
    assert!(openings.visible("explorer-retry"));
    let asked = openings.lookups();
    openings.when_lichess_answers_again(|script| {
        script
            .answer::<calls::OpeningDescription>(Some(description()))
            .answer::<calls::OpeningPopularity>(year())
            .answer::<calls::PositionLookup>(no_games());
    });
    assert!(!openings.visible("explorer-retry"));
    assert!(openings.visible("description-more"));
    assert_eq!(openings.read(|page| page.popularity_months), 12);
    assert_eq!(openings.read(|page| page.popularity_san.clone()), "Ne5");
    assert_eq!(openings.lookups(), asked.map(|times| times + 1));
    assert!(!openings.waits_for_lichess(), "the line shows it all");
}

#[gpui_kit::test]
fn only_what_was_left_unanswered_of_a_line_is_asked_for_again(cx: &mut gpui_kit::TestAppContext) {
    let mut openings = open(cx);
    openings
        .script
        .fail_as::<calls::PositionLookup>(ErrorKind::Offline);
    openings.open_kieseritzky();
    openings.wait(std::time::Duration::from_secs(1));
    let [explorer, popularity, described] = openings.lookups();
    openings.when_lichess_answers_again(|script| {
        script.answer::<calls::PositionLookup>(no_games());
    });
    assert_eq!(openings.lookups(), [explorer + 1, popularity, described]);
}

#[gpui_kit::test]
fn a_line_refused_for_another_reason_or_left_is_not_asked_for_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut openings = open(cx);
    for kind in [ErrorKind::RateLimited, ErrorKind::Login, ErrorKind::Offline] {
        openings
            .script
            .fail_as::<calls::OpeningDescription>(kind)
            .fail_as::<calls::OpeningPopularity>(kind)
            .fail_as::<calls::PositionLookup>(kind);
        openings.open_kieseritzky();
        openings.wait(std::time::Duration::from_secs(1));
        let waits = kind == ErrorKind::Offline;
        assert_eq!(openings.waits_for_lichess(), waits, "{kind:?}");
        openings.on_page(|page, window, cx| page.act(Action::AllOpenings, window, cx));
        assert!(!openings.waits_for_lichess(), "{kind:?}: no line is open");
    }
}
