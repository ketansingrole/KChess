# What's new in KChess

The app shows these notes before an update installs and once after it, and keeps them under
Settings → Updates → What's new; the GitHub release and the App Store use them too. They are for
players, not developers. The next release's items are not written
here: each is a file of its own in `whats-new/` (its README says how), so pull requests never
edit the same lines. `cargo xtask release-version` writes them under Unreleased below, with the
summary written there before it runs, as the new version and its date. An item ending in a
tag such as *(Linux)* is shown only on those platforms, and a paragraph that starts with "Mac App
Store:" is the store's summary in place of the shared one.

## Unreleased

## 2026.12.2 (2026-12-19)

A small release for Linux, where KChess could open a black window on computers without a graphics card.

### Fixed

- On Linux computers that draw without a graphics card, such as many virtual machines and remote desktops, the KChess window now shows the app instead of staying black.

## 2026.12.1 (2026-12-16)

KChess for Linux now runs on more computers: the AppImage and .deb work back to Ubuntu 22.04 and Debian 12. Delete all data now removes everything and quits, and this release fixes several smaller problems.

### Changed

- The search box at the top now stays at the middle of the window, wherever the sidebar is.

### Fixed

- Starting a live game stops analysis without sending the last suggested moves again.
- The Linux AppImage and .deb now run on older Linux versions, back to Ubuntu 22.04 and Debian 12, and the AppImage starts on computers without the X11 keyboard library. *(Linux)*
- Delete all data now also deletes the database from earlier versions, so your accounts and games no longer come back when KChess next starts, and it quits straight away.
- On Linux computers without Arial or Times New Roman, the sideways clock and the names and counts in game pictures now show their text. *(Linux)*
- If saving a game review fails, the game and its previous review now stay together.
- Opening Settings uses less memory when showing board and piece previews.
- Leaving Watch now cancels pending checks for which players are online.

## 2026.12.0 (2026-12-16)

Insights shows which tactics you miss most often in reviewed games. Choose one to practise those positions, or open Home to retry puzzles you missed. You can also open a synced Chess.com game from its link and keep your Lichess studies available offline.

### Added

- During a live game, +15 seconds gives your opponent more time on their clock.
- A finished arena shows its full results page by page, with each player's performance, and a team battle lists its teams with their best players.
- Over the board, a move taken back can be played again with Redo (Shift+Cmd+Z, or Ctrl+Y elsewhere) until another move is made.
- Play on Lichess lists the bots online with their ratings, and Challenge sends one your game.
- Download round or Download event puts a broadcast's games into one of your databases.
- Broadcasts lists Lichess's official events, yours, or anyone's with @name in the search. An event shows its players with each one's games, its team standings, and can follow all its live rounds at once.
- Tournaments → Bulk pairings schedules games between your connected Lichess accounts at once, with their clock, start time and rules, and can start their clocks or save their games to a database.
- Paste a Lichess challenge link to see that challenge on Play on Lichess and accept or decline it.
- Paste a Chess.com game link into Quick Pick or the analysis board's Import to open that game, from your side, once your Chess.com games are synced.
- Players looks up Chess.com players too: choose Chess.com above the search to see a player's rating in each speed, their best rating and their wins, draws and losses.
- Against the computer, moves taken back can be played again with Redo (Shift+Cmd+Z, or Ctrl+Y elsewhere) until another move is made.
- Settings › Gameplay can ask to confirm every online move, not only correspondence moves.
- Settings › Appearance › Coordinates can name every square, and Lichess's "on every square" now carries over as that.
- Deleting games from a database can be undone from its notice.
- Database keeps its search filters, so it opens next time searching as you left it.
- Delete all data in Settings › Storage signs you out of Lichess and ChatGPT, removes KChess's key from your keychain and deletes everything KChess keeps on this computer.
- Downloads of the endgame tablebases, the speech model and Stockfish show their progress in the top bar's Activity on every page, not only in Settings.
- Arrows and circles you draw in analysis now stay with their move and are saved in the game, and a study's drawings show on the board.
- In the board editor, K Q R B N P pick White's piece (with Shift, Black's), X the eraser and Esc the pointer.
- Download games puts an arena's or Swiss event's games into one of your databases, and Save TRF saves a Swiss event's report file.
- Players can look up anyone on FIDE's rating lists: switch the search to FIDE, pick a player and see their federation, title and standard, rapid and blitz ratings with their rating history. A lichess.org/fide link opens the same card.
- When a player on your Following list starts a game on Lichess, KChess tells you, and Watch opens the game. The bell beside each player turns it off for them, and Settings → Notifications for everyone.
- A game you win, lose or draw ends with a sound of its own, and so does going berserk in an arena and a capture in Atomic, which explodes. Settings → Game sounds turns them off with the move sounds.
- Create a game link on Play on Lichess to share a game anyone can join, with a link for each colour. Copy each one, or cancel the link.
- KChess now speaks German and Arabic, following your system's language or the one you choose in Settings › Appearance › Language; Arabic lays the app out right to left, and both translations are machine drafts awaiting review by native speakers.
- On the analysis board, 1 to 6 mark the move shown ! ? !! ?? !? or ?!; the same key again unmarks it.
- KChess Help now has an article for every page, and opens at the one for the page you are on; right-click a page in the sidebar for its help.
- A High contrast theme, light and dark, for text that stands out as much as it can, chosen for you while your system asks for more contrast.
- History can delete every finished game a filter or search lists at once, with Undo.
- History's games can be listed oldest first and kept to today, the past week, month or year.
- Your games remembers the tab and filter you chose last.
- Game history lists the games you imported to Lichess, and Bookmark on a Lichess game adds it to your bookmarks or removes it.
- Insights counts the tactics behind your mistakes and blunders in your reviewed games, such as pieces left hanging or forks missed. Click one to practise only those positions in Your mistakes.
- Storm, Streak, Rush, Arena, Swiss, centipawn loss and TRF now explain themselves when you point at them.
- KChess Help, in the Help menu and Quick Pick (type ?), explains how to play, train, analyse and use Lichess in short articles.
- The Players page's leaderboard can show every category's top ten at once.
- Play on Lichess can pair you with Lichess AI at levels 1 to 8, in any time control or variant it offers.
- Settings → Chess engine registers this computer's engine on your Lichess account, so you can analyse with it on Lichess, and the analysis board can use an engine you registered there from another computer.
- Settings → My accounts can bring your Lichess board, pieces, promotion and other play settings into KChess, after showing what would change, and turn kid mode on or off. In kid mode KChess hides chat, messages and notes, as Lichess does.
- Studies → Lichess makes all your Lichess studies available offline in one go, and Delete chapter on Lichess removes a chapter from a Lichess study you keep offline, there and here.
- Hamidreza Bayat contributed 12 more Lichess board themes, the Firi, Kiwen-suwi, Kosal and Shapes piece sets, and a Sound theme setting with Piano, NES, SFX and Futuristic sounds. Standard stays the default.
- On Windows and Linux, Alt and a menu's letter open that menu, its items' underlined letters choose them, and on Windows Alt alone opens the menu.
- On Windows and Linux, the menu button at the right of the top bar holds every menu with its shortcuts, Exit included; F10 opens it.
- A puzzle you miss comes back the next day, then further apart each time you solve it. Today's practice on Home lists the ones due and plays them one after another.
- Right-click a move in a game's move list to copy the position after it or analyse from there.
- Each notification has a More actions button for opening it, marking it read or dismissing it, and Shift+F10 opens the menu of the page chosen in the sidebar.
- Cmd+C (Ctrl+C elsewhere) copies a finished Lichess game's PGN, and Copy PGN is in Quick Pick.
- On an arena or Swiss event you made, you can edit it, change a team battle's teams, set when the next Swiss round starts, or cancel it.
- Cmd+1 to Cmd+9 (Ctrl elsewhere) open the numbered sidebar pages, listed in the new Go menu, and KChess opens on the page you left.
- The top bar now names the page and tab you are on, with Back and Forward buttons beside it.
- F1 opens the keyboard shortcuts and F11 full screen on Windows and Linux, F6 moves between the sidebar and the page, and Ctrl+W or ⌘W closes Settings rather than the window.
- Write private notes about a player on their profile. Only you see them, here and on Lichess.
- A player's profile lists the arenas they played, with their rank and score, and the ones they organised.
- Practice → Lessons teaches chess from the start: how each piece moves, the rules, and tactics from forks and pins to the Greek gift and zugzwang, step by step on the board.
- Practice with the computer, in the analysis board's menu, plays Stockfish from the position shown and rates each of your moves as you go. Hint shows the piece to move, and Take back undoes a mistake.
- Help has a Privacy page, linked from About, listing every address KChess connects to and what it sends there.
- The analysis board's Promote variation moves a line up one level, where Make main line moves it all the way.
- Puzzles has Copy FEN, for the position shown.
- On the Puzzles page, H shows a hint, S the solution and A opens a finished puzzle on the analysis board; Up and Down jump to its first and last move.
- A Lichess puzzle race link opens its results, every racer's score from best to worst.
- Puzzles → Dashboard offers Replay beside a theme with puzzles you failed on Lichess: Train then gives you those puzzles again, one by one, until you solve them.
- Quick Pick chooses a board or piece set by name, and checks for updates.
- Quick Pick can now change the interface size, go full screen, open or mark read the notifications, and turn game sounds off or on.
- Settings › Appearance › Reduce motion keeps pieces and panels still, whatever the system's own setting says, and shows an hourglass in place of a turning spinner.
- Rename on the Database page, and in Manage, gives a game database a new name.
- Report a Problem, in the Help menu, saves what happened with KChess's diagnostics in one file and opens a new issue with your description filled in.
- In a reviewed game on the analysis board, N jumps to the next inaccuracy, mistake or blunder of the side the board faces, and Shift+N to the previous one.
- Right-click a game in Game history or a database, or press Shift+F10 or the Menu key, for its actions.
- Run your own broadcast: create the event, add and edit rounds, reset a round, and send games to it, including any game from the board through Export → Send to a broadcast.
- Replacing unsaved analysis now offers to save it as a study first.
- Screen readers now hear each page's headings and hints, the clocks, the evaluation bar and every notice, such as “FEN copied” or a refused move, and no longer lose the page when only part of it redraws.
- Settings › Storage can back up every setting to a file and restore them from it.
- Settings opens on the category you last looked at.
- Hold Command on Mac or Ctrl on Windows and Linux to reveal the search shortcut in the search bar alongside shortcuts for sidebar pages and common actions.
- A saved file's notice has Show in folder, to find it where it went.
- Watch → Simuls lists the simuls on Lichess. Open a running one to watch its host's game, or see who is waiting for one to start.
- M turns game sounds off and on, and Flip Board, Zen Mode and Game Sounds are in the View menu.
- A new profile's Home says what works without an account and what needs Lichess, and empty lists say what they are for.
- The Tournaments page lists the Swiss events of your Lichess teams, and Create Swiss makes one for a team you lead.
- Against the computer, S switches sides (asking first once moves are played).
- A new Teams page finds Lichess teams and shows their members, events and messages. Join or leave a team, and if you lead one, answer requests to join, remove members or write to everyone.
- Imports, downloads, game reviews and Lichess waits now show in the top bar on every page, saying what is running and how far it has got.
- The explorer's Tablebase looks up Atomic and Antichess endings too, with the best move and the result.
- Watch → Boards shows several live games side by side: add them from Following or TV.
- The spectators' chat of the game you watch shows beside the board, and keeps up while the players think.
- Watch on a player's profile and on Following finds the game they are playing whenever they are in one.
- Watch has a Featured channel at the top of TV, and under the game on the board each channel shows its other strong games, any of which you can open.
- Watch → Following lists the games the players you follow are playing against each other, as they start and end.
- Watch → Streamers lists who is streaming chess now; pick one to watch the game they are playing on Lichess.
- On Windows and Linux, screen readers name the minimize, maximize, restore and close buttons in your interface language.

### Changed

- The Analysis board's Moves, Review and Explorer tabs now look and behave like the tabs on every other page.
- Engine help stays paused while you're in a Lichess arena, until you pause in it, leave it or it ends, so it is never on as your next game starts.
- Section headings stand out more from the text under them.
- The ChatGPT row in Settings now says exactly what goes to OpenAI when you ask for an explanation.
- Clearing all notifications asks first, since they cannot be brought back.
- Home lists your recent games from the start, and empty pages say what will appear on them.
- When something cannot be saved or downloaded, KChess now says why and what to do, and wherever Stockfish is missing it offers to download it.
- Copying a clock session's summary in Your games says so in a notice, as every other copy does.
- When a database search finds nothing, Clear filters is right there, and a database that fails to load offers Try again.
- The Database page searches once you stop typing in a filter, so a big database lists its games sooner and no longer slows the analysis board and explorer while you type.
- Delete all data removes your games and settings at once, before KChess quits.
- On Windows, dialogs put the confirming button first, as Windows does, and Return no longer runs a Delete or anything else that cannot be undone.
- Openings and Teams have icons of their own in the sidebar, and so do the Simuls, Streamers, Coordinates, Endgames and Your mistakes tabs, so no two places share a picture.
- A piece you drag shows a closed hand.
- Icon buttons are a little larger and easier to hit, and Flip board, Zen mode and the analysis menu show their keyboard shortcuts.
- Links, colored text and text field borders are easier to see in every theme, and where the keyboard is, on a button or on the board, shows clearly.
- Error messages now stay until you close them and are kept in the notification centre.
- When Lichess cannot be reached, a Stockfish update stops, the ChatGPT sign-in cannot start or Your games has no room left, the message now says why and what to do next.
- Tabs that take two rows share them evenly, so Practice's last two tabs are no longer stretched across the window.
- Saving a game, a list of games or a diagnostics report no longer pauses the window while the file is written.
- F1 opens KChess Help on Windows and Linux, and ⌘? on macOS; Ctrl+? lists the keyboard shortcuts on Windows and Linux.
- Forward reopens the detail you just left, tournament labels fit the visible schedule, and More games folds away on TV.
- With Interface size on Auto, KChess grows with the text size you chose for your system on Windows and Linux.
- Signing in to Lichess now asks only for what playing, puzzles and studies need, and never for your email; other features ask for their permission the first time you use them.
- Database's pages of 200 games and the list of players you follow scroll smoothly, however long they grow.
- Menus say Show or Hide Sidebar and Enter or Exit Full Screen, tick Zen mode, Game sounds and the page you are on, and start with About KChess.
- In a narrow window Settings shows its categories or one category with a way back, History's game lists keep only what fits, and a larger interface size now keeps the window large enough for every page.
- KChess notices a lost connection as soon as one of its requests fails, and that it is back as soon as Lichess answers.
- Offer draw in an online game asks first, as Resign does.
- Decimals in Insights, engine speeds and game estimates take your region's decimal mark, and Home and the sidebar's words come from one catalog, ready for translation.
- Headings and scores are the same size on every page: a team's name reads like a tournament's, and Home's rating like Puzzle Rush's score.
- A search for an opponent or a draw offer made in one window now shows in every window.
- Settings → My accounts shows Reconnect beside a Lichess account connected before KChess asked for its newer permissions, so features that need them work the first time you use them. It also shows each account's email address.
- Dates, times and numbers follow your system's region: its order of day and month, its 12- or 24-hour clock and its thousands separator.
- Every search field now has a button to clear it, and Puzzle statistics and History name your accounts as @name, like the rest of KChess.
- Search now shows just the shortcuts for commands, players and settings below the results.
- Shortcuts are written as your system writes them: ⇧⌘P on a Mac, Ctrl+Shift+P on Windows and Linux.
- Books, Board editor, Insights, Players and Teams now appear directly in their sidebar groups and in the Go menu.
- KChess downloads and updates are smaller: the app no longer carries a second copy of what already comes with it.
- Floating panels cast the same shadow as menus, or a border in High contrast, titles and headings share one weight, the tournament timeline's colours suit dark mode, and move badges on the board and the opening explorer's draw percentages are easier to read.
- Download latest skips a Lichess study that has not changed since you last downloaded it.
- Settings → Storage shows the voice model's download as it goes, whichever window started it, instead of every two seconds.
- KChess opens its window at once, where you left it, and fills it in as your games and settings load.
- Game history is now called Your games everywhere, and the Lichess Play row is now Play online.

### Fixed

- Going back to a position with only one or two legal moves no longer starts its finished engine search again.
- A tournament game paired while a shaky connection was still confirming that you joined now opens on the board.
- In an arena, your next game now opens on the board even when the connection dropped just as your last game ended.
- Going back to an earlier page of a finished arena's results shows that page alone, not every place read so far.
- With two windows open, dragging the board's size in one is no longer held to the room the other window has.
- In Opening books, engine help now stops as soon as a live Lichess game starts, even with the page open.
- Swiping out of a broadcast's board no longer leaves the engine analysing it, and swiping back starts it on that board again.
- Turning on the engine on a broadcast's board no longer closes KChess, and its evaluation bar now stands beside the board.
- Accepting a challenge no longer says it failed when its game opens, and a challenge you answer just as its sender withdraws it leaves your list.
- Withdrawing a challenge while the connection to Lichess is unreliable no longer leaves it open for your opponent to accept, nor in your list of challenges.
- Chess.com game sync carries on when a weak connection drops for a moment, and finishes large months of games on slow connections instead of giving up after a minute.
- Choosing an engine with kchess --engine no longer undoes a setting you changed in the app at the same moment.
- On the Analysis board, pressing the Lichess cloud's "play" move now plays that one move, instead of the cloud's whole line.
- When the engine keeps failing in a game against the computer, KChess stops retrying and offers Try again instead of searching on and on.
- Starting a new game or taking back while the computer is choosing its opening move no longer makes it stop playing from real games.
- Play with computer keeps the running clock lit while you look back at earlier moves.
- A game against the computer saved with a move the rules can't play now goes on from its last legal move, instead of refusing every move you make.
- Errors, connection notices, the activity feed and other messages from KChess's engine and Lichess connection now appear in German or Arabic when you choose that language.
- When KChess cannot open its profile, it now says why at once instead of after half a minute.
- The Daily tab no longer keeps showing yesterday's puzzle when today's could not be loaded: it tries again when you come back to Puzzles.
- When KChess can't read or save its data, import games or set up the engine, it now says what went wrong in plain words, such as a full disk or a damaged file, instead of a raw system or database error.
- After the Wi-Fi drops or changes, KChess reaches Lichess and Chess.com again within about 10 seconds instead of failing request after request, and it asks Lichess one thing at a time, as Lichess asks apps to.
- Game results, the computer's verdicts, the coach's explanations, practice ratings, drills' messages and errors a page keeps now appear in German or Arabic too, and change language with the rest of the app.
- A download of the endgame tables, the puzzle database or the speech model that finished or failed now stops showing as in progress in every window, including one that reconnected meanwhile.
- A window opened while games, puzzles, tablebases or the speech model are downloading shows how far the download has come and stops showing it once it ends.
- A resumed download stops if the server reports a different version of the file.
- In the board editor, Play Stockfish and Play a friend here start the game in the variant you set up, rather than only opening the page.
- A game whose PGN has an empty FEN tag now shows its time use, Lichess's evaluations and its Chess.com opening, and counts in Insights. An empty game with such a tag no longer shows up among the games you imported to Lichess.
- In the opening explorer, the Player games heading now names the player and colour whose moves are shown, not one you have typed or picked but not yet looked up.
- In full screen on a Mac, the sidebar button moves into the corner the window buttons leave free.
- The chat of your Lichess game no longer misses or doubles messages when your connection is unreliable, keeps your opponent's messages under a busy spectators' chat, shows spectators' messages once the game is over, and still lets you send "Good game" then.
- A game you open from a notification or a link just after KChess starts or signs in now comes to the board on Play on Lichess, instead of the page showing its form.
- Accuracy and time use by phase now begin the middlegame where Lichess does, including after an early pawn storm.
- With more than one Lichess account connected, engine help no longer stays paused after a game you left and came back to.
- On Windows, pressing the Windows key with Alt and H can no longer close KChess.
- With one Lichess account and a Chess.com player, the Online tab of Game history lets you choose whose games to see.
- Using the command line during a Lichess game, or KChess reconnecting to its background service, no longer reconnects the game or briefly pauses analysis.
- The computer's level is no longer cut short beside the board, and Puzzles' Practice, Downloaded and Rated read in full.
- Choosing another language in Settings now relabels pages you already opened, including their search fields and lists, without a restart.
- KChess no longer closes unexpectedly when a notification appears after startup, including when you sign in.
- Lesson pages that show a finished mate or a fork no longer turn the board to the losing side: they face the side you play in the exercises that follow.
- On Linux the window can no longer be dragged smaller than a larger interface size needs.
- A Lichess game or the challenge feed whose connection silently dies reconnects after about 20 seconds instead of 45.
- On Your mistakes, Next due position is only on when there is another position due.
- The toolbar Back button returns to the leaderboard from a player profile, and scrolling through TV moves keeps the board in place.
- Two windows can no longer send competing moves while the board is catching up with an accepted move.
- Removing a player you follow no longer switches which of your Lichess accounts plays online.
- On the Online page, Start now says why a game can't begin, for example while another game is on, instead of seeming to do nothing.
- Over the board's Start button now starts a game with long time odds, and the clock no longer accepts times like “inf” that it can't count down. Space after a pause now resumes the chess clock for the player whose time was stopped.
- Over the board keeps the running clock lit while you look back at earlier moves.
- An Over the board game saved with a move the rules can't play now goes on from its last legal move, instead of refusing every move you make.
- Practice answers given after the time runs out no longer count, and a run's personal-best note no longer carries over to the next run.
- Practice from the Mistakes page no longer disappears the moment it opens while KChess is still checking Lichess for a game in progress: it waits and starts once the check is done.
- The puzzle database's count is now every puzzle it stored, and its size is the file's real size on disk.
- Changing something twice quickly now keeps your last change: practice best scores, kid mode, game alerts, your ChatGPT model and deleted databases no longer go back, and a review you asked for no longer shows on the next game you open.
- After reconnecting, an old reply can no longer hide newer game, download or network updates.
- When KChess turns down an entry, such as a search that is too long, it now says so in German or Arabic too.
- A study or unfinished game goes on saving after the connection to the KChess core was lost, instead of being reported as changed in another window.
- A puzzle result or a run whose save was cut off by a lost connection is saved again, and counted once.
- Opening the online page in a second window no longer cancels a seek or challenge you are waiting on in another.
- A game you look for on Lichess while KChess is still checking for one in progress no longer disappears from the Play page.
- Backing up settings now stops and says why when your latest settings could not be saved, instead of backing up older ones.
- Exporting settings over an earlier backup no longer loses that backup if the export fails partway.
- On hotel Wi-Fi or a weak mobile link, Lichess pages recover within seconds after the connection drops instead of freezing for half a minute, and large answers finish loading on slow connections.
- A move made on a board that has fallen behind a live game is no longer sent to Lichess.
- A Lichess game or the challenge feed keeps reconnecting through a network outage of up to ten minutes, and reconnects as soon as the network is back, instead of giving up after about 45 seconds.
- Screen readers now read the Studies page's messages: why your studies could not be read or changed, and what came of keeping, downloading or sending Lichess studies.
- Removing a chapter from a study no longer removes another chapter along with it.
- Linking a study to Lichess now keeps it in its place in the library, and says when the library is full instead of saving past it.
- Opening another game right after editing a study chapter no longer loses that edit when another window changed the chapter: the board asks first and keeps your moves as an unsaved copy.
- Clicking Import twice while a study imports no longer makes two copies of it.
- Taking back a move in a study is now saved even if the connection to the save before it was lost.
- A study upload, or a Send of the analysis board to a new study, that Lichess stops partway no longer leaves a second copy on Lichess when you try again: the study already made is finished instead.
- Team battles show their teams, and you can join one, choosing which of your teams you play for.
- Three-check games are no longer drawn by repetition when the same position comes back with a different number of checks left.
- Watching a game on Lichess no longer stops with an error when a player thinks for a long time.
- A busy window catches up with missed changes even when no further update arrives.
- Counts read as English does ("1 game", "2 games") everywhere, and on a narrow window the Tournaments toolbar, Settings' choices, the board editor's castling boxes and Puzzles' buttons wrap instead of running off the side.
- Your games now keeps the same PGN as Game history's export, time control and how the game ended included.

## 2026.11.11 (2026-11-30)

The board editor sets up well-known openings and endgames in one click, and Guess the move has 22 famous games and takes games from your databases. Settings → Storage shows what KChess keeps and helps you free up space, KChess stays connected to Lichess when left open, the board plays as Lichess's does, and many pages are cleaner.

### Added

- Set the board in the board editor sets up the starting position, an empty board, a popular opening or a classic endgame such as the Lucena or Philidor position.
- Guess the move lists 22 famous games by era, from McDonnell against La Bourdonnais in 1834 to Kasparov's Immortal in 1999.
- Guess the move can take a game from your databases. Search for a player and you guess the moves as them.
- Clean up in Settings → Storage removes the files earlier versions of KChess left behind, which nothing uses any more.
- Drag the corner of the board to make it smaller, and every board page keeps that size. Double-click the corner to make the board as large as fits again.
- Settings can turn off the highlight of the last move and of a king in check, as on Lichess.
- Several premoves in a row, in Settings → Gameplay, lets you line up premoves that play one after another as each turn comes. It is off unless you turn it on, so a new premove replaces the last one as on Lichess.

### Changed

- The choices beside the board in Practice and Puzzles each fit on one row. Their switches, and those in the engine settings, sit at the end of the row, as in Settings.
- While the engine works out its other lines, their rows show placeholders that the lines fill as they arrive. Pointing at a move in a line shows its position at once, under the lines, and the board follows you from move to move.
- On the Database page, Import PGN comes first and the downloads share one Add games menu. With no databases yet, the page shows where to drop a PGN file.
- On the Watch page, a TV game shows the players' head-to-head as a table: this match and all time, the leader in green.
- Moves are listed the same way on every page: the Analysis board and Books show numbered rows like the game pages, with variations and comments under the move they branch from. Move lists are more compact, with every other row shaded.
- Searching for a player on Players, Following, Guess the move and the database's player download lists matching Lichess players under the field as you type; pick one with the arrows or the pointer. Players has a way back to the leaderboard.
- On the Books page, your books end with a card to open another, an open book has a way back to them, and its page buttons float at the foot of its pages. The diagram buttons sit under the board.
- Filters, search fields and buttons that share a row are the same height.
- The tabs on Game history, Over the board, Studies and Openings are only as wide as their names, so they sit together instead of stretching across the page.
- The board editor speaks up only when the position is not legal yet.
- Over the board leaves whose turn it is to the board, and speaks up for a check or a paused clock.
- Insights looks like the rest of KChess: its figures and breakdowns sit in cards, and its filters match the other pages.
- While a page loads, it shows the outline of what's coming, such as Insights' cards or a list of games, instead of a spinner, so nothing jumps when it arrives.
- Insights opens at once when you come back to it with the same filters, and Game history, Studies and Home open faster.
- A game or run with no clock shows ∞ where it said Untimed or No clock.
- Settings → Storage shows what KChess keeps on your computer in a bar and a list, largest first, each in its own colour, with Update or Delete beside what you downloaded. Your disk's free space is shown with what you can still download.
- A mark you give a move on the Analysis board, such as ?? or !?, shows on the board beside the move, ahead of the review's own.
- The board handles as it does on Lichess: your move lands the moment you make it, so you can premove straight away; a clicked move slides while a dragged one drops in place, castling moves the rook at once, and a piece taken fades as its taker arrives.
- The promotion picker opens on the pawn's file, queen first, as on Lichess. Hold Ctrl to choose the piece instead of an automatic queen, even for a premove, and premoves are offered only where the move could still be legal on your turn.
- A game's result fades in when the game ends, download bars fill smoothly instead of in steps, and the setting a search takes you to fades back once you've seen it.

### Fixed

- In a long game the move list keeps the move on the board in view, the newest as it is played, instead of staying at the first moves until you scroll.
- Challenges and new Lichess games keep arriving when KChess has been open for many hours. A quiet connection used to stop for good after a few network drops, until you restarted KChess.
- The analysis board no longer shifts sideways when you turn the engine off.
- Looking up a Lichess player who doesn't exist names them, instead of saying "Lichess has no such thing."
- A player you just followed stays on Following while your games sync, instead of leaving the list for a moment and reshuffling it.
- Importing a PGN file on the Database page shows its progress at once and counts the games all the way to the end, instead of showing nothing or stopping partway.
- Many smaller fixes.

## 2026.11.10 (2026-11-27)

KChess is now a chess database too. Keep millions of games on your computer, from your own files, top events, engines, strong Lichess players or the opponent you are preparing for, and study them with no connection.

### Added

- The Books page opens a chess book's PDF beside a board. Click a diagram to set it up, work out the moves yourself, and turn Stockfish on when you want it. Scroll through the pages, and pick up any book you have opened at the page and diagram where you left it.
- The Database page lists the games in your databases. Search them by player, event, year, rating or result, open any one on the analysis board, or play through it in Guess the move, guessing the winner's moves.
- You can import a PGN file, or a .zip, .7z or .bz2 of them, however large: drop it on the Database page.
- The Database page downloads the games of top events Lichess has broadcast since 2020, every game of the Top Chess Engine Championship, or a month of games between strong Lichess players, and brings in the new ones when you update.
- Player's games downloads anyone's Lichess or Chess.com games to prepare against them: see how they play each colour, pick them in Insights to see where they go wrong and how they use their clock, or as the Opponent in Play with computer to practise against their openings.
- Your Lichess and Chess.com games, and the games you finish here, make a Your games database that keeps itself up to date.
- The explorer's Database tab shows the moves played from any position in your databases, offline.
- More → Games with this position, on the analysis board, lists every game that reached it.
- More → Opening report shows how games went from the position, its main lines and its strongest games.
- The analysis board marks N on the first move of your game that no game in your databases played, and shows what was played there instead.
- A game's menu → About opens a report on either player: how they score with each colour, their openings, their rating over time and their best wins.
- A game's menu → Event table shows the tournament it was played in: who finished where, with tiebreaks and performance ratings, and for up to 16 players each one's result against every other. Click a result to open that game.
- Practice → Repertoire → Check lists moves worth a look: in your databases, moves of yours few chose or that scored poorly; in your games, where you left your lines; in a player's downloaded games, what they play against it, unanswered first. One click adds the move you need.
- Practice → Repertoire → From games makes a repertoire out of your games, or a player's you downloaded: the move played most each time and the common replies, ready to drill.
- More filters on the Database page finds games by length and time control, by an ending they reach, like rook against bishop (R vs B), by a pawn structure, like an isolated queen pawn, or by pieces kept on squares, like a knight on d5 against a pawn on e6 (Nd5 vs e6).
- You can copy games into another database, save them as a PGN file or delete them, one at a time or every game a search finds, merge the games a search finds into one study with every line kept, and save a game from the analysis board into any database.
- Tidy up removes games that came in twice and merges the spellings of one player's name, like "Carlsen, M" and "Carlsen, Magnus".
- Practice → Endgames → Your endgames finds where a move in your games threw away a won or drawn endgame, checked with the endgame tablebases, and lets you replay it until you get it right. Insights shows how often you win won endgames and hold drawn ones, like KR vs K.
- Insights shows how you score with each pawn structure you had or played against, like an isolated queen pawn or the Carlsbad. Click one to see those games on the Database page.
- Practice → Endgames → Missed endgames brings back the endgame drills you failed, your own endgames included: the next day, then a week later, then further apart each time you get them right.
- Today's practice on Home lists what is due: repertoire lines, mistakes from your games and missed endgames. Click one to practise it.
- Practice → Visualise trains you to see moves in your head: read the next few moves of a famous game without them being played, then say what is where. The moves then play out on the board, and the levels read further ahead.
- The endgame tablebases download in Settings → Storage, so the analysis board shows how any position with up to five pieces ends, with no connection. A game review marks where an endgame you had won or drawn slipped away, and the move that kept it.
- Play with computer can play like people at your level: pick Players rated 1600 as the Opponent, and it opens with the moves they play and makes the kind of mistakes they make, not random blunders.
- Paste or drop a picture of a chess board, like a screenshot from a website or a book, and KChess sets up that position in the board editor for you to check. If the picture was drawn from Black's side, one click turns it around.

### Changed

- A game you start on any connected Lichess account, even on the website or your phone, now turns engine help off until it ends.
- Settings → Storage shows everything KChess takes, the app included, and what your disk has left, with every download in one place. KChess asks first when a download would almost fill your disk.
- What's new opens with a summary and lists each release's changes as Added, Changed and Fixed. Before an update installs, it shows what the update brings, including updates you skipped, and only once. You can turn it off in the same window.

### Fixed

- Closing the window on Windows and Linux keeps KChess in the tray when you chose Keep running.
- Updates download on their own again after an offline start.
- Settings → Updates shows “Update available” again.
- Voice input no longer freezes KChess.
- Many smaller fixes.

## 2026.11.9 (2026-11-22)

- **Keep KChess running**: close the window and KChess can stay in the menu bar or system tray, still telling you about challenges and your moves. Answer a challenge or open a puzzle from its menu. Choose this, and opening KChess when you log in, in Settings → Notifications.
- **Notifications you missed**: the bell at the top right lights up when something came in while you were away, such as a challenge, your move in a correspondence game or a new version. Open it to go there, or dismiss or clear them.
- **Voice in Endgames and Repertoire**: Voice now sits beside the move box in endgame lessons, drills and the opening trainer. Say your moves, “next”, “retry”, “hint” or “back”, and “show move” or “restart line” in the trainer. Puzzles and Your mistakes take “hint” too.
- **Pages that hold still**: the move list, engine depth, Voice button, Studies tabs, charts and opening explorer stay put as you step through a game, pages open without jumping, and a dialog's error leaves its buttons in place. Following keeps its order as players come online.
- **Steadier Lichess games**: your games say whose move it is, and Offer draw and Takeback stay where they are while an offer waits, so Resign never slides under your pointer. A rated puzzle’s rating change appears without pushing the page down.
- **Type or say your answer in every drill**: Coordinates and Knight paths have a box to type the square and Voice under the board, as in your games, and Guess the move takes your guess by voice too. Say the square is now part of Name the square.
- **Matching corners**: buttons, menus, dialogs, cards and panels now round their corners just like the board, as on Lichess. Boards in study and opening cards follow the card's edge, and Settings and the promotion picker stay inside their rounded corners.
- **Roomier broadcasts**: Watch → Broadcasts fills your window with live and upcoming tournaments, their pictures larger on wide screens, finished ones in a compact list below, and a round's boards grow to use the width too.
- **Broadcast alerts**: tap the bell on a broadcast, or pick rounds from its Round alerts menu, and KChess tells you when a round starts, even while it's in the background. Clicking the alert opens the round. Your alerts are listed on Broadcasts, where you can remove them.
- **Fixes**: Watch TV shows its moves at once, and Broadcasts show their pictures again. The opening explorer offers Connect Lichess or Try again. Small buttons are easier to click. Plain-coloured boards look sharper and use less memory. Plus many smaller fixes.

## 2026.11.8 (2026-11-21)

- **Icons the right size everywhere**: icons now keep the same size whatever your screen and its scaling, so none look too small beside the others on Windows, and the button that shows and hides the sidebar lines up with the icons below it.
- **Zen mode on more boards**: Z and the Zen button now hide the sidebar in your Lichess games and the practice trainers too, not just against the computer or over the board. Guess the move is now found from Search.
- **Brilliant moves**: game reviews run on your computer now mark your brilliant moves too.
- **Say “next” in puzzles**: with voice on, voice keeps listening once you finish a puzzle or a mistake drill, and saying “next” takes you to the next one.
- **See a line before you play it**: hover over a move in the engine lines, the Explorer's move list or a ChatGPT explanation to see the position it leads to.
- **Find a setting in one go**: search for a setting at the top of the window and it opens Settings right at that row, lit up. Searching History, Studies and Openings now highlights the words that matched.
- **Captured pieces on the analysis board**: the pieces each side has won, and who is ahead, show above and below the board as they do in your games.
- **Easier on your battery**: on a laptop running on battery, automatic game reviews now wait for a charger unless Also on battery power is on, and the engine uses fewer cores.
- **Engine back after a Lichess hiccup**: if KChess can't reach Lichess when it starts, the engine, game review and Play with computer now say so and come back on their own once Lichess answers, instead of staying off until you restart.
- **A board you can hear**: with a screen reader, each move now says its piece and any check ("Last move knight g1–f3, check"), and the board says the hint or solution it shows, in puzzles, endgames and the opening trainer.
- **Try a setting, then Undo**: change a setting and a notice offers Undo. A setting you changed shows a reset button for its default, and Restore defaults resets a whole Settings section. New players' premoved pawns now become a queen, as on Lichess; your own choice stays.
- **Microphone check on Windows**: Settings › Voice input now shows whether Windows lets KChess use your microphone, and the test tells you when your microphone is silent or too quiet.
- **Move sounds come back**: after you switch speakers or headphones, or a Bluetooth speaker reconnects, the next move plays its sound again. On Windows, Bluetooth speakers that stayed silent, like an Echo Show, now play move sounds too.
- **Sounds on the analysis board**: moves you play on the analysis board now make the move and capture sounds, and so does stepping forward through a game one move at a time.
- **Fixes**: A wrong puzzle move goes back, so you can try again. Cancel seek stays after you sign in to Lichess. Analysis keeps going as you step through moves. Watch shows the moves of rapid games. Double-clicking the top bar zooms the window once. Plus many smaller fixes.

## 2026.11.7 (2026-11-09)

- **Smarter Guess the move**: guess the games of any Lichess player, or a famous game like the Opera Game. When a player went wrong, finding the better move earns full points.
- **Reply from the notification**: when it's your move in a correspondence game, type your move right into the notification on Windows or Mac, and confirm it before it's played.
- **A tidier sidebar**: your account sits at the bottom of the sidebar, with Settings beside it. Its menu also opens What's new and lets you report a problem.
- **Notifications you can click**: Go to board takes you straight to the game, and you can accept or decline a Lichess challenge from its notification. On Windows they no longer show as Windows PowerShell.
- **Settings in a window of its own**: Settings opens over the page you were on, with its sections down the left. Close it with ✕ or Escape to carry on where you were.
- **A calmer Over the board page**: Shared board and Chess clock are tabs at the top, and the chess clock is bigger, with its settings in a list beside it.
- **Clearer dialogs**: dialogs open in the middle of the window and dim the page behind them.
- **Much smaller updates**: an update downloads only what changed, usually a few MB instead of over 100 MB, so it's ready in seconds.
- **Faster with a long game history**: with hundreds of saved games and studies, KChess starts sooner, its pages open faster, and Studies and Game history scroll smoothly.
- **Fixes**: broadcast rounds always show their boards, voice input no longer gets stuck on "Preparing voice input…", Puzzle history no longer shows the previous account's results after you sign out, and a server hiccup no longer stops Stockfish downloading. Plus many smaller fixes.

## 2026.11.5 (2026-11-07)

- **Fixes**: Puzzles opens on Train instead of an empty page when it cannot find the tab you left it on.

## 2026.11.4 (2026-11-07)

- **What's new**: after each update, KChess shows you what changed. You can read it again any time in Settings → Updates.
- **Crazyhouse**: a new way to play, where captured pieces join your side and can be dropped back on the board. Play it against the computer, with a friend, or on Lichess.
- **Guess the move**: play through a famous game and try to guess each move the player made. Find it in Practice.
- **Smarter opening practice**: the opening trainer brings back the moves you got wrong until you remember them.
- **Chess.com games**: bring in your Chess.com games, and see a Chess.com player's recent games on Home.
- **How you use your clock**: Insights now shows where you spend your time in your games.
- **Open many games at once**: drag a file with several games onto KChess to open them all together.
- **Play without a mouse**: move pieces with the keyboard, and screen readers read out every square.
- **More for other chess variants**: set up positions for any variant, practice your mistakes from variant games, and get your Lichess variant games reviewed.
- **A clearer Home**: see who won each game, the result of a finished game, and your rating history at a glance.
- **Calmer animations**: KChess follows your computer's reduce motion setting.
- **Find us**: Settings → Updates links to the KChess website, its source code, and a place to report a problem.
- **More reliable updates**: if an update download is interrupted, it carries on where it stopped.
- **Coming from an older KChess**: your studies, page settings and every saved Lichess login move over the first time you open KChess, even accounts you were not signed in to.
- **Fixes**: KChess uses less memory over long sessions, is safer, and busy pages respond faster. New opponent works right after a Lichess game ends, instead of asking you to reconnect.

## 2026.11.3 (2026-11-04)

- **Clearer error messages**: when something goes wrong with Lichess, KChess says what happened and how to fix it.
- **Watching games**: games you watch start right away, their clocks keep ticking, and they end cleanly when the game is over.
- **Following players**: see what the players you follow have been up to.
- **Small touches**: large text is no longer cut off, and buttons and switches line up neatly.
