use super::*;

const AFTER_E4: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

fn frame(game: &str, moves: &[&str]) -> WatchFrame {
    serde_json::from_value(serde_json::json!({
        "session": 1,
        "source": "tv",
        "gameId": game,
        "white": {"name": "White"},
        "black": {"name": "Black"},
        "orientation": "white",
        "fen": AFTER_E4,
        "lastMove": "e2e4",
        "whiteClock": 60.0,
        "blackClock": 50.0,
        "variant": "standard",
        "finished": false,
        "startFen": kchess_domain::rules::INITIAL_FEN,
        "moves": moves,
    }))
    .expect("a frame")
}

fn left(game: &WatchedGame, now: Instant) -> Option<(u64, bool)> {
    let (left, running) = game.clock(Color::Black, now)?;
    Some((left.as_secs(), running))
}

#[test]
fn updates_before_the_start_is_answered_are_kept_for_their_own_session_only() {
    let mut feed = Feed::default();
    assert_eq!(feed.admit(1, "before anything was asked"), None);
    assert_eq!(feed.start(), None);
    for (session, update) in [(6, "of the one before"), (7, "first"), (7, "second")] {
        assert_eq!(feed.admit(session, update), None);
    }
    assert_eq!(feed.follow(7), ["first", "second"]);
    assert_eq!(feed.admit(7, "third"), Some("third"));
    assert_eq!(feed.admit(6, "late"), None);
    assert_eq!(feed.stop(), Some(7));
    assert_eq!(feed.admit(7, "after leaving"), None);
    assert_eq!(feed.stop(), None, "a session is given back once");
}

#[test]
fn a_restart_forgets_what_was_kept_and_hands_back_the_session() {
    let mut feed = Feed::default();
    feed.start();
    feed.admit(2, "early");
    feed.start();
    assert!(feed.follow(2).is_empty());
    assert_eq!(feed.start(), Some(2));
    assert!(feed.starting() && feed.session().is_none());
}

#[test]
fn only_the_latest_early_updates_are_kept() {
    let mut feed = Feed::default();
    feed.start();
    for update in 0..20 {
        feed.admit(1, update);
    }
    assert_eq!(feed.follow(1), (12..20).collect::<Vec<_>>());
}

#[test]
fn a_lost_connection_stops_the_clock_where_it_was() {
    let start = Instant::now();
    let after = |seconds| start + Duration::from_secs(seconds);
    let mut game = WatchedGame::new(start);
    game.show(frame("a", &["e2e4"]), start);
    assert_eq!(left(&game, after(10)), Some((40, true)));
    game.connection(WatchPhase::Connecting, after(10));
    game.connection(WatchPhase::Connecting, after(20));
    assert_eq!(left(&game, after(30)), Some((40, false)));
    game.show(frame("a", &["e2e4"]), after(30));
    assert_eq!(left(&game, after(31)), Some((49, true)));
    game.show(frame("a", &["e2e4"]), after(30));
    assert_eq!(left(&game, after(500)), Some((0, true)));
}

#[test]
fn looking_back_holds_through_new_moves_and_ends_with_the_game() {
    let now = Instant::now();
    let mut game = WatchedGame::new(now);
    game.show(frame("a", &["e2e4", "e7e5"]), now);
    game.select(1);
    game.flip();
    game.show(frame("a", &["e2e4", "e7e5", "g1f3"]), now);
    assert!(game.browsing());
    assert_eq!((game.shown_ply(), game.end()), (1, 3));
    assert_eq!(game.orientation(), Color::Black);
    game.select(3);
    assert!(!game.browsing(), "the newest move is the live one");
    game.select(0);
    game.show(frame("b", &["e2e4"]), now);
    assert!(!game.browsing());
    assert_eq!(game.orientation(), Color::White);
}

#[test]
fn a_busy_feed_does_not_push_out_the_first_update_of_one_starting() {
    let (mut busy, mut starting) = (Feed::default(), Feed::default());
    busy.start();
    busy.follow(1);
    starting.start();
    assert_eq!(
        deliver(&mut busy, &mut starting, 2, "the boards"),
        (None, None)
    );
    for _ in 0..=MOST_EARLY_UPDATES_KEPT {
        assert_eq!(
            deliver(&mut busy, &mut starting, 1, "busy"),
            (Some("busy"), None)
        );
    }
    assert_eq!(starting.follow(2), ["the boards"]);
    assert_eq!(
        deliver(&mut busy, &mut starting, 2, "next"),
        (None, Some("next"))
    );
}
