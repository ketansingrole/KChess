## Import

friends-filter-by-name = Filter by name
friends-filter-followed-players = Filter followed players
friends-clear = Clear
friends-select-all = Select all
friends-no-followed-players-found = No followed players found
friends-nobody-new-to-add = Nobody new to add
friends-follow-players-on-lichess-org-and = Follow players on lichess.org and they will show up here
friends-everyone-they-follow-is-already-in = Everyone they follow is already in Following
friends-already-added = { $already } already added
friends-blitz = Blitz { $blitz }
friends-rapid = Rapid { $rapid }
friends-removed-before = Removed before
friends-via = via { $join }
friends-asking-lichess = Asking Lichess…
friends-players-your-connected-accounts-follow-on = Players your connected accounts follow on Lichess
friends-could-not-read-who-it-follows = @{ $account }: could not read who it follows. { $message }
friends-could-not-reach-lichess = Could not reach Lichess: { $error }
friends-selected = { $value } selected

## Page

friends-lichess-username = Lichess username
friends-the-players-followed-changed = the players followed changed
friends-the-page-was-shown = the page was shown
friends-page-read = page { $entity_id } read { $reads_started }
friends-asks-for-the-saved-profile-of = { $value }: asks for the saved profile of { $name }
friends-asks-lichess-for = { $value }: asks Lichess for { $chunk }
friends-ends = { $value }: ends
friends-a-follow-ended = a follow ended
friends-stop-following-this-player = Stop following this player?
friends-remove = Remove
friends-deletes-s-stored-games-and-cached =
    { $games ->
        [one] Deletes @{ $name }'s { $games } stored game and cached profile ({ $stored }) from this device. They stay in Following, and syncing again downloads everything afresh.
       *[other] Deletes @{ $name }'s { $games } stored games and cached profile ({ $stored }) from this device. They stay in Following, and syncing again downloads everything afresh.
    }
friends-clear-this-players-synced-data = Clear this player's synced data?
friends-clear-data = Clear data
friends-import-followed-players-from-lichess = Import followed players from Lichess
friends-new-games-to-sync = New games to sync
friends-new = New
friends-status-unknown = Status unknown
friends-playing-now = Playing now
friends-online = Online
friends-seen = {" "}· seen { $f64 }
friends-no-games = No games
friends-not-synced = Not synced
friends-stop-alerts-when-they-play = Stop alerts when they play
friends-alert-me-when-they-play = Alert me when they play
friends-challenge = Challenge
friends-sync = Sync
friends-import-from-lichess = Import from Lichess
friends-adds-players-without-downloading-their-games = Adds players without downloading their games
friends-sync-all = Sync all
friends-sync-all-new = Sync all · { $value } new
friends-1-player-has-new-games = 1 player has new games
friends-players-have-new-games = { $value } players have new games
friends-player = Player
friends-you-vs-them = You vs them
friends-synced = Synced
friends-lichess-username-to-follow = Lichess username to follow
friends-follow = Follow
friends-recent = Recent
friends-follow-your-first-player = Follow your first player
friends-see-when-the-players-you-follow = See when the players you follow are online and watch their games.
friends-timeline = Timeline
friends-loading = Loading…
friends-nothing-new = Nothing new
friends-show-more = Show more
friends-follow-player = Follow player
friends-show-removed = Show { $count } you removed earlier
friends-hide-removed = Hide { $count } you removed earlier
friends-remove-description = @{ $name } and their { $games ->
    [one] { $games } stored game
   *[other] { $games } stored games
} ({ $size }) will be deleted from this device. They stay removed until you add them again.
friends-remove-description-unfollow = @{ $name } and their { $games ->
    [one] { $games } stored game
   *[other] { $games } stored games
} ({ $size }) will be deleted from this device. They stay removed until you add them again. @{ $account } stops following them on Lichess.
friends-players-summary = { $players ->
    [one] { $players } player
   *[other] { $players } players
} · { $online } online · { $stored } on this computer · { $downloaded } downloaded
friends-more-actions = More actions
