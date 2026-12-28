# 0107. Reads from Lichess and Chess.com answer as those sites order and bound them, and each write says whose login it needs

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Most core methods are one Lichess or Chess.com request each. Their signatures say what goes in
and comes out, but not the order Lichess lists things in, how many it gives, which login a call
goes out with, or what a call leaves alone. Frontends draw lists and empty states from these
facts.

## Decision
- **Studies and openings.** `lichessStudies` lists the studies an account owns or belongs to,
  its private ones too when its login has `study:read`, most recently updated first;
  `lichessStudyChapters` every chapter the account can read, with when Lichess says the study
  last changed; `lichessStudiesExport` every study with its chapters in one download, at most
  300; `lichessStudyModified` that time in milliseconds without downloading, none when Lichess
  does not say. `lichessStudyChapter` reads a public study's chapter, its first when `chapter` is
  empty. `syncLichessStudy` uploads a linked study's edits and answers its chapters as Lichess
  then holds them; `exportToLichessStudy` adds a PGN as a chapter, to a new private study when
  `studyId` is empty. `openingDescription` is the Wikibooks page of a line of UCI moves from the
  starting position, none when it has none; `openingPopularity` gives, month by month, the share
  of Lichess games at the position before the line's last move that went on with it;
  `cloudEval` is none when Lichess has no cached evaluation.
- **Accounts.** `lichessServer` reads `GET /api/version`. `accountPreferences` answers only the
  preferences KChess has settings for. `connectLichess` signs in through the browser and answers
  the account Lichess authorised: the browser chooses the account.
- **Chess.com** needs no login: a player is added by username, `removeChesscomAccount` deletes
  their games, `syncChesscomGames` without a username syncs every player, and `chesscomPlayer`
  answers the public profile with rating, best rating and record in each speed.
- **Synced games.** `gamePage` answers bounded, filtered rows without PGN, which `gamePgn`
  fetches one game at a time to keep the page small: a full `gamePage` of 100 rows stays within
  64 KiB as JSON, a budget the store's test holds; `syncedGame` finds a game by id across every
  account, for a pasted link. `insights` is worked out on this computer. `cachedProfile` and
  `cachedTimeline` read no network; the first has null fields for what was never fetched.
  `stayConnected` keeps a connected account's event stream open while no game is played, so
  challenges and tournament pairings arrive; an empty or unconnected account closes it.
  `clearAccountData` keeps the account. `following` needs the follow permission; `addFriends`
  downloads no games; `setGameAlerts` announces the games an added player starts.
- **Players.** `recentGames` is from the player's side, and `rated` asks for more of their rated
  games. `profiles` gives fewer details than `profile` and leaves unknown names out.
  `searchPlayers` and `searchFidePlayers` answer nothing under three characters. `timeline`,
  `importedGames` and `playerNotes` are newest first; `bookmarkedGames` is from the account's
  side; `topPlayers` is every category's top ten; `importGame` uploads anonymously when the
  account is empty.
- **Tournaments.** `tournaments` lists current arenas and the Swiss events of the account's teams.
  `tournament`'s `page` is an arena leaderboard page of 10 players. A team battle is joined with
  one of its teams the account is in, unless it joined before. `tournamentResults` answers the
  first 100 players when `nb` is absent. `createdTournaments` and `playedTournaments` list at most
  30, the last first. `scheduleSwissRound` starts the next round at `date` (milliseconds), after
  which later rounds wait to be started too; Lichess answers it with 204 and no body, so the
  request is sent and its body not read. `swissTrf` is FIDE's Tournament Report File, read under
  `TRF_LIMIT`, 4 Mi UTF-16 units, since the format is a few lines a player and round; a larger
  report is refused with `THE_TOURNAMENT_REPORT_IS_TOO_LARGE`. `createBulkPairing` sends every
  player's own login with it, and Lichess takes all of its games or none; `cancelBulkPairing` works
  only before its games are created; `startGameClocks` needs both players' logins, so both are
  connected accounts.
- **Teams.** `searchTeams` lists the most popular teams when the text is empty or absent; its
  pages, and `teamUpdates`', count from 1. `team` as an account with a login says whether it is
  a member or asked to join. `teamTournaments` merges the team's latest ten arenas and latest ten
  Swiss events, newest first. `teamMembers` lists at most 5,000, the latest to join first, as the
  account when the list is private to members. `joinTeam` needs `message` for a team that
  reviews who joins and `password` for one that has one. `teamUpdates` is newest first.
- **Lichess puzzles.** Rated results of `puzzleNext` change the account's Lichess puzzle rating;
  `puzzleSolve` needs `puzzle:write`. `puzzleDaily` and `puzzleById` are public and record
  nothing; `puzzleDashboard`, `puzzleActivity` and `puzzleReplay` only read; `puzzleRace` answers
  only while Lichess keeps the race (half an hour); `stormDashboard` reads anyone's public one.

## Consequences
A frontend may show these orders and bounds without sorting or trimming again. A change to a
limit changes the constant in the Lichess client and this record together.

## Where
- `crates/kchess-contracts/src/core_api.rs`: `StudiesApi`, `AccountsApi`, `ChesscomApi`, `GamesApi`, `SocialApi`, `TournamentsApi`, `TeamsApi`, `PuzzlesApi`
- `crates/kchess-core-lichess/src/lichess/studies.rs`: `MAX_STUDIES`
- `crates/kchess-core-lichess/src/lichess/social.rs`: `SEARCH_MIN`
- `crates/kchess-core-lichess/src/lichess/fide.rs`: `SEARCH_MIN`
- `crates/kchess-core-lichess/src/lichess/tournaments/list.rs`: `TEAM_EVENTS`, `PLAYER_ARENAS`
- `crates/kchess-core-lichess/src/lichess/teams.rs`: `TEAM_MEMBERS`, `team_tournaments`
- `crates/kchess-core-lichess/src/lichess/puzzles.rs`
- `crates/kchess-core/src/facade/tournaments.rs`: `tournament_results`
- `crates/kchess-core/src/facade/games.rs`: `stay_connected`
- `crates/kchess-core-lichess/src/lichess/studies.rs`: `lichess_studies`
- `crates/kchess-page-tournaments/src/pairings.rs`: `BulkPairings::players`
- `crates/kchess-core-store/tests/store/store_games.rs`: `PAGE_TRANSFER_BUDGET`, test
  `bounded_pages_transfer_with_combined_filters_and_pgn_is_read_on_demand`
- `crates/kchess-core-lichess/src/lichess/tournaments/swiss.rs`: `schedule_swiss_round`,
  `TRF_LIMIT`, `swiss_trf`
