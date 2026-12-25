use super::{Argument, Count, Message, arguments, format};

labels! {
    FILTER_BY_NAME = "friends-filter-by-name";
    FILTER_FOLLOWED_PLAYERS = "friends-filter-followed-players";
    CLEAR = "friends-clear";
    SELECT_ALL = "friends-select-all";
    NO_FOLLOWED_PLAYERS_FOUND = "friends-no-followed-players-found";
    NOBODY_NEW_TO_ADD = "friends-nobody-new-to-add";
    FOLLOW_PLAYERS_ON_LICHESS_ORG_AND = "friends-follow-players-on-lichess-org-and";
    EVERYONE_THEY_FOLLOW_IS_ALREADY_IN = "friends-everyone-they-follow-is-already-in";
    REMOVED_BEFORE = "friends-removed-before";
    ASKING_LICHESS = "friends-asking-lichess";
    PLAYERS_YOUR_CONNECTED_ACCOUNTS_FOLLOW_ON = "friends-players-your-connected-accounts-follow-on";
    LICHESS_USERNAME = "friends-lichess-username";
    STOP_FOLLOWING_THIS_PLAYER = "friends-stop-following-this-player";
    REMOVE = "friends-remove";
    CLEAR_THIS_PLAYERS_SYNCED_DATA = "friends-clear-this-players-synced-data";
    CLEAR_DATA = "friends-clear-data";
    IMPORT_FOLLOWED_PLAYERS_FROM_LICHESS = "friends-import-followed-players-from-lichess";
    NEW_GAMES_TO_SYNC = "friends-new-games-to-sync";
    NEW = "friends-new";
    STATUS_UNKNOWN = "friends-status-unknown";
    PLAYING_NOW = "friends-playing-now";
    ONLINE = "friends-online";
    NO_GAMES = "friends-no-games";
    NOT_SYNCED = "friends-not-synced";
    STOP_ALERTS_WHEN_THEY_PLAY = "friends-stop-alerts-when-they-play";
    ALERT_ME_WHEN_THEY_PLAY = "friends-alert-me-when-they-play";
    CHALLENGE = "friends-challenge";
    SYNC = "friends-sync";
    IMPORT_FROM_LICHESS = "friends-import-from-lichess";
    ADDS_PLAYERS_WITHOUT_DOWNLOADING_THEIR_GAMES = "friends-adds-players-without-downloading-their-games";
    SYNC_ALL = "friends-sync-all";
    N1_PLAYER_HAS_NEW_GAMES = "friends-1-player-has-new-games";
    PLAYER = "friends-player";
    YOU_VS_THEM = "friends-you-vs-them";
    SYNCED = "friends-synced";
    LICHESS_USERNAME_TO_FOLLOW = "friends-lichess-username-to-follow";
    FOLLOW = "friends-follow";
    RECENT = "friends-recent";
    FOLLOW_YOUR_FIRST_PLAYER = "friends-follow-your-first-player";
    SEE_WHEN_THE_PLAYERS_YOU_FOLLOW = "friends-see-when-the-players-you-follow";
    TIMELINE = "friends-timeline";
    LOADING = "friends-loading";
    NOTHING_NEW = "friends-nothing-new";
    SHOW_MORE = "friends-show-more";
    FOLLOW_PLAYER = "friends-follow-player";
    MORE_ACTIONS = "friends-more-actions";
}

messages! {
    fn already_added(already: impl Argument) = "friends-already-added";
    fn blitz(blitz: impl Argument) = "friends-blitz";
    fn rapid(rapid: impl Argument) = "friends-rapid";
    fn via(join: impl Argument) = "friends-via";
    fn could_not_read_who_it_follows(account: impl Argument, message: impl Argument) = "friends-could-not-read-who-it-follows";
    fn could_not_reach_lichess(error: impl Argument) = "friends-could-not-reach-lichess";
    fn selected(value: impl Argument) = "friends-selected";
    fn deletes_s_stored_games_and_cached(name: impl Argument, games: Count, stored: impl Argument) = "friends-deletes-s-stored-games-and-cached";
    fn seen(f64: impl Argument) = "friends-seen";
    fn sync_all_new(value: impl Argument) = "friends-sync-all-new";
    fn players_have_new_games(value: impl Argument) = "friends-players-have-new-games";
    fn show_removed(count: impl Argument) = "friends-show-removed";
    fn hide_removed(count: impl Argument) = "friends-hide-removed";
    fn remove_description(name: impl Argument, games: Count, size: impl Argument) = "friends-remove-description";
    fn remove_description_unfollow(name: impl Argument, games: Count, size: impl Argument, account: impl Argument) = "friends-remove-description-unfollow";
    fn players_summary(players: Count, online: impl Argument, stored: impl Argument, downloaded: impl Argument) = "friends-players-summary";
}
