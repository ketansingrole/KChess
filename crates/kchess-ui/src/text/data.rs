use super::{Argument, Count, Message, arguments, format};

labels! {
    TODAY = "data-today";
    YESTERDAY = "data-yesterday";
    NEW_DATABASE = "data-new-database";
    NEW_STUDY = "data-new-study";
    COPY_TO_A_DATABASE = "data-copy-to-a-database";
    COPY_ANYWAY = "data-copy-anyway";
    RATED = "data-rated";
    CASUAL = "data-casual";
    DOWNLOADING_BROADCAST_GAMES_2 = "data-downloading-broadcast-games-2";
    DOWNLOADING_ENGINE_GAMES = "data-downloading-engine-games";
    DOWNLOADING_GAMES = "data-downloading-games";
    IMPORTING_2 = "data-importing-2";
    IMPORT_ANYWAY = "data-import-anyway";
    IMPORT = "data-import";
    IMPORT_PGN = "data-import-pgn";
    DELETE_THE_PUZZLE_DATABASE = "data-delete-the-puzzle-database";
    THIS_REMOVES_THE_PUZZLES_STORED_ON = "data-this-removes-the-puzzles-stored-on";
    DELETE = "data-delete";
    SAVING_PUZZLES = "data-saving-puzzles";
    THE_DOWNLOAD_FAILED = "data-the-download-failed";
    DOWNLOAD_ANYWAY = "data-download-anyway";
    UPDATE = "data-update";
    DOWNLOAD_A_FRESH_SAMPLE_300_MB = "data-download-a-fresh-sample-300-mb";
    DELETE_THE_PUZZLES = "data-delete-the-puzzles";
    ABOUT_300_MB_FOR_OFFLINE_PUZZLES = "data-about-300-mb-for-offline-puzzles";
    DOWNLOAD = "data-download";
    ABOUT_300_MB_DOWNLOAD_KEEPS_100 = "data-about-300-mb-download-keeps-100";
    DOWNLOAD_PUZZLE_DATABASE = "data-download-puzzle-database";
    PUZZLE_DATABASE = "data-puzzle-database";
    FOR_OFFLINE_PUZZLES_STORM_STREAK_AND = "data-for-offline-puzzles-storm-streak-and";
    PUZZLE = "data-puzzle";
    ALL = "data-all";
    PERIOD = "data-period";
    NO_RATING_POINTS = "data-no-rating-points";
    TRY_ANOTHER_MODE_OR_DATE_RANGE = "data-try-another-mode-or-date-range";
    OVER_RANGE = "data-over-range";
    YOUR_DISK_IS_ALMOST_FULL = "data-your-disk-is-almost-full";
    EVENT_FINISHED = "data-event-finished";
    EVENT_RUNNING = "data-event-running";
    RATED_LOWER = "data-rated-lower";
    CASUAL_LOWER = "data-casual-lower";
}

messages! {
    fn copy(f64: impl Argument) = "data-copy";
    fn starts(time: impl Argument) = "data-starts";
    fn downloading_lichess_games(month: impl Argument, f64: impl Argument) = "data-downloading-lichess-games";
    fn downloading_broadcast_games(month: impl Argument) = "data-downloading-broadcast-games";
    fn downloading(f64: impl Argument) = "data-downloading";
    fn building_the_opening_tree(f64: impl Argument) = "data-building-the-opening-tree";
    fn importing(f64: impl Argument) = "data-importing";
    fn against(white: impl Argument, black: impl Argument, result: impl Argument) = "data-against";
    fn online(label: impl Argument) = "data-online";
    fn picked_so_far(text: impl Argument, kept: impl Argument) = "data-picked-so-far";
    fn on_disk(f64: impl Argument, f642: impl Argument) = "data-on-disk";
    fn downloaded(day: impl Argument) = "data-downloaded";
    fn rating_history_from_to(label: impl Argument, round: impl Argument, round2: impl Argument) = "data-rating-history-from-to";
    fn rating_history_2(label: impl Argument) = "data-rating-history-2";
    fn is_free_this_could_take_about(free: impl Argument, f64: impl Argument) = "data-is-free-this-could-take-about";
    fn is_free(free: impl Argument) = "data-is-free";
    fn rating_now(now: impl Argument) = "data-rating-now";
    fn event_summary(name: impl Argument, control: impl Argument, mode: impl Argument, players: Count, state: impl Argument) = "data-event-summary";
    fn event_summary_watch_only(name: impl Argument, control: impl Argument, mode: impl Argument, players: Count, state: impl Argument) = "data-event-summary-watch-only";
    fn downloading_bytes(received: impl Argument) = "data-downloading-bytes";
    fn downloading_bytes_of(received: impl Argument, total: impl Argument) = "data-downloading-bytes-of";
}
