## Clock

local-bottom-player = Bottom player
local-top-player = Top player
local-player = Player { $index }
local-player-clock-press-after-your-move = Player { $index } clock, { $time }. Press after your move.
local-rotate-player-clock-currently-degrees = Rotate Player { $index } clock, currently { $degrees } degrees
local-player-1 = Player 1
local-player-1-minutes = Player 1 minutes
local-player-2 = Player 2
local-player-2-minutes = Player 2 minutes
local-increment = Increment
local-increment-in-seconds = Increment in seconds
local-layout = Layout
local-clock-layout = Clock layout
local-rotate = Rotate
local-reset = Reset
local-pause = Pause
local-start = Start
local-space-switches-turns-p-pauses = Space switches turns · P pauses
local-time-up = Time up
local-your-turn = Your turn
local-waiting = Waiting
local-ready = Ready

## Draw

local-shared-board = Shared board
local-chess-clock = Chess clock
local-either-player-can-say-e-four = Either player can say “E four” or “Knight F three”
local-take-back = Take back
local-resume = Resume
local-draw = Draw
local-resign = Resign
local-new-game = New game
local-flip-after-each-move = Flip after each move
local-copy-pgn = Copy PGN
local-analyse = Analyse
local-moves = Moves
local-no-moves-yet = No moves yet
local-the-first-move-starts-the-clock = The first move starts the clock
local-black-min = {" "}(Black { $minutes } min)
local-white-wins = White wins
local-black-wins = Black wins
local-clock-paused = Clock paused
local-check = Check

## Page

local-space = Space
local-press-the-clock = Press the clock
local-side-by-side = Side by side
local-stacked = Stacked
local-resign-for = Resign for { $name }?
local-the-other-side-wins-the-game = The other side wins. The game stays on the board.
local-new-game-over-the-board = New game over the board
local-start-a-new-game = Start a new game?
local-the-game-on-the-board-is = The game on the board is still in progress and will be lost.
local-pgn-copied = PGN copied
local-could-not-copy-the-pgn = Could not copy the PGN
local-redo-move = Redo move

## New game

local-enter-a-number-from-0-to = Enter a number from 0 to 959
local-clock = Clock
local-blacks-minutes-odds = Black's minutes (odds)
local-leave-empty-for-equal-time = Leave empty for equal time

## Page tests

local-black-to-move = Black to move

## Counts

local-moves-count =
    { $count ->
        [one] { $count } move
       *[other] { $count } moves
    }
local-white-to-move = White to move
local-minutes-unit = min
local-seconds-unit = s
