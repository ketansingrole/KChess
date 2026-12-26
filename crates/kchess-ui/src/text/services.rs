use super::{Argument, Count, Message, arguments, format};

labels! {
    CHESS_COM_GAMES_SYNCED = "services-chess-com-games-synced";
    LICHESS_NEEDS_A_NEW_PERMISSION = "services-lichess-needs-a-new-permission";
    RECONNECT = "services-reconnect";
    LICHESS_GAMES_SYNCED = "services-lichess-games-synced";
    THE_KCHESS_CORE_STOPPED = "services-the-kchess-core-stopped";
    THE_GAME_HISTORY_IS_CLOSED = "services-the-game-history-is-closed";
    VIEW_PREFERENCES_ARE_CLOSED = "services-view-preferences-are-closed";
    SAVING_IS_TAKING_LONGER_THAN_EXPECTED = "services-saving-is-taking-longer-than-expected";
    SOME_CHANGES_COULD_NOT_BE_SAVED = "services-some-changes-could-not-be-saved";
    UNDO = "services-undo";
    THE_SETTINGS_WRITER_STOPPED = "services-the-settings-writer-stopped";
    THE_STUDY_LIBRARY_IS_CLOSED = "services-the-study-library-is-closed";
}

messages! {
    fn removed_their_chess_com_games_were(username: impl Argument) = "services-removed-their-chess-com-games-were";
    fn connect_again_to_allow_reading_its(username: impl Argument) = "services-connect-again-to-allow-reading-its";
    fn connect_again_to_allow_kid_mode(username: impl Argument) = "services-connect-again-to-allow-kid-mode";
    fn was_already_connected_so_its_login(username: impl Argument) = "services-was-already-connected-so-its-login";
    fn connected(username: impl Argument) = "services-connected";
    fn removed_their_stored_games_were_deleted(username: impl Argument) = "services-removed-their-stored-games-were-deleted";
    fn chess_com(player: impl Argument) = "services-chess-com";
    fn connect_again_to_players_on_lichess(account: impl Argument, action: impl Argument) = "services-connect-again-to-players-on-lichess";
    fn cleared_s_synced_data_you_still(username: impl Argument) = "services-cleared-s-synced-data-you-still";
    fn added_to_following_their_games_arent(f64: impl Argument) = "services-added-to-following-their-games-arent";
    fn lichess_games_synced_downloaded(downloaded: impl Argument) = "services-lichess-games-synced-downloaded";
    fn the_core_did_not_close_within(as_secs: impl Argument) = "services-the-core-did-not-close-within";
    fn connect_again_to_allow_lichess_engines(account: impl Argument) = "services-connect-again-to-allow-lichess-engines";
    fn a_game_could_not_be_saved(cause: impl Argument) = "services-a-game-could-not-be-saved";
    fn a_view_preference_could_not_be(cause: impl Argument) = "services-a-view-preference-could-not-be";
    fn is_not_scripted(m_e_t_h_o_d: impl Argument) = "services-is-not-scripted";
    fn settings_could_not_be_saved(cause: impl Argument) = "services-settings-could-not-be-saved";
    fn a_study_could_not_be_saved(cause: impl Argument) = "services-a-study-could-not-be-saved";
    fn players_count(count: Count) = "services-players-count";
}
