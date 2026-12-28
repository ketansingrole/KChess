crate::union!(
    Appearance {
        System = "system",
        Light = "light",
        Dark = "dark",
    }
);
crate::union!(
    EngineLevel refused crate::said::CHECK_INVALID_ENGINE_LEVEL {
        Beginner = "beginner",
        Novice = "novice",
        Casual = "casual",
        Club = "club",
        StrongClub = "strong-club",
        Expert = "expert",
        Cm = "cm",
        Fm = "fm",
        Im = "im",
        Gm = "gm",
        SuperGm = "super-gm",
        Max = "max",
    }
);
crate::union!(
    SessionKind refused {
        Analysis = "analysis",
        Local = "local",
        Computer = "computer",
        ArchiveComputer = "archive:computer",
        ArchiveBoard = "archive:board",
        ArchiveClock = "archive:clock",
    }
);
crate::union!(
    HistoryKind {
        Computer = "computer",
        Board = "board",
        Clock = "clock",
    }
);

impl HistoryKind {
    pub const fn session(self) -> SessionKind {
        match self {
            HistoryKind::Computer => SessionKind::ArchiveComputer,
            HistoryKind::Board => SessionKind::ArchiveBoard,
            HistoryKind::Clock => SessionKind::ArchiveClock,
        }
    }
}

crate::union!(
    NotificationKind {
        OpponentMove = "opponentMove",
        LowTime = "lowTime",
        GameEvents = "gameEvents",
        ComputerMove = "computerMove",
        Challenge = "challenge",
        Broadcast = "broadcast",
        Following = "following",
        Test = "test",
    }
);
crate::union!(
    ErrorKind {
        Offline = "offline",
        TimedOut = "timedOut",
        RateLimited = "rateLimited",
        Login = "login",
        Refused = "refused",
        NotFound = "notFound",
        Unavailable = "unavailable",
        NoEngine = "noEngine",
        Conflict = "conflict",
        Elsewhere = "elsewhere",
        NoPuzzleDatabase = "noPuzzleDatabase",
        Withheld = "withheld",
        Damaged = "damaged",
    }
);

impl ErrorKind {
    pub fn is_unanswered(self) -> bool {
        matches!(
            self,
            ErrorKind::Offline | ErrorKind::TimedOut | ErrorKind::Unavailable
        )
    }
}

crate::union!(
    TournamentSystem refused crate::said::CHECK_INVALID_TOURNAMENT {
        Arena = "arena",
        Swiss = "swiss",
    }
);

pub const CORRESPONDENCE_DAYS: [f64; 7] = [1.0, 2.0, 3.0, 5.0, 7.0, 10.0, 14.0];
pub const ARENA_CLOCK_MINUTES: &[f64] = &[
    0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 10.0, 15.0, 20.0, 25.0,
    30.0, 40.0, 50.0, 60.0,
];
pub const ARENA_INCREMENTS: &[f64] = &[
    0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 10.0, 15.0, 20.0, 25.0, 30.0, 40.0, 50.0, 60.0,
];
pub const ARENA_DURATIONS: &[f64] = &[
    20.0, 25.0, 30.0, 35.0, 40.0, 45.0, 50.0, 55.0, 60.0, 70.0, 80.0, 90.0, 100.0, 110.0, 120.0,
    150.0, 180.0, 210.0, 240.0, 270.0, 300.0, 330.0, 360.0, 420.0, 480.0, 540.0, 600.0, 720.0,
];
pub const ARENA_WAIT_MINUTES: &[f64] = &[1.0, 2.0, 3.0, 5.0, 10.0, 15.0, 20.0, 30.0, 45.0, 60.0];
pub const PERF_TYPES: &[&str] = &crate::perf::PERF_KEYS;
pub const TV_CHANNELS: [(&str, crate::said::Said); 16] = [
    ("best", crate::said::TV_BEST),
    ("bullet", crate::said::TV_BULLET),
    ("blitz", crate::said::TV_BLITZ),
    ("rapid", crate::said::TV_RAPID),
    ("classical", crate::said::TV_CLASSICAL),
    ("ultraBullet", crate::said::TV_ULTRA_BULLET),
    ("chess960", crate::said::TV_CHESS960),
    ("kingOfTheHill", crate::said::TV_KING_OF_THE_HILL),
    ("threeCheck", crate::said::TV_THREE_CHECK),
    ("antichess", crate::said::TV_ANTICHESS),
    ("atomic", crate::said::TV_ATOMIC),
    ("horde", crate::said::TV_HORDE),
    ("racingKings", crate::said::TV_RACING_KINGS),
    ("crazyhouse", crate::said::TV_CRAZYHOUSE),
    ("bot", crate::said::TV_BOT),
    ("computer", crate::said::TV_COMPUTER),
];

pub const MAX_DOCUMENT: usize = 2_000_000;
pub const MAX_MOVES: usize = 1024;
