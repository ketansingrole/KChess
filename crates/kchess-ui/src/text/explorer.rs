use super::{Argument, Message, arguments, format};

labels! {
    ANY_RATING = "explorer-any-rating";
    NONE_SELECTED_ALL_RATINGS = "explorer-none-selected-all-ratings";
    SINCE = "explorer-since";
    PLAYER = "explorer-player";
    AS_WHITE = "explorer-as-white";
    AS_BLACK = "explorer-as-black";
    PLAYER_NAME = "explorer-player-name";
    EITHER_SIDE = "explorer-either-side";
    TOP_GAMES = "explorer-top-games";
    OPEN_GAME = "explorer-open-game";
    GUESS_THE_MOVES = "explorer-guess-the-moves";
    FROM_A_GAME_DATABASE_ON_THIS = "explorer-from-a-game-database-on-this";
    SENDS_THIS_POSITION_TO_LICHESS_RESULTS = "explorer-sends-this-position-to-lichess-results";
    EXPLORER_FILTERS = "explorer-explorer-filters";
    PLIES_TO_A_PAWN_MOVE_OR = "explorer-plies-to-a-pawn-move-or";
    SAVED_LOOKUP = "explorer-saved-lookup";
    NO_MOVES_FOUND_FOR_THIS_POSITION = "explorer-no-moves-found-for-this-position";
    LOOK_UP_THIS_POSITION = "explorer-look-up-this-position";
    FOLLOW_MOVES = "explorer-follow-moves";
    NO_LICHESS_ACCOUNT_CONNECTED = "explorer-no-lichess-account-connected";
    INDEXING_THE_PLAYERS_GAMES_THIS_CAN = "explorer-indexing-the-players-games-this-can";
    LOADING_POSITION_LOOKUP = "explorer-loading-position-lookup";
    ENTER_A_LICHESS_USERNAME_TO_SEE = "explorer-enter-a-lichess-username-to-see";
    MASTERS = "explorer-masters";
    TABLEBASE = "explorer-tablebase";
    LICHESS_USERNAME = "explorer-lichess-username";
    YYYY_MM = "explorer-yyyy-mm";
    LOOKUP_FAILED = "explorer-lookup-failed";
    THAT_GAME_IS_NOT_LISTED = "explorer-that-game-is-not-listed";
    COULD_NOT_OPEN_THE_GAME = "explorer-could-not-open-the-game";
    MASTER_GAMES_OVER_THE_BOARD = "explorer-master-games-over-the-board";
    LICHESS_GAMES = "explorer-lichess-games";
}

messages! {
    fn white_draw_black(counts: impl Argument, counts2: impl Argument, counts3: impl Argument) = "explorer-white-draw-black";
    fn play(san: impl Argument) = "explorer-play";
    fn for_the_current_player(category: impl Argument) = "explorer-for-the-current-player";
    fn dtz(dtz: impl Argument) = "explorer-dtz";
    fn tablebase_for_the_side_to_move(category: impl Argument) = "explorer-tablebase-for-the-side-to-move";
    fn games_of_as(player: impl Argument, color: impl Argument) = "explorer-games-of-as";
}
