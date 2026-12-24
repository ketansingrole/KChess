use super::*;

macro_rules! view_preferences {
    ($(
        $(#[doc = $doc:literal])*
        $field:ident $variant:ident: $ty:ty = $key:literal;
    )*) => {
        #[derive(Serialize, Debug, Clone, Default, PartialEq, schemars::JsonSchema)]
        pub struct ViewPreferences {
            $(
                $(#[doc = $doc])*
                #[serde(rename = $key, skip_serializing_if = "Option::is_none")]
                pub $field: Option<$ty>,
            )*
            #[serde(rename = "anyKept", skip_serializing_if = "std::ops::Not::not")]
            pub any_kept: bool,
        }

        #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
        #[serde(tag = "key", content = "value", remote = "Self")]
        #[schemars(rename = "ViewPreference")]
        pub enum ViewPreference {
            $(
                $(#[doc = $doc])*
                #[serde(rename = $key)]
                $variant(Option<$ty>),
            )*
        }

        pub const VIEW_PREFERENCE_KEYS: &[&str] = &[$($key),*];

        impl ViewPreferences {
            pub fn from_stored(stored: &serde_json::Map<String, Value>) -> ViewPreferences {
                ViewPreferences {
                    $($field: stored
                        .get($key)
                        .filter(|value| !value.is_null())
                        .and_then(|value| <$ty>::deserialize(value).ok()),)*
                    any_kept: !stored.is_empty(),
                }
            }

            pub fn each(&self) -> Vec<ViewPreference> {
                vec![$(ViewPreference::$variant(self.$field.clone())),*]
            }
        }

        impl ViewPreference {
            pub fn key(&self) -> &'static str {
                match self {
                    $(ViewPreference::$variant(_) => $key,)*
                }
            }

            pub fn is_forget(&self) -> bool {
                match self {
                    $(ViewPreference::$variant(value) => value.is_none(),)*
                }
            }

            pub fn current(&self, preferences: &ViewPreferences) -> ViewPreference {
                match self {
                    $(ViewPreference::$variant(_) => {
                        ViewPreference::$variant(preferences.$field.clone())
                    })*
                }
            }

            pub fn apply(self, preferences: &mut ViewPreferences) {
                match self {
                    $(ViewPreference::$variant(value) => preferences.$field = value,)*
                }
            }

            pub fn stored(&self) -> (&'static str, Option<Value>) {
                match self {
                    $(ViewPreference::$variant(value) => (
                        $key,
                        value.as_ref().and_then(|value| serde_json::to_value(value).ok()),
                    ),)*
                }
            }
        }
    };
}

view_preferences! {
    sidebar_open SidebarOpen: bool = "kchess:sidebar-open";
    sidebar_more SidebarMore: bool = "kchess:sidebar-more";
    background_told BackgroundTold: bool = "kchess:background-told";
    palette_recent PaletteRecent: Vec<String> = "kchess:palette-recent";
    interface_zoom InterfaceZoom: u16 = "kchess:interface-zoom";
    interface_language InterfaceLanguage: String = "kchess:interface-language";
    whats_new_seen WhatsNewSeen: String = "kchess:whats-new-seen";
    window_state WindowState: WindowState = "kchess:window-state";
    last_page LastPage: Page = "kchess:last-page";
    online_account OnlineAccount: String = "kchess:online-account";

    explorer Explorer: ExplorerPreferences = "kchess:explorer";

    book_path BookPath: String = "kchess:book-path";
    book_page BookPage: usize = "kchess:book-page";
    books Books: Vec<OpenedBook> = "kchess:books";
    book_split BookSplit: Vec<f32> = "kchess:book-split";
    book_stack BookStack: Vec<f32> = "kchess:book-stack";
    book_engine BookEngine: bool = "kchess:book-engine";

    leaderboard_perf LeaderboardPerf: LeaderboardCategory = "kchess:leaderboard-perf";
    leaderboard_title LeaderboardTitle: LeaderboardTitles = "kchess:leaderboard-title";
    players_recent PlayersRecent: Vec<String> = "kchess:players-recent";
    players_fide PlayersFide: bool = "kchess:players-fide";
    chesscom_players_recent ChesscomPlayersRecent: Vec<String> = "kchess:chesscom-players-recent";
    chat_open ChatOpen: bool = "kchess:chat-open";
    chat_spectators ChatSpectators: bool = "kchess:chat-spectators";

    openings_group OpeningsGroup: OpeningsGroup = "kchess:openings-group";
    recent_openings RecentOpenings: Vec<OpeningChoice> = "kchess:recent-openings";

    analysis_engine AnalysisEngine: bool = "kchess:analysis-engine";
    analysis_lines AnalysisLines: usize = "kchess:analysis-lines";
    analysis_infinite AnalysisInfinite: bool = "kchess:analysis-infinite";
    analysis_arrows AnalysisArrows: bool = "kchess:analysis-arrows";
    analysis_tool AnalysisTool: AnalysisTool = "kchess:analysis-tool";
    analysis_lichess_engine AnalysisLichessEngine: LichessEngineChoice =
        "kchess:analysis-lichess-engine";
    analysis_beside AnalysisBeside: bool = "kchess:analysis-beside";
    analysis_panel_window AnalysisPanelWindow: WindowState = "kchess:analysis-panel-window";
    board_size BoardSize: f32 = "kchess:board-size";

    database Database: DatabasePreferences = "kchess:database";

    puzzle_tab PuzzleTab: PuzzlesTab = "kchess:puzzle-tab";
    puzzle_mode PuzzleMode: PuzzleTrainMode = "kchess:puzzle-mode";
    puzzle_angle PuzzleAngle: String = "kchess:puzzle-angle";
    puzzle_difficulty PuzzleDifficulty: PuzzleDifficulty = "kchess:puzzle-difficulty";
    puzzle_color PuzzleColor: PuzzleColor = "kchess:puzzle-color";
    puzzle_account PuzzleAccount: String = "kchess:puzzle-account";
    puzzle_opening PuzzleOpening: PuzzleOpening = "kchess:puzzle-opening";
    puzzle_history_filter PuzzleHistoryFilter: PuzzleHistoryFilter =
        "kchess:puzzle-history-filter";
    history_source HistorySource: HistorySource = "kchess:history-source";
    history_filter HistoryFilter: HistoryFilter = "kchess:history-filter";
    settings_section SettingsSection: SettingsSection = "kchess:settings-section";
    puzzle_history_unsolved PuzzleHistoryUnsolved: bool = "kchess:puzzle-history-unsolved";
    puzzle_dashboard_days PuzzleDashboardDays: u32 = "kchess:puzzle-dashboard-days";

    watch_tab WatchTab: WatchTab = "kchess:watch-tab";
    watch_channel WatchChannel: String = "kchess:watch-channel";
    broadcast_engine BroadcastEngine: bool = "kchess:broadcast-engine";
    broadcast_engine_lines BroadcastEngineLines: u32 = "kchess:broadcast-engine-lines";
    broadcast_engine_infinite BroadcastEngineInfinite: bool = "kchess:broadcast-engine-infinite";
    broadcast_engine_arrows BroadcastEngineArrows: bool = "kchess:broadcast-engine-arrows";
    broadcast_engine_bar BroadcastEngineBar: bool = "kchess:broadcast-engine-bar";
    broadcast_grid_evaluations BroadcastGridEvaluations: bool =
        "kchess:broadcast-grid-evaluations";

    clock_layout ClockLayout: ClockLayout = "kchess:clock-layout";
    local_mode LocalMode: LocalMode = "kchess:local-mode";
    local_autoflip LocalAutoflip: bool = "kchess:local-autoflip";
    clock_rotation ClockRotation: ClockRotation = "kchess:clock-rotation";

    studies_tab StudiesTab: StudiesTab = "kchess:studies-tab";
    studies_sort StudiesSort: StudiesSort = "kchess:studies-sort";

    practice_tab PracticeTab: PracticeTab = "kchess:practice-tab";
    guess_side GuessSide: ColorName = "kchess:guess-side";
    endgame_view EndgameView: EndgameView = "kchess:endgame-view";
    lesson_view LessonView: LessonView = "kchess:lesson-view";
    knight_length KnightLength: u32 = "kchess:knight-length";
    visualise_length VisualiseLength: u32 = "kchess:visualise-length";
    coordinates_length CoordinatesLength: u32 = "kchess:coordinates-length";
    coordinates_show CoordinatesShow: bool = "kchess:coordinates-show";
    coordinates_on_squares CoordinatesOnSquares: bool = "kchess:coordinates-on-squares";
    coordinates_pieces CoordinatesPieces: bool = "kchess:coordinates-pieces";
    coordinates_limited CoordinatesLimited: bool = "kchess:coordinates-limited";
    coordinates_files CoordinatesFiles: Vec<String> = "kchess:coordinates-files";
    coordinates_ranks CoordinatesRanks: Vec<String> = "kchess:coordinates-ranks";
    repertoire_study RepertoireStudy: RepertoireStudy = "kchess:repertoire-study";
    repertoire_opening RepertoireOpening: OpeningChoice = "kchess:repertoire-opening";
    repertoire_color RepertoireColor: ColorName = "kchess:repertoire-color";
    repertoire_chapter RepertoireChapter: RepertoireChapter = "kchess:repertoire-chapter";
    repertoire_rating RepertoireRating: u32 = "kchess:repertoire-rating";
}

impl<'de> Deserialize<'de> for ViewPreferences {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let sent = serde_json::Map::<String, Value>::deserialize(deserializer)?;
        Ok(ViewPreferences {
            any_kept: sent.get("anyKept").and_then(Value::as_bool) == Some(true),
            ..ViewPreferences::from_stored(&sent)
        })
    }
}

union!(Page {
    Dashboard = "Dashboard",
    Computer = "Computer",
    Local = "Local",
    Puzzles = "Puzzles",
    Practice = "Practice",
    Openings = "Openings",
    Books = "Books",
    Analysis = "Analysis",
    History = "History",
    Studies = "Studies",
    Database = "Database",
    Editor = "Editor",
    Online = "Online",
    Tournaments = "Tournaments",
    Watch = "Watch",
    Insights = "Insights",
    Friends = "Friends",
    Players = "Players",
    Teams = "Teams",
    Settings = "Settings",
});

union!(SettingsSection {
    Appearance = "Appearance",
    Themes = "Themes",
    Sound = "Sound",
    Notifications = "Notifications",
    Gameplay = "Gameplay",
    Gestures = "Gestures",
    Voice = "Voice input",
    Engine = "Chess engine",
    Analysis = "Cloud evaluation",
    Ai = "AI",
    Accounts = "Accounts",
    Online = "Online play",
    Storage = "Storage",
    Updates = "Updates",
});

union!(PuzzlesTab {
    Train = "train",
    Daily = "daily",
    Sets = "sets",
    Rush = "rush",
    Stats = "stats",
    History = "history",
});

union!(WatchTab {
    Tv = "tv",
    Friends = "friends",
    Streamers = "streamers",
    Simuls = "simuls",
    Boards = "boards",
    Broadcasts = "broadcasts",
});

union!(PracticeTab {
    Coordinates = "coordinates",
    Colors = "colors",
    Knight = "knight",
    Visualise = "visualise",
    Lessons = "lessons",
    Endgames = "endgames",
    Openings = "openings",
    Mistakes = "mistakes",
    Guess = "guess",
});

union!(HistorySource {
    Computer = "Computer",
    Board = "Board",
    Lichess = "Lichess",
    Bookmarks = "Bookmarks",
    Imported = "Imported",
});

union!(HistoryFilter {
    All = "All",
    Win = "Win",
    Loss = "Loss",
    White = "White",
    Black = "Black",
    Draw = "Draw",
    Unfinished = "Unfinished",
});

union!(AnalysisTool {
    Moves = "moves",
    Review = "review",
    Explorer = "explorer",
});

union!(OpeningsGroup {
    E4 = "e4",
    D4 = "d4",
    Flank = "flank",
    Other = "other",
});

union!(StudiesTab {
    Device = "device",
    Lichess = "lichess",
});

union!(StudiesSort {
    Recent = "recent",
    Name = "name",
});

union!(PuzzleHistoryFilter {
    All = "all",
    Practice = "practice",
    Offline = "offline",
    Rated = "rated",
    Lichess = "lichess",
});

union!(LeaderboardTitles {
    All = "all",
    Titled = "titled",
    Gm = "GM",
    Im = "IM",
    Fm = "FM",
    Cm = "CM",
    Nm = "NM",
    Wgm = "WGM",
    Wim = "WIM",
    Wfm = "WFM",
    Wcm = "WCM",
    Lm = "LM",
    Bot = "BOT",
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaderboardCategory {
    Top,
    Perf(Perf),
}

impl LeaderboardCategory {
    pub const fn as_str(self) -> &'static str {
        match self {
            LeaderboardCategory::Top => "top",
            LeaderboardCategory::Perf(perf) => perf.key(),
        }
    }

    pub fn from_key(key: &str) -> Option<LeaderboardCategory> {
        match key {
            "top" => Some(LeaderboardCategory::Top),
            key => Perf::from_key(key).map(LeaderboardCategory::Perf),
        }
    }
}

impl Serialize for LeaderboardCategory {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for LeaderboardCategory {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        LeaderboardCategory::from_key(&key)
            .ok_or_else(|| serde::de::Error::custom(format!("no leaderboard {key}")))
    }
}

impl schemars::JsonSchema for LeaderboardCategory {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "LeaderboardCategory".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string" })
    }
}

macro_rules! named_or_id {
    ($name:ident { $($variant:ident = $wire:literal),+ ; $id:ident }) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name {
            $($variant,)+
            $id(String),
        }

        impl $name {
            pub fn as_str(&self) -> &str {
                match self {
                    $($name::$variant => $wire,)+
                    $name::$id(id) => id,
                }
            }
        }

        impl From<String> for $name {
            fn from(kept: String) -> $name {
                match kept.as_str() {
                    $($wire => $name::$variant,)+
                    _ => $name::$id(kept),
                }
            }
        }

        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer).map($name::from)
            }
        }

        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({ "type": "string" })
            }
        }
    };
}

named_or_id!(EndgameView { Courses = "courses", Drills = "drills", Yours = "yours", Due = "due"; Course });
named_or_id!(LessonView { Courses = "courses"; Course });
named_or_id!(RepertoireStudy { Opening = "opening"; Study });
named_or_id!(RepertoireChapter { All = "all"; Chapter });

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WindowState {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub full_screen: bool,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct OpeningChoice {
    pub name: String,
    pub moves: Vec<String>,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PuzzleOpening {
    pub key: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OpenedBook {
    pub path: String,
    pub page: usize,
    #[serde(default)]
    pub pages: usize,
    #[serde(default)]
    pub opened: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagram: Option<(usize, usize)>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct DatabasePreferences {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<usize>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub filters: std::collections::BTreeMap<String, String>,
}

union!(#[doc = "Whether the over-the-board page shows the board or the clock alone."] LocalMode { Board = "board", Clock = "clock" });
union!(#[doc = "How the clock alone is laid out."] ClockLayout { Horizontal = "horizontal", Vertical = "vertical" });

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default, schemars::JsonSchema)]
#[serde(default)]
pub struct ClockRotation {
    pub top: f64,
    pub bottom: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all = "camelCase")]
pub struct ExplorerPreferences {
    #[serde(deserialize_with = "lenient_kind")]
    pub kind: PositionLookupKind,
    #[serde(deserialize_with = "known_speeds")]
    pub speeds: Vec<Speed>,
    pub ratings: Vec<f64>,
    pub player: String,
    #[serde(
        serialize_with = "kchess_domain::color::by_name::serialize",
        deserialize_with = "lenient_color"
    )]
    #[schemars(with = "kchess_domain::color::ColorName")]
    pub color: Color,
    pub since: String,
    pub follow: bool,
    pub database: String,
    pub db_player: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "kchess_domain::color::option_by_name::serialize",
        deserialize_with = "lenient_side"
    )]
    #[schemars(with = "Option<kchess_domain::color::ColorName>")]
    pub db_color: Option<Color>,
    pub min_elo: u32,
}

impl Default for ExplorerPreferences {
    fn default() -> ExplorerPreferences {
        ExplorerPreferences {
            kind: PositionLookupKind::Opening,
            speeds: vec![Speed::Blitz, Speed::Rapid, Speed::Classical],
            ratings: Vec::new(),
            player: String::new(),
            color: Color::White,
            since: String::new(),
            follow: false,
            database: String::new(),
            db_player: String::new(),
            db_color: None,
            min_elo: 0,
        }
    }
}

fn lenient_kind<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<PositionLookupKind, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(PositionLookupKind::deserialize(value).unwrap_or(PositionLookupKind::Opening))
}

fn known_speeds<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Speed>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|speed| Speed::deserialize(speed).ok())
        .collect())
}

fn lenient_color<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .and_then(kchess_domain::color::from_name)
        .unwrap_or(Color::White))
}

fn lenient_side<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Color>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    Ok(value.as_str().and_then(kchess_domain::color::from_name))
}

impl ExplorerPreferences {
    pub fn options(&self) -> LookupOptionsFields {
        let since = (!self.since.is_empty()).then(|| self.since.clone());
        let kind = self.kind;
        let options = match kind {
            PositionLookupKind::Opening => LookupOptionsFields {
                speeds: Some(self.speeds.clone()),
                ratings: Some(self.ratings.iter().map(|rating| *rating as u32).collect()),
                ..LookupOptionsFields::default()
            },
            PositionLookupKind::Player => LookupOptionsFields {
                player: Some(self.player.trim().to_string()),
                color: Some(self.color),
                speeds: Some(self.speeds.clone()),
                ..LookupOptionsFields::default()
            },
            PositionLookupKind::Database => {
                let player = self.db_player.trim();
                LookupOptionsFields {
                    database: (!self.database.is_empty()).then(|| self.database.clone()),
                    player: (!player.is_empty()).then(|| player.to_string()),
                    color: self.db_color.filter(|_| !player.is_empty()),
                    min_elo: (self.min_elo > 0).then_some(self.min_elo),
                    ..LookupOptionsFields::default()
                }
            }
            _ => LookupOptionsFields::default(),
        };
        let since = match kind {
            PositionLookupKind::Masters | PositionLookupKind::Database => {
                since.map(|since| since.chars().take(4).collect::<String>())
            }
            PositionLookupKind::Tablebase => None,
            _ => since,
        };
        LookupOptionsFields { since, ..options }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const STORED: &str = r#"{
        "kchess:sidebar-open": false,
        "kchess:palette-recent": ["page:analysis", "page:puzzles"],
        "kchess:interface-zoom": 125,
        "kchess:whats-new-seen": "2026.11.3",
        "kchess:window-state": {"x": 10, "y": 20, "width": 1320, "height": 880, "maximized": true, "fullScreen": false},
        "kchess:explorer": {"kind": "masters", "speeds": ["blitz", "hyperbullet"], "ratings": [2000, 2200], "player": "", "color": "black", "since": "2020-01", "follow": true, "database": "", "dbPlayer": "", "minElo": 0},
        "kchess:books": [{"path": "/books/a.pdf", "page": 3, "pages": 120, "opened": 1764000000000.0, "diagram": [3, 1]}],
        "kchess:book-split": [0.4, 0.6],
        "kchess:recent-openings": [{"name": "Italian Game", "moves": ["e2e4", "e7e5", "g1f3"]}],
        "kchess:analysis-lines": 3,
        "kchess:analysis-tool": "review",
        "kchess:board-size": 612.5,
        "kchess:database": {"database": "db-1", "pageSize": 50},
        "kchess:puzzle-opening": {"key": "Italian_Game", "name": "Italian Game"},
        "kchess:puzzle-dashboard-days": 90,
        "kchess:clock-layout": "vertical",
        "kchess:local-mode": "clock",
        "kchess:clock-rotation": {"top": 180, "bottom": 0},
        "kchess:repertoire-opening": {"name": "London System", "moves": ["d2d4"]},
        "kchess:coordinates-files": ["a", "h"],
        "kchess:from-a-later-release": {"anything": 1},
        "kchess:knight-length": "a minute",
        "kchess:watch-tab": 7
    }"#;

    #[test]
    fn preferences_kept_today_load_by_their_types() {
        let read: ViewPreferences = serde_json::from_str(STORED).expect("the preferences");
        assert_eq!(read.sidebar_open, Some(false));
        assert_eq!(read.palette_recent.as_deref().map(<[String]>::len), Some(2));
        assert_eq!(read.interface_zoom, Some(125));
        assert_eq!(read.whats_new_seen.as_deref(), Some("2026.11.3"));
        let window = read.window_state.expect("the window");
        assert_eq!((window.width, window.maximized), (1320., true));
        let explorer = read.explorer.clone().expect("the explorer");
        assert_eq!(explorer.kind, PositionLookupKind::Masters);
        assert_eq!(explorer.speeds, vec![Speed::Blitz]);
        assert_eq!(explorer.color, Color::Black);
        assert_eq!(
            read.books.clone().expect("the books")[0].diagram,
            Some((3, 1))
        );
        assert_eq!(read.book_split, Some(vec![0.4, 0.6]));
        assert_eq!(
            read.recent_openings.clone().expect("the openings")[0]
                .moves
                .len(),
            3
        );
        assert_eq!(read.analysis_lines, Some(3));
        assert_eq!(read.board_size, Some(612.5));
        assert_eq!(
            read.database.clone().expect("the database").page_size,
            Some(50)
        );
        assert_eq!(
            read.puzzle_opening.clone().expect("the opening").key,
            "Italian_Game"
        );
        assert_eq!(read.puzzle_dashboard_days, Some(90));
        assert_eq!(read.clock_layout, Some(ClockLayout::Vertical));
        assert_eq!(read.local_mode, Some(LocalMode::Clock));
        assert_eq!(read.clock_rotation.map(|turned| turned.top), Some(180.));
        assert_eq!(
            read.repertoire_opening.clone().expect("the opening").name,
            "London System"
        );
        assert_eq!(read.coordinates_files, Some(vec!["a".into(), "h".into()]));
        assert_eq!(read.knight_length, None);
        assert_eq!(read.watch_tab, None);
        let again: ViewPreferences =
            serde_json::from_value(serde_json::to_value(&read).unwrap()).unwrap();
        assert_eq!(again, read);
    }

    #[test]
    fn any_kept_preference_counts_even_unread() {
        let stored = json!({ "kchess:from-a-later-release": 1, "kchess:knight-length": "long" });
        let read = ViewPreferences::from_stored(stored.as_object().unwrap());
        assert!(read.any_kept);
        assert_eq!(
            read,
            ViewPreferences {
                any_kept: true,
                ..ViewPreferences::default()
            }
        );
        let sent = serde_json::to_value(&read).unwrap();
        assert_eq!(sent, json!({ "anyKept": true }));
        assert!(
            serde_json::from_value::<ViewPreferences>(sent)
                .unwrap()
                .any_kept
        );
        let none: ViewPreferences = serde_json::from_value(json!({})).unwrap();
        assert!(!none.any_kept);
        assert_eq!(serde_json::to_value(&none).unwrap(), json!({}));
    }

    #[test]
    fn the_puzzle_choice_reads_from_its_old_strings() {
        let read: ViewPreferences = serde_json::from_value(json!({
            "kchess:puzzle-mode": "offline",
            "kchess:puzzle-difficulty": "easier",
            "kchess:puzzle-color": "white",
        }))
        .unwrap();
        assert_eq!(read.puzzle_mode, Some(PuzzleTrainMode::Offline));
        assert_eq!(read.puzzle_difficulty, Some(PuzzleDifficulty::Easier));
        assert_eq!(read.puzzle_color, Some(PuzzleColor::White));
        let change = ViewPreference::PuzzleColor(Some(PuzzleColor::Random));
        assert_eq!(
            change.stored(),
            ("kchess:puzzle-color", Some(json!("random")))
        );
        let unknown: ViewPreferences = serde_json::from_value(json!({
            "kchess:puzzle-mode": "lichess",
            "kchess:puzzle-difficulty": "tough",
            "kchess:puzzle-color": "",
            "kchess:puzzle-angle": "fork",
        }))
        .unwrap();
        assert_eq!(
            (
                unknown.puzzle_mode,
                unknown.puzzle_difficulty,
                unknown.puzzle_color
            ),
            (None, None, None)
        );
        assert_eq!(unknown.puzzle_angle.as_deref(), Some("fork"));
    }

    #[test]
    fn the_views_kept_by_earlier_releases_read_as_their_choices_and_write_back_unchanged() {
        let kept = json!({
            "kchess:last-page": "Analysis",
            "kchess:settings-section": "Voice input",
            "kchess:leaderboard-perf": "top",
            "kchess:leaderboard-title": "GM",
            "kchess:openings-group": "flank",
            "kchess:analysis-tool": "explorer",
            "kchess:puzzle-tab": "rush",
            "kchess:puzzle-history-filter": "offline",
            "kchess:history-source": "Bookmarks",
            "kchess:history-filter": "Win",
            "kchess:watch-tab": "friends",
            "kchess:studies-tab": "lichess",
            "kchess:studies-sort": "name",
            "kchess:practice-tab": "visualise",
            "kchess:guess-side": "black",
            "kchess:endgame-view": "lucena-and-philidor",
            "kchess:lesson-view": "courses",
            "kchess:repertoire-study": "opening",
            "kchess:repertoire-color": "white",
            "kchess:repertoire-chapter": "chapter-7",
        });
        let read = ViewPreferences::from_stored(kept.as_object().unwrap());
        assert_eq!(read.last_page, Some(Page::Analysis));
        assert_eq!(read.settings_section, Some(SettingsSection::Voice));
        assert_eq!(read.leaderboard_perf, Some(LeaderboardCategory::Top));
        assert_eq!(read.leaderboard_title, Some(LeaderboardTitles::Gm));
        assert_eq!(read.openings_group, Some(OpeningsGroup::Flank));
        assert_eq!(read.analysis_tool, Some(AnalysisTool::Explorer));
        assert_eq!(read.puzzle_tab, Some(PuzzlesTab::Rush));
        assert_eq!(
            read.puzzle_history_filter,
            Some(PuzzleHistoryFilter::Offline)
        );
        assert_eq!(read.history_source, Some(HistorySource::Bookmarks));
        assert_eq!(read.history_filter, Some(HistoryFilter::Win));
        assert_eq!(read.watch_tab, Some(WatchTab::Friends));
        assert_eq!(read.studies_tab, Some(StudiesTab::Lichess));
        assert_eq!(read.studies_sort, Some(StudiesSort::Name));
        assert_eq!(read.practice_tab, Some(PracticeTab::Visualise));
        assert_eq!(read.guess_side, Some(ColorName::Black));
        assert_eq!(
            read.endgame_view,
            Some(EndgameView::Course("lucena-and-philidor".into()))
        );
        assert_eq!(read.lesson_view, Some(LessonView::Courses));
        assert_eq!(read.repertoire_study, Some(RepertoireStudy::Opening));
        assert_eq!(read.repertoire_color, Some(ColorName::White));
        assert_eq!(
            read.repertoire_chapter,
            Some(RepertoireChapter::Chapter("chapter-7".into()))
        );
        let written: serde_json::Map<String, Value> = read
            .each()
            .iter()
            .filter_map(|change| {
                let (key, value) = change.stored();
                Some((key.to_string(), value?))
            })
            .collect();
        assert_eq!(Value::Object(written), kept);
    }

    #[test]
    fn a_view_no_release_offers_reads_as_unset() {
        let kept = json!({
            "kchess:last-page": "Arena",
            "kchess:settings-section": "voice input",
            "kchess:leaderboard-perf": "correspondence-960",
            "kchess:leaderboard-title": "gm",
            "kchess:analysis-tool": "notes",
            "kchess:watch-tab": "games",
            "kchess:guess-side": "random",
            "kchess:history-filter": "win",
        });
        let read = ViewPreferences::from_stored(kept.as_object().unwrap());
        assert_eq!(
            read,
            ViewPreferences {
                any_kept: true,
                ..ViewPreferences::default()
            }
        );
    }

    #[test]
    fn an_earlier_auto_zoom_reads_as_unset() {
        let read: ViewPreferences =
            serde_json::from_value(json!({ "kchess:interface-zoom": "auto" })).unwrap();
        assert_eq!(read.interface_zoom, None);
    }

    #[test]
    fn every_name_is_unique_and_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for key in VIEW_PREFERENCE_KEYS {
            assert!(seen.insert(key), "{key} twice");
            let rest = key.strip_prefix("kchess:").expect("kchess:");
            assert!(
                !rest.is_empty()
                    && key.len() <= 100
                    && rest.bytes().all(|b| b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || b == b'-'
                        || b == b':'),
                "{key}"
            );
        }
    }
}
