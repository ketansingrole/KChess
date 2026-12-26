use super::{Argument, Count, Message, arguments, format};

labels! {
    BOTTOM_PLAYER = "local-bottom-player";
    TOP_PLAYER = "local-top-player";
    PLAYER_1 = "local-player-1";
    PLAYER_1_MINUTES = "local-player-1-minutes";
    PLAYER_2 = "local-player-2";
    PLAYER_2_MINUTES = "local-player-2-minutes";
    INCREMENT = "local-increment";
    INCREMENT_IN_SECONDS = "local-increment-in-seconds";
    LAYOUT = "local-layout";
    CLOCK_LAYOUT = "local-clock-layout";
    ROTATE = "local-rotate";
    RESET = "local-reset";
    PAUSE = "local-pause";
    START = "local-start";
    SPACE_SWITCHES_TURNS_P_PAUSES = "local-space-switches-turns-p-pauses";
    TIME_UP = "local-time-up";
    YOUR_TURN = "local-your-turn";
    WAITING = "local-waiting";
    READY = "local-ready";
    SHARED_BOARD = "local-shared-board";
    CHESS_CLOCK = "local-chess-clock";
    EITHER_PLAYER_CAN_SAY_E_FOUR = "local-either-player-can-say-e-four";
    TAKE_BACK = "local-take-back";
    RESUME = "local-resume";
    DRAW = "local-draw";
    RESIGN = "local-resign";
    NEW_GAME = "local-new-game";
    FLIP_AFTER_EACH_MOVE = "local-flip-after-each-move";
    COPY_PGN = "local-copy-pgn";
    ANALYSE = "local-analyse";
    MOVES = "local-moves";
    NO_MOVES_YET = "local-no-moves-yet";
    THE_FIRST_MOVE_STARTS_THE_CLOCK = "local-the-first-move-starts-the-clock";
    WHITE_WINS = "local-white-wins";
    BLACK_WINS = "local-black-wins";
    CLOCK_PAUSED = "local-clock-paused";
    CHECK = "local-check";
    SPACE = "local-space";
    PRESS_THE_CLOCK = "local-press-the-clock";
    SIDE_BY_SIDE = "local-side-by-side";
    STACKED = "local-stacked";
    THE_OTHER_SIDE_WINS_THE_GAME = "local-the-other-side-wins-the-game";
    NEW_GAME_OVER_THE_BOARD = "local-new-game-over-the-board";
    START_A_NEW_GAME = "local-start-a-new-game";
    THE_GAME_ON_THE_BOARD_IS = "local-the-game-on-the-board-is";
    PGN_COPIED = "local-pgn-copied";
    COULD_NOT_COPY_THE_PGN = "local-could-not-copy-the-pgn";
    REDO_MOVE = "local-redo-move";
    ENTER_A_NUMBER_FROM_0_TO = "local-enter-a-number-from-0-to";
    CLOCK = "local-clock";
    BLACKS_MINUTES_ODDS = "local-blacks-minutes-odds";
    LEAVE_EMPTY_FOR_EQUAL_TIME = "local-leave-empty-for-equal-time";
    BLACK_TO_MOVE = "local-black-to-move";
    WHITE_TO_MOVE = "local-white-to-move";
    MINUTES_UNIT = "local-minutes-unit";
    SECONDS_UNIT = "local-seconds-unit";
}

messages! {
    fn player(index: impl Argument) = "local-player";
    fn player_clock_press_after_your_move(index: impl Argument, time: impl Argument) = "local-player-clock-press-after-your-move";
    fn rotate_player_clock_currently_degrees(index: impl Argument, degrees: impl Argument) = "local-rotate-player-clock-currently-degrees";
    fn black_min(minutes: impl Argument) = "local-black-min";
    fn resign_for(name: impl Argument) = "local-resign-for";
    fn moves_count(count: Count) = "local-moves-count";
}
