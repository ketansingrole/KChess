### KChess's words in British English, the catalog every other language is translated from.
### Ids are kebab-case; the Rust name of each is in src/text/messages.rs.

## Pages

page-home = Home
page-online = Play on Lichess
page-online-short = Play online
page-computer = Play with computer
page-computer-short = Computer
page-local = Over the board
page-puzzles = Puzzles
page-practice = Practice
page-openings = Openings
page-studies = Studies
page-books = Books
page-analysis = Analysis board
page-editor = Board editor
page-history = Your games
page-database = Game database
page-database-short = Database
page-insights = Insights
page-watch = Watch
page-tournaments = Tournaments
page-teams = Teams
page-players = Players
page-friends = Following
page-settings = Settings

nav-play = Play
nav-train = Train
nav-review = Review
nav-lichess = Lichess

## The shell

go-back = Back
go-forward = Forward
drop-to-open = Open
offline = Offline
offline-detail = Local play, analysis and downloaded content are available
settings = Settings
hide-sidebar = Hide sidebar
show-sidebar = Show sidebar
development-build = Development build
page-your-move = { $page }, your move
page-game-in-progress = { $page }, game in progress
flip-board = Flip board

activity = Activity
activity-named = Activity: { $running }
activity-show-running = Show what is running
activity-show = Show
activity-more = { $first } · { $more } more
activity-reviewing = Reviewing a game…
activity-reviewing-move = Reviewing a game · move { $move_number } of { $total }
activity-waiting = { $waiting } waiting
activity-puzzles = Puzzles · { $progress }
activity-syncing-games = Syncing your games…
activity-updating-account = Updating your Lichess account…
activity-finding-opponent = Finding an opponent…
activity-waiting-for-lichess = Waiting for Lichess…

## Shared widgets

cancel = Cancel
name = Name
try-again = Try again
no-messages = No messages
earlier-position = Earlier position
back-to-game = Back to game
show-all = Show all
open-named = Open { $name }
show-secret = Show { $name }
hide-secret = Hide { $name }
games-per-page = Games per page
previous-page = Previous page
next-page = Next page
score = score
result-summary = { $label }: { $games } · { $won } won, { $drawn } drawn, { $lost } lost · score { $score }%
page-range =
    { $first }–{ $last } of { $count ->
        [one] { $count } game
       *[other] { $count } games
    }

size-bytes = { $size } B
size-kilobytes = { $size } KB
size-megabytes = { $size } MB
size-gigabytes = { $size } GB

time-never = never
time-just-now = just now
minutes-ago = { $minutes } min ago
hours-ago = { $hours } h ago
days-ago =
    { $days ->
        [one] { $days } day ago
       *[other] { $days } days ago
    }
due-in-minutes = in { $minutes } min
due-in-hours = in { $hours } h
due-in-days =
    in { $days ->
        [one] { $days } day
       *[other] { $days } days
    }

spoken-hours =
    { $hours ->
        [one] { $hours } hour
       *[other] { $hours } hours
    }
spoken-minutes =
    { $minutes ->
        [one] { $minutes } minute
       *[other] { $minutes } minutes
    }
spoken-seconds =
    { $seconds ->
        [one] { $seconds } second
       *[other] { $seconds } seconds
    }

## Counts

games-count =
    { $count ->
        [one] { $count } game
       *[other] { $count } games
    }
puzzles-count =
    { $count ->
        [one] { $count } puzzle
       *[other] { $count } puzzles
    }
lines-count =
    { $count ->
        [one] { $count } line
       *[other] { $count } lines
    }
positions-count =
    { $count ->
        [one] { $count } position
       *[other] { $count } positions
    }
endgames-count =
    { $count ->
        [one] { $count } endgame
       *[other] { $count } endgames
    }
reviewed-games-count =
    { $count ->
        [one] { $count } reviewed game
       *[other] { $count } reviewed games
    }
days-count =
    { $days ->
        [one] { $days } day
       *[other] { $days } days
    }
days-per-move =
    { $days ->
        [one] { $days } day per move
       *[other] { $days } days per move
    }
add-players =
    { $count ->
        [0] Add players
        [one] Add { $count } player
       *[other] Add { $count } players
    }

## Home

side-white = White
side-black = Black
you-play-white = You play White
you-play-black = You play Black
your-move = Your move
stockfish-to-move = Stockfish to move
move-number = Move { $number }
full-strength = Full strength
stockfish-level = Stockfish · { $level }
play = Play
play-the-computer = Play the computer
continue = Continue
review = Review
review-last-game = Review last game
analysis-board = Analysis board
over-the-board = Over the board
play-on-lichess = Play on Lichess
puzzles = Puzzles
game-players = { $white } vs { $black }
game-in-variant = { $game }, { $variant }
todays-practice = Today's practice
your-mistakes = Your mistakes
missed-endgames = Missed endgames
missed-puzzles = Missed puzzles
your-games = Your games
recent-games = Recent games
no-games-yet = No games yet
no-games-yet-detail = The games you play here are listed with their results.
start-here = Start here
start-computer-detail = Any strength, with no account or connection.
solve-puzzles = Solve puzzles
solve-puzzles-detail = Offline, once the puzzle database is downloaded (about { $size }).
connect-lichess = Connect Lichess
connect-lichess-detail = To play people online, join tournaments, and sync your games and ratings.
lichess = Lichess
chesscom = Chess.com
lichess-detail = Play people online, and sync your ratings and games
lichess-games-hint = Built from your synced rated games. Lichess has no rating history for this account.
chesscom-games-hint = Built from your synced rated games.
games = Games
ratings = Ratings
sync-games = Sync games
needs-lichess-connection = Needs a connection to Lichess
no-synced-games = No synced games yet
no-synced-games-detail = Synced games are kept on this computer, to review and practise your mistakes.
speed-rating = { $speed } rating { $rating }
speed-unrated = { $speed } rating
record-won = W
record-lost = L
record-drawn = D
speed-bullet = Bullet
speed-blitz = Blitz
speed-rapid = Rapid
speed-classical = Classical
speed-correspondence = Correspondence
speed-puzzles = Puzzles
speed-ultrabullet = UltraBullet
speed-daily-960 = Daily 960
variant-standard = Standard
variant-chess960 = Chess960
variant-king-of-the-hill = King of the Hill
variant-three-check = Three-check
variant-antichess = Antichess
variant-atomic = Atomic
variant-horde = Horde
variant-racing-kings = Racing Kings
variant-crazyhouse = Crazyhouse
variant-standard-hint = Normal chess.
variant-chess960-hint = Pieces on the back rank are shuffled; castling still works.
variant-king-of-the-hill-hint = Win by bringing your king to one of the four centre squares.
variant-three-check-hint = Win by giving check three times.
variant-antichess-hint = Captures are forced; lose all your pieces to win.
variant-atomic-hint = Captures explode, removing every piece next to them except pawns.
variant-horde-hint = White has 36 pawns and must checkmate; Black must capture them all.
variant-racing-kings-hint = No checks allowed; the first king to reach the eighth rank wins.
variant-crazyhouse-hint = Captured pieces change sides and can be dropped back onto the board.
piece-pawn = pawn
piece-knight = knight
piece-bishop = bishop
piece-rook = rook
piece-queen = queen
piece-king = king
side-white-lower = white
side-black-lower = black
