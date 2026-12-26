# 0458. Playing like people of a rating copies their opening moves, then draws among engine lines by the review curve

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The computer can play as "Players rated" one of the bands the Lichess opening explorer groups its
players into (1000, 1200, 1400, 1600, 1800, 2000, 2200 and 2500, each the lower bound of its
band). A full-strength engine move is not what people of a rating play, and a weakened engine
(capped depth or Elo alone) does not err the way they do: a 1200 often plays a move a pawn worse
and now and then a real blunder, while a 2200 rarely leaves the best two moves.

## Decision
- In the opening, to move 20 (40 plies), the computer plays the moves people of the band played
  from the position, as often as they played them, from the Lichess opening explorer. A position
  reached in fewer than 10 games is too rare to copy, and the search plays from there.
- When the opening explorer cannot answer at all (refused, offline, no login), the search plays
  for the rest of the game (`Turns::explorer_unavailable`) rather than asking
  the explorer again each move; a position with too few games hands over from that ply on.
- After it, one search compares 5 lines (MultiPV). Its time and depth grow with the rating,
  because a shallow search misjudges the deeper tactics, as people of a low rating do.
- Each line's loss is the expected score it gives up against the best line, on the same
  winning-chances curve reviews judge moves by, and a line is played with a weight of
  `exp(-loss / temperature)`. The temperature is 0.12 at 1000 and 0.008 at 2500, and lies on
  the geometric curve between (and beyond) them; ratings are held within 400 and 3000.
- A mate found is always played, the quickest first. From 1800 on, a move that lets the opponent
  mate at once is never played, unless every move does.
- A move that appears in two lines is played by its first line only.
- A `Candidate`'s `cp` is centipawns when there is no forced mate; its `mate` is moves to mate,
  positive when the side to move mates and negative when it is mated, as the engine reports it.

## Consequences
The bands must stay those the opening explorer groups by, or the opening moves are looked up in
the wrong group. Changing the review curve changes how people of every rating choose. `pick`
plays the last line with a chance when the roll is 1 or the chances sum to just under it, so it
never answers nothing while a move is playable.

## Where
- `crates/kchess-domain/src/games/human.rs`: `BANDS`, `OPENING_PLIES`, `MIN_GAMES`, `LINES`,
  `SEES_MATE_IN_ONE`, `temperature`, `movetime`, `depth`, `chances`, `pick`, `Candidate`
- `crates/kchess-domain/src/review.rs`: `winning_chances`
- `crates/kchess-games/src/computer.rs`: `ComputerController`, `Search::asked`, by which both the
  app (`crates/kchess-page-computer/src/search.rs`) and `kchess-cli play`
  (`apps/cli/src/play.rs`) find the opponent's move
