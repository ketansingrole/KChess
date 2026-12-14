BEGIN TRANSACTION;
CREATE TABLE accounts (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    connected INTEGER NOT NULL,
    lastSyncedAt INTEGER
  , syncedPlayTime INTEGER);
INSERT INTO "accounts" VALUES('sample_player',0,1790000000000,NULL);
INSERT INTO "accounts" VALUES('sample_friend',0,NULL,NULL);
CREATE TABLE api_cache (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    fetchedAt INTEGER NOT NULL
  );
CREATE TABLE archived_games (
    id TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    seq INTEGER NOT NULL
  );
INSERT INTO "archived_games" VALUES('h1','{"id":"h1","source":"computer","startedAt":1790000000000,"updatedAt":1790000100000,"white":"You","black":"Stockfish Club","result":"1-0","reason":"Checkmate","finished":true,"setup":{"variant":"standard","fen":"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"},"moves":["e2e4","e7e5","d1h5","b8c6","f1c4","g8f6","h5f7"],"timeControl":"3+2"}',1);
CREATE TABLE chesscom_accounts (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    addedAt INTEGER NOT NULL,
    lastSyncedAt INTEGER
  );
CREATE TABLE chesscom_archives (
    username TEXT NOT NULL COLLATE NOCASE REFERENCES chesscom_accounts(username) ON DELETE CASCADE,
    month TEXT NOT NULL,
    etag TEXT,
    lastModified TEXT,
    complete INTEGER NOT NULL,
    PRIMARY KEY (username, month)
  );
CREATE TABLE dismissed_friends (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    dismissedAt INTEGER NOT NULL
  );
CREATE TABLE documents (
    key TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    updatedAt INTEGER NOT NULL
  );
INSERT INTO "documents" VALUES('session:computer','{"version":2,"moves":["e2e4","e7e5","g1f3"],"ply":3,"level":"club","color":"white","resigned":false,"setup":{"variant":"standard","fen":"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"},"clock":{"minutes":3,"increment":2},"times":{"white":170000,"black":165500.5},"flagged":null}',1790000000000);
INSERT INTO "documents" VALUES('session:local','{"version":1,"setup":{"variant":"crazyhouse","fen":"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1"},"moves":["e2e4","d7d5","e4d5"],"clock":null,"times":null,"result":null}',1790000000000);
INSERT INTO "documents" VALUES('session:analysis','{"version":1,"pgn":"[Event \"Rated blitz game\"]\n[White \"sample_player\"]\n[Black \"sample_opponent\"]\n[Result \"1-0\"]\n\n1. e4 { [%clk 0:03:00] } 1... e5 $1 (1... c5 { a sideline }) 2. Nf3 1-0\n","path":"","orientation":"black","study":"s1","chapter":"c1"}',1790000000000);
INSERT INTO "documents" VALUES('library:imported','{"version":1}',1790000000000);
INSERT INTO "documents" VALUES('studies','{"version":3}',1790000000000);
CREATE TABLE game_reviews (
    gameId TEXT NOT NULL,
    reviewKey TEXT NOT NULL REFERENCES reviews(key) ON DELETE CASCADE,
    PRIMARY KEY (gameId, reviewKey)
  );
CREATE TABLE games (
    account TEXT NOT NULL COLLATE NOCASE,
    id TEXT NOT NULL,
    createdAt INTEGER NOT NULL,
    lastMoveAt INTEGER NOT NULL,
    rated INTEGER NOT NULL,
    speed TEXT NOT NULL,
    perf TEXT NOT NULL,
    status TEXT NOT NULL,
    winner TEXT,
    color TEXT NOT NULL,
    opponent TEXT NOT NULL,
    opponentRating INTEGER,
    playerRating INTEGER,
    ratingDiff INTEGER,
    opening TEXT,
    moves TEXT NOT NULL,
    pgn TEXT,
    PRIMARY KEY (account, id)
  );
INSERT INTO "games" VALUES('sample_player','abcd1234',1790000000000,1790000200000,1,'blitz','blitz','resign','white','white','sample_opponent',1512,1498,6,'Italian Game','e4 e5 Nf3','[Event "Rated blitz game"]
[White "sample_player"]
[Black "sample_opponent"]
[Result "1-0"]

1. e4 { [%clk 0:03:00] } 1... e5 $1 (1... c5 { a sideline }) 2. Nf3 1-0
');
CREATE TABLE legacy_import (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    deferredAt INTEGER NOT NULL
  );
CREATE TABLE legacy_logins (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    connect INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    scrub INTEGER NOT NULL DEFAULT 0
  );
CREATE TABLE lichess_review_checks (
    id TEXT PRIMARY KEY,
    checkedAt INTEGER NOT NULL
  );
CREATE TABLE pending_game_sync (
    account TEXT NOT NULL COLLATE NOCASE REFERENCES accounts(username) ON DELETE CASCADE,
    id TEXT NOT NULL,
    PRIMARY KEY (account, id)
  );
CREATE TABLE position_lookups (
    key TEXT PRIMARY KEY, data TEXT NOT NULL, fetchedAt INTEGER NOT NULL
  );
CREATE TABLE puzzle_meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    importedAt INTEGER NOT NULL,
    count INTEGER NOT NULL
  , bytes INTEGER NOT NULL DEFAULT 0);
CREATE TABLE puzzles (
    id TEXT PRIMARY KEY,
    fen TEXT NOT NULL,
    moves TEXT NOT NULL,
    rating INTEGER NOT NULL,
    plays INTEGER NOT NULL DEFAULT 0,
    themes TEXT NOT NULL
  );
CREATE TABLE reviews (
    key TEXT PRIMARY KEY,
    gameId TEXT,
    source TEXT NOT NULL,
    complete INTEGER NOT NULL,
    depth INTEGER NOT NULL,
    data TEXT NOT NULL,
    summary TEXT NOT NULL,
    updatedAt INTEGER NOT NULL
  );
INSERT INTO "reviews" VALUES('k1','abcd1234','local',1,16,'{}','{}',1790000000000);
CREATE TABLE runs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    variant TEXT NOT NULL DEFAULT '',
    score REAL NOT NULL,
    detail TEXT NOT NULL DEFAULT '{}',
    playedAt INTEGER NOT NULL
  );
INSERT INTO "runs" VALUES(1,'storm','standard',21.0,'{"accuracy":88}',1790000000000);
INSERT INTO "runs" VALUES(2,'storm','standard',17.0,'{}',1790000050000);
CREATE TABLE settings (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    appearance TEXT NOT NULL,
    boardTheme TEXT NOT NULL,
    coordinates TEXT NOT NULL,
    soundEnabled INTEGER NOT NULL,
    soundVolume REAL NOT NULL,
    enginePath TEXT NOT NULL
  , premove INTEGER NOT NULL DEFAULT 1, promotion TEXT NOT NULL DEFAULT 'ask', showLegalMoves INTEGER NOT NULL DEFAULT 1, pieceSet TEXT NOT NULL DEFAULT 'cburnett', pieceAnimation TEXT NOT NULL DEFAULT 'normal', notificationsEnabled INTEGER NOT NULL DEFAULT 1, notifyWhen TEXT NOT NULL DEFAULT 'away', notifyOpponentMove INTEGER NOT NULL DEFAULT 1, notifyLowTime INTEGER NOT NULL DEFAULT 1, notifyGameEvents INTEGER NOT NULL DEFAULT 1, notifyComputerMove INTEGER NOT NULL DEFAULT 1, notifySound INTEGER NOT NULL DEFAULT 0, notifyActive INTEGER NOT NULL DEFAULT 0, notifyBackground INTEGER NOT NULL DEFAULT 1, colorTheme TEXT NOT NULL DEFAULT 'kchess', lightTheme TEXT NOT NULL DEFAULT 'kchess', darkTheme TEXT NOT NULL DEFAULT 'kchess', voicePushToTalk INTEGER NOT NULL DEFAULT 0, voiceConfirmMoves INTEGER NOT NULL DEFAULT 1, voiceHistory INTEGER NOT NULL DEFAULT 1, updateAutoCheck INTEGER NOT NULL DEFAULT 1, updateAutoDownload INTEGER NOT NULL DEFAULT 1, updateInstallOnQuit INTEGER NOT NULL DEFAULT 1, engineLevels TEXT NOT NULL DEFAULT 'beginner,club,expert,fm,im,gm,max', reviewAuto TEXT NOT NULL DEFAULT 'recent', reviewOnBattery INTEGER NOT NULL DEFAULT 0, receiveChallenges INTEGER NOT NULL DEFAULT 1, notifyChallenges INTEGER NOT NULL DEFAULT 1, onlineChat INTEGER NOT NULL DEFAULT 1, correspondencePoll INTEGER NOT NULL DEFAULT 5, zenMode INTEGER NOT NULL DEFAULT 0, blindfold INTEGER NOT NULL DEFAULT 0, cloudEval INTEGER NOT NULL DEFAULT 0, showOpeningName INTEGER NOT NULL DEFAULT 1, swipeNavigation INTEGER NOT NULL DEFAULT 1, swipeIndicator INTEGER NOT NULL DEFAULT 1, puzzleAutoNext INTEGER NOT NULL DEFAULT 1, confirmCorrespondence INTEGER NOT NULL DEFAULT 1, figurineNotation INTEGER NOT NULL DEFAULT 0, openAtLogin INTEGER NOT NULL DEFAULT 0, closeAction TEXT NOT NULL DEFAULT 'default', showTrayIcon INTEGER NOT NULL DEFAULT 1, updateShowNotes INTEGER NOT NULL DEFAULT 1, highlightMoves INTEGER NOT NULL DEFAULT 1, premoveQueue INTEGER NOT NULL DEFAULT 0);
INSERT INTO "settings" VALUES(1,'dark','brown','outside',0,0.35,'',1,'queen',1,'merida','normal',1,'away',1,1,1,1,0,0,1,'kchess','kchess','kchess',0,1,1,1,1,1,'beginner,club,expert,fm,im,gm,max','recent',0,1,1,1,10,1,0,0,1,1,1,1,1,0,0,'default',1,1,1,0);
CREATE TABLE studies (
    id TEXT PRIMARY KEY,
    body TEXT NOT NULL,
    position INTEGER NOT NULL,
    textUnits INTEGER NOT NULL
  );
INSERT INTO "studies" VALUES('s1','{"id":"s1","name":"Openings","pgn":"[Event \"Rated blitz game\"]\n[White \"sample_player\"]\n[Black \"sample_opponent\"]\n[Result \"1-0\"]\n\n1. e4 { [%clk 0:03:00] } 1... e5 $1 (1... c5 { a sideline }) 2. Nf3 1-0\n","chapters":[{"id":"c1","name":"Main line","pgn":"[Event \"Rated blitz game\"]\n[White \"sample_player\"]\n[Black \"sample_opponent\"]\n[Result \"1-0\"]\n\n1. e4 { [%clk 0:03:00] } 1... e5 $1 (1... c5 { a sideline }) 2. Nf3 1-0\n"},{"id":"c2","name":"Atomic","pgn":"[Event \"Chapter 2\"]\n[Variant \"Atomic\"]\n\n1. Nf3 { [%cal Gf3g5] } f6 *\n"}],"updatedAt":1790000000000}',0,589);
CREATE TABLE tokens (
    username TEXT PRIMARY KEY COLLATE NOCASE,
    encrypted TEXT NOT NULL
  );
CREATE TABLE usage (
    account TEXT NOT NULL COLLATE NOCASE,
    kind TEXT NOT NULL,
    requests INTEGER NOT NULL DEFAULT 0,
    bytesIn INTEGER NOT NULL DEFAULT 0,
    since INTEGER NOT NULL,
    PRIMARY KEY (account, kind)
  );
CREATE TABLE voice_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    source TEXT NOT NULL,
    heard TEXT NOT NULL,
    confidence REAL NOT NULL,
    words TEXT NOT NULL DEFAULT '[]',
    outcome TEXT NOT NULL,
    parsed TEXT,
    expected TEXT,
    fen TEXT,
    retryOf INTEGER
  );
CREATE INDEX idx_games_account_created ON games (account, createdAt DESC);
CREATE INDEX idx_games_created ON games (createdAt DESC);
CREATE INDEX idx_puzzles_rating ON puzzles (rating);
CREATE INDEX idx_runs_kind ON runs (kind, variant, playedAt DESC);
CREATE INDEX idx_voice_log_at ON voice_log (at DESC);
CREATE INDEX idx_reviews_game ON reviews (gameId);
CREATE INDEX idx_games_page ON games (createdAt DESC, account, id);
CREATE INDEX idx_games_account_page ON games (account COLLATE NOCASE, createdAt DESC, id);
CREATE INDEX idx_games_result_page ON games (
    (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END),
    createdAt DESC, account, id);
CREATE INDEX idx_games_account_result_page ON games (account COLLATE NOCASE,
    (CASE WHEN winner IS NULL THEN 'draw' WHEN winner = color THEN 'win' ELSE 'loss' END),
    createdAt DESC, id);
CREATE INDEX idx_game_reviews_key ON game_reviews(reviewKey);
CREATE INDEX idx_archived_games_seq ON archived_games(seq);
CREATE INDEX idx_studies_position ON studies(position);
CREATE INDEX idx_games_summary ON games (account COLLATE NOCASE, opponent COLLATE NOCASE,
    color, winner, rated, opening);
CREATE INDEX idx_archived_games_size ON archived_games(id, length(body));
DELETE FROM "sqlite_sequence";
INSERT INTO "sqlite_sequence" VALUES('runs',2);
COMMIT;
PRAGMA user_version = 36;
