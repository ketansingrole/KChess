use serde_json::Value;

pub use crate::api::{Assist, BoxFuture, Method, Param, method};
use crate::api::{answer, core_api, count_error};
use crate::check::*;
use crate::error::CoreError;
use crate::types::*;

core_api! {
    trait StudiesApi {
        #[assist(Lookups)]
        #[check(crate::check::position_lookup)]
        PositionLookup = "positionLookup" fn position_lookup(
            kind: PositionLookupKind,
            fen: Fen;
            options: Option<LookupOptions>
        ) -> crate::types::PositionLookup;
        #[reads(Tablebases)]
        TablebaseStatus = "tablebaseStatus" fn tablebase_status() -> crate::types::TablebaseStatus;
        #[writes(Tablebases)]
        TablebaseInstall = "tablebaseInstall" fn tablebase_install(
        ) -> crate::types::TablebaseStatus;
        TablebaseCancel = "tablebaseCancel" fn tablebase_cancel() -> ();
        WatchJobs = "watchJobs" fn watch_jobs() -> crate::types::Revised<Vec<crate::types::Job>>;
        CancelJob = "cancelJob" fn cancel_job(id: crate::types::JobId) -> bool;
        #[writes(Tablebases)]
        TablebaseDelete = "tablebaseDelete" fn tablebase_delete() -> crate::types::TablebaseStatus;
        LichessStudies = "lichessStudies" fn lichess_studies(
            account: Username
        ) -> Reply<Vec<LichessStudy>>;
        LichessStudyChapters = "lichessStudyChapters" fn lichess_study_chapters(
            account: Username,
            id: LichessId
        ) -> Reply<crate::types::LichessStudyDownload>;
        LichessStudiesExport = "lichessStudiesExport" fn lichess_studies_export(
            account: Username
        ) -> Reply<Vec<crate::types::LichessStudyCopy>>;
        LichessStudyModified = "lichessStudyModified" fn lichess_study_modified(
            account: Username,
            id: LichessId
        ) -> Reply<Option<f64>>;
        LichessStudyChapter = "lichessStudyChapter" fn lichess_study_chapter(
            id: LichessId,
            chapter: StudyId
        ) -> crate::types::ChapterInput;
        SyncLichessStudy = "syncLichessStudy" fn sync_lichess_study(
            request: StudySyncRequest
        ) -> Reply<Vec<crate::types::ChapterInput>>;
        ExportToLichessStudy = "exportToLichessStudy" fn export_to_lichess_study(
            account: Username,
            study_id: StudyId,
            name: ChapterName,
            pgn: PgnText
        ) -> Reply<StudyExport>;
        ExportGame = "exportGame" fn export_game(id: GameId) -> String;
        #[assist(Lookups)]
        MastersGame = "mastersGame" fn masters_game(id: GameId) -> String;
        #[assist(Lookups)]
        OpeningDescription = "openingDescription" fn opening_description(
            moves: Moves
        ) -> Option<crate::types::OpeningDescription>;
        #[assist(Lookups)]
        OpeningPopularity = "openingPopularity" fn opening_popularity(
            moves: Moves
        ) -> Vec<PopularityMonth>;
        #[assist(Analysis)]
        CloudEval = "cloudEval" fn cloud_eval(
            fen: Position,
            lines: Bounded<1, 5>
        ) -> Option<crate::types::CloudEval>;
    }

    trait SettingsApi {
        LoadData = "loadData" fn load_data() -> AppData;
        StoredSettings = "settings" fn stored_settings() -> CoreSettings;
        DesktopSettings = "desktopSettings" fn desktop_settings() -> Settings;
        SaveSettings = "saveSettings" fn save_settings(settings: CoreSettings) -> CoreSettings;
        SaveEnginePath = "saveEnginePath" fn save_engine_path(path: EnginePath) -> CoreSettings;
        #[writes(DesktopSettings)]
        SaveDesktopSettings = "saveDesktopSettings" fn save_desktop_settings(
            settings: Settings;
            base: Option<Settings>
        ) -> Settings;
        SettingsExport = "settingsExport" fn settings_export(path: SettingsFilePath) -> ();
        #[writes(DesktopSettings)]
        SettingsImport = "settingsImport" fn settings_import(path: SettingsFilePath) -> Settings;
    }

    trait AccountsApi {
        #[writes(Accounts)]
        AddAccount = "addAccount" fn add_account(username: Username) -> AppData;
        #[writes(Accounts)]
        Logout = "logout" fn logout(username: Username) -> AppData;
        #[writes(Accounts)]
        LogoutAll = "logoutAll" fn logout_all() -> AppData;
        #[writes(Accounts)]
        RemoveAccount = "removeAccount" fn remove_account(username: Username) -> AppData;
        LoginChecks = "loginChecks" fn login_checks() -> Vec<crate::types::LoginCheck>;
        LichessServer = "lichessServer" fn lichess_server() -> crate::types::LichessServer;
        AccountPreferences = "accountPreferences" fn account_preferences(
            account: Username
        ) -> Reply<crate::types::LichessPreferences>;
        AccountKid = "accountKid" fn account_kid(account: Username) -> Reply<bool>;
        SetAccountKid = "setAccountKid" fn set_account_kid(
            account: Username,
            on: bool
        ) -> Reply<bool>;
    }

    trait ChesscomApi {
        ChesscomAccounts = "chesscomAccounts" fn chesscom_accounts() -> Vec<ChesscomAccount>;
        #[writes(LichessGames, Accounts)]
        AddChesscomAccount = "addChesscomAccount" fn add_chesscom_account(
            username: ChesscomUsername
        ) -> Vec<ChesscomAccount>;
        #[writes(LichessGames, Accounts)]
        RemoveChesscomAccount = "removeChesscomAccount" fn remove_chesscom_account(
            username: ChesscomUsername
        ) -> Vec<ChesscomAccount>;
        #[writes(LichessGames, Accounts)]
        SyncChesscomGames = "syncChesscomGames" fn sync_chesscom_games(;
            username: Option<ChesscomUsername>
        ) -> Vec<ChesscomAccount>;
        ChesscomPlayer = "chesscomPlayer" fn chesscom_player(
            username: ChesscomUsername
        ) -> crate::types::ChesscomPlayer;
    }

    trait GamesApi {
        #[writes(LichessGames, Accounts)]
        SyncGames = "syncGames" fn sync_games(; username: Option<Username>) -> AppData;
        GamePage = "gamePage" fn game_page(
            query: crate::types::GamePageQuery
        ) -> crate::types::GamePage;
        GameLibraryOverview = "gameLibraryOverview" fn game_library_overview(
        ) -> crate::types::GameLibraryOverview;
        Insights = "insights" fn insights(query: InsightsQuery) -> InsightsReport;
        GameRatingHistory = "gameRatingHistory" fn game_rating_history(
            account: GameAccount
        ) -> Vec<RatingSeries>;
        GamePgn = "gamePgn" fn game_pgn(account: GameAccount, id: GameId) -> Option<String>;
        SyncedGame = "syncedGame" fn synced_game(id: GameId) -> Option<LichessGame>;
        CachedProfile = "cachedProfile" fn cached_profile(
            username: Username
        ) -> crate::types::CachedProfile;
        Profile = "profile" fn profile(username: Username) -> LichessUser;
        RatingHistory = "ratingHistory" fn rating_history(username: Username) -> Vec<RatingSeries>;
        #[writes(Accounts)]
        ConnectLichess = "connectLichess" fn connect_lichess() -> ConnectedLichess;
        StayConnected = "stayConnected" fn stay_connected(account: OptionalAccount) -> ();
        #[writes(LichessGames, Accounts, Usage)]
        ClearAccountData = "clearAccountData" fn clear_account_data(
            username: Username
        ) -> AppData;
        Following = "following" fn following() -> FollowingReport;
        #[writes(Accounts)]
        AddFriends = "addFriends" fn add_friends(usernames: FriendList) -> AppData;
        #[writes(Accounts)]
        SetGameAlerts = "setGameAlerts" fn set_game_alerts(username: Username, on: bool) -> AppData;
    }

    trait AiApi {
        AiStatus = "aiStatus" fn ai_status() -> AiConnection;
        AiConnect = "aiConnect" fn ai_connect() -> AiConnection;
        AiDisconnect = "aiDisconnect" fn ai_disconnect() -> AiConnection;
        AiModels = "aiModels" fn ai_models() -> AiModelList;
        AiSetOptions = "aiSetOptions" fn ai_set_options(
            model: Option<AiModelName>,
            effort: AiEffort
        ) -> AiConnection;
        #[assist(Explain)]
        AiExplain = "aiExplain" fn ai_explain(request: AiRequest) -> AiExplanation;
    }

    trait EngineApi {
        EngineStatus = "engineStatus" fn engine_status(;
            variant: Option<crate::Variant>
        ) -> crate::types::EngineStatus;
        #[writes(Engine)]
        InstallEngine = "installEngine" fn install_engine() -> EngineInstalled;
        #[writes(Engine)]
        DeleteEngine = "deleteEngine" fn delete_engine() -> ();
        StopEngine = "stopEngine" fn stop_engine() -> ();
        #[assist(Engine)]
        BestMove = "bestMove" fn best_move(
            moves: Moves,
            level: EngineLevel;
            options: Option<BestMoveOptions>
        ) -> String;
        #[assist(Engine)]
        BestLine = "bestLine" fn best_line(
            moves: Moves;
            options: Option<BestMoveOptions>
        ) -> crate::types::BestLine;
        #[assist(Engine)]
        HumanMove = "humanMove" fn human_move(
            moves: Moves,
            rating: Rating;
            options: Option<BestMoveOptions>
        ) -> String;
        #[reads(HumanModel)]
        HumanModelStatus = "humanModelStatus" fn human_model_status(
        ) -> crate::types::HumanModelStatus;
        #[writes(HumanModel)]
        HumanModelInstall = "humanModelInstall" fn human_model_install(
        ) -> crate::types::HumanModelStatus;
        HumanModelCancel = "humanModelCancel" fn human_model_cancel() -> ();
        #[writes(HumanModel)]
        HumanModelDelete = "humanModelDelete" fn human_model_delete(
        ) -> crate::types::HumanModelStatus;
        #[assist(Analysis)]
        HumanChances = "humanChances" fn human_chances(
            fen: Position,
            rating: Rating
        ) -> Option<Vec<crate::types::HumanChance>>;
        #[assist(Analysis)]
        StartAnalysis = "startAnalysis" fn start_analysis(
            request: AnalysisRequest
        ) -> u64;
        StopAnalysis = "stopAnalysis" fn stop_analysis(;
            kill: Option<bool>,
            client: Option<AnalysisClient>
        ) -> ();
        #[assist(Review)]
        #[check(crate::check::review_get)]
        ReviewGet = "reviewGet" fn review_get(
            fen: Fen,
            moves: Moves;
            variant: Option<crate::Variant>
        ) -> Option<StoredReview>;
        #[assist(Review)]
        ReviewRequest = "reviewRequest" fn review_request(
            request: crate::types::ReviewRequest
        ) -> Option<StoredReview>;
        ReviewCancel = "reviewCancel" fn review_cancel(key: ReviewKey) -> ();
        ReviewStatus = "reviewStatus" fn review_status() -> crate::types::ReviewStatus;
        ReviewSummaries = "reviewSummaries" fn review_summaries(ids: GameIds) -> Keyed<ReviewSummary>;
        TrustEnginePath = "trustEnginePath" fn trust_engine_path(path: String) -> ();
        LichessEngines = "lichessEngines" fn lichess_engines(
            account: Username
        ) -> Reply<Vec<crate::types::LichessEngine>>;
        LichessEngine = "lichessEngine" fn lichess_engine(
            account: Username,
            id: LichessEngineId
        ) -> Reply<crate::types::LichessEngine>;
        #[writes(Engine)]
        RegisterLichessEngine = "registerLichessEngine" fn register_lichess_engine(
            account: Username
        ) -> Reply<crate::types::LichessEngine>;
        #[writes(Engine)]
        RenameLichessEngine = "renameLichessEngine" fn rename_lichess_engine(
            account: Username,
            id: LichessEngineId,
            name: LichessEngineName
        ) -> Reply<crate::types::LichessEngine>;
        #[writes(Engine)]
        DeleteLichessEngine = "deleteLichessEngine" fn delete_lichess_engine(
            account: Username,
            id: LichessEngineId
        ) -> Reply<bool>;
        LichessEngineServing = "lichessEngineServing" fn lichess_engine_serving() -> bool;
        #[writes(Engine)]
        ServeLichessEngines = "serveLichessEngines" fn serve_lichess_engines(on: bool) -> bool;
    }

    trait OnlineApi {
        StartOnline = "startOnline" fn start_online(
            options: OnlineGameOptions
        ) -> StartResult;
        ResumeOnline = "resumeOnline" fn resume_online() -> Option<Resumed>;
        AssistanceStatus = "assistanceStatus" fn assistance_status() -> crate::types::Assistance;
        WatchOnline = "watchOnline" fn watch_online() -> crate::types::Revised<Option<crate::types::OnlineConnection>>;
        WatchOnlineGame = "watchOnlineGame" fn watch_online_game() -> crate::types::Revised<crate::types::GameFacts>;
        CancelOnline = "cancelOnline" fn cancel_online() -> ();
        PlayOnline = "playOnline" fn play_online(
            id: GameId,
            r#move: Uci;
            after: Option<u32>
        ) -> ();
        CorrespondenceTurn = "correspondenceTurn" fn correspondence_turn(
            account: Username,
            id: GameId,
            fen: FullFen
        ) -> u32;
        PlayCorrespondence = "playCorrespondence" fn play_correspondence(
            account: Username,
            id: GameId,
            fen: FullFen,
            plies: u32,
            r#move: Uci
        ) -> ();
        OnlineAction = "onlineAction" fn online_action(
            id: GameId,
            action: crate::types::OnlineAction
        ) -> ();
        OnlineChat = "onlineChat" fn online_chat(id: GameId) -> Vec<ChatLine>;
        SendChat = "sendChat" fn send_chat(id: GameId, room: ChatRoom, text: ChatText) -> ();
        Presence = "presence" fn presence(usernames: PresenceUsers) -> PresenceReport;
        Challenges = "challenges" fn challenges() -> Vec<ChallengeInfo>;
        AcceptChallenge = "acceptChallenge" fn accept_challenge(id: GameId) -> ();
        DeclineChallenge = "declineChallenge" fn decline_challenge(
            id: GameId,
            reason: DeclineReason
        ) -> ();
        CancelChallenge = "cancelChallenge" fn cancel_challenge(id: GameId) -> ();
        CreateGameLink = "createGameLink" fn create_game_link(
            options: OnlineGameOptions
        ) -> Reply<GameLinks>;
        CancelGameLink = "cancelGameLink" fn cancel_game_link(
            account: Username,
            id: GameId
        ) -> Reply<bool>;
        ShowChallenge = "showChallenge" fn show_challenge(
            account: Username,
            id: GameId
        ) -> Reply<ChallengeInfo>;
        OnlineBots = "onlineBots" fn online_bots() -> Vec<OnlineBot>;
        OngoingGames = "ongoingGames" fn ongoing_games() -> Vec<OngoingGame>;
        OpenGame = "openGame" fn open_game(account: Username, id: GameId) -> ();
    }

    trait SocialApi {
        PlayerPerf = "playerPerf" fn player_perf(username: Username, perf: PerfType) -> PerfStats;
        Crosstable = "crosstable" fn crosstable(
            a: Username,
            b: Username
        ) -> crate::types::Crosstable;
        RecentGames = "recentGames" fn recent_games(
            username: Username;
            rated: Option<bool>
        ) -> Vec<LichessGame>;
        SendMessage = "sendMessage" fn send_message(
            account: Username,
            username: Username,
            text: MessageText
        ) -> Reply<MessageSent>;
        Relation = "relation" fn relation(
            account: Username,
            username: Username
        ) -> Reply<LichessRelation>;
        SetRelation = "setRelation" fn set_relation(
            account: Username,
            username: Username,
            action: RelationAction
        ) -> Reply<bool>;
        Profiles = "profiles" fn profiles(usernames: FriendList) -> Vec<LichessUser>;
        Leaderboard = "leaderboard" fn leaderboard(perf: PerfType) -> Vec<LeaderboardEntry>;
        SearchPlayers = "searchPlayers" fn search_players(
            term: Username
        ) -> Vec<PlayerSuggestion>;
        SearchFidePlayers = "searchFidePlayers" fn search_fide_players(
            query: FideQuery
        ) -> Vec<crate::types::FidePlayer>;
        FidePlayer = "fidePlayer" fn fide_player(id: FideId) -> crate::types::FidePlayer;
        FideRatings = "fideRatings" fn fide_ratings(id: FideId) -> FideRatingHistory;
        Activity = "activity" fn activity(username: Username) -> Vec<ActivityDay>;
        Timeline = "timeline" fn timeline() -> Vec<TimelineEntry>;
        ImportGame = "importGame" fn import_game(
            account: OptionalAccount,
            pgn: PgnText
        ) -> ImportedGame;
        BookmarkedGames = "bookmarkedGames" fn bookmarked_games(
            account: Username
        ) -> Reply<Vec<LichessGame>>;
        SetBookmark = "setBookmark" fn set_bookmark(
            account: Username,
            id: LichessId,
            on: bool
        ) -> Reply<bool>;
        ImportedGames = "importedGames" fn imported_games(
            account: Username
        ) -> Reply<Vec<UploadedGame>>;
        TopPlayers = "topPlayers" fn top_players() -> Vec<TopList>;
        PlayerNotes = "playerNotes" fn player_notes(
            account: Username,
            username: Username
        ) -> Reply<Vec<PlayerNote>>;
        AddPlayerNote = "addPlayerNote" fn add_player_note(
            account: Username,
            username: Username,
            text: NoteText
        ) -> Reply<bool>;
    }

    trait SpectateApi {
        TvChannels = "tvChannels" fn tv_channels() -> Vec<TvChannel>;
        Watch = "watch" fn watch(target: WatchTarget) -> u64;
        WatchBroadcast = "watchBroadcast" fn watch_broadcast(round_id: LichessId) -> u64;
        StopWatching = "stopWatching" fn stop_watching(; session: Option<WatchSession>) -> ();
        CurrentGame = "currentGame" fn current_game(username: Username) -> PlayerGame;
        GameChat = "gameChat" fn game_chat(id: GameId) -> Vec<ChatLine>;
        TvChannelGames = "tvChannelGames" fn tv_channel_games(
            channel: TvChannelKey
        ) -> Vec<LiveGame>;
        LiveStreamers = "liveStreamers" fn live_streamers() -> Vec<LiveStreamer>;
        CurrentSimuls = "currentSimuls" fn current_simuls() -> Vec<Simul>;
        LichessPicture = "lichessPicture" fn lichess_picture(
            url: LichessPictureUrl
        ) -> crate::types::LichessPicture;
        WatchPlayersGames = "watchPlayersGames" fn watch_players_games(
            usernames: StreamUsers
        ) -> u64;
        WatchGames = "watchGames" fn watch_games(ids: GameIds) -> u64;
        AddWatchedGames = "addWatchedGames" fn add_watched_games(
            session: WatchSession,
            ids: GameIds
        ) -> ();
        StopGames = "stopGames" fn stop_games(session: WatchSession) -> ();
        Broadcasts = "broadcasts" fn broadcasts(
            ; query: Option<BroadcastQuery>
        ) -> Vec<BroadcastSummary>;
        BroadcastTour = "broadcastTour" fn broadcast_tour(id: LichessId) -> BroadcastTourDetail;
        BroadcastRound = "broadcastRound" fn broadcast_round(id: LichessId) -> BroadcastRoundPlace;
        #[reads(Broadcasts)]
        BroadcastAlerts = "broadcastAlerts" fn broadcast_alerts() -> Vec<BroadcastAlert>;
        #[writes(Broadcasts)]
        SetBroadcastAlert = "setBroadcastAlert" fn set_broadcast_alert(
            tour_id: LichessId,
            on: bool;
            round_id: Option<LichessId>
        ) -> Vec<BroadcastAlert>;
        OfficialBroadcasts = "officialBroadcasts" fn official_broadcasts() -> Vec<BroadcastSummary>;
        UserBroadcasts = "userBroadcasts" fn user_broadcasts(
            username: Username;
            page: Option<BroadcastPageNumber>
        ) -> BroadcastPage;
        MyBroadcastRounds = "myBroadcastRounds" fn my_broadcast_rounds(
            account: Username
        ) -> Reply<Vec<MyBroadcastRound>>;
        BroadcastPlayers = "broadcastPlayers" fn broadcast_players(
            tour_id: LichessId
        ) -> Vec<BroadcastPlayer>;
        BroadcastPlayerGames = "broadcastPlayerGames" fn broadcast_player_games(
            tour_id: LichessId,
            player: BroadcastPlayerId
        ) -> BroadcastPlayerDetail;
        BroadcastTeams = "broadcastTeams" fn broadcast_teams(
            tour_id: LichessId
        ) -> Vec<BroadcastTeam>;
        WatchBroadcastTour = "watchBroadcastTour" fn watch_broadcast_tour(
            tour_id: LichessId;
            group_id: Option<LichessId>
        ) -> u64;
        CreateBroadcast = "createBroadcast" fn create_broadcast(
            account: Username,
            form: BroadcastForm
        ) -> Reply<BroadcastTourDetail>;
        UpdateBroadcast = "updateBroadcast" fn update_broadcast(
            account: Username,
            tour_id: LichessId,
            form: BroadcastForm
        ) -> Reply<bool>;
        CreateBroadcastRound = "createBroadcastRound" fn create_broadcast_round(
            account: Username,
            tour_id: LichessId,
            round: BroadcastRoundForm
        ) -> Reply<BroadcastRoundRef>;
        UpdateBroadcastRound = "updateBroadcastRound" fn update_broadcast_round(
            account: Username,
            round_id: LichessId,
            round: BroadcastRoundForm
        ) -> Reply<BroadcastRoundRef>;
        ResetBroadcastRound = "resetBroadcastRound" fn reset_broadcast_round(
            account: Username,
            round_id: LichessId
        ) -> Reply<bool>;
        PushBroadcastRound = "pushBroadcastRound" fn push_broadcast_round(
            account: Username,
            round_id: LichessId,
            pgn: PgnText
        ) -> Reply<BroadcastPushed>;
    }

    trait TournamentsApi {
        Tournaments = "tournaments" fn tournaments(account: OptionalAccount) -> TournamentList;
        Tournament = "tournament" fn tournament(
            system: TournamentSystem,
            id: TournamentId,
            account: OptionalAccount;
            page: Option<StandingPage>
        ) -> TournamentDetail;
        #[writes(Tournaments)]
        JoinTournament = "joinTournament" fn join_tournament(
            system: TournamentSystem,
            id: TournamentId,
            account: Username;
            password: Option<TournamentPassword>,
            team: Option<TeamId>
        ) -> Reply<bool>;
        #[writes(Tournaments)]
        LeaveTournament = "leaveTournament" fn leave_tournament(
            system: TournamentSystem,
            id: TournamentId,
            account: Username
        ) -> Reply<bool>;
        #[writes(Tournaments)]
        CreateTournament = "createTournament" fn create_tournament(
            account: Username,
            arena: NewArena
        ) -> Reply<TournamentSummary>;
        #[writes(Tournaments)]
        UpdateTournament = "updateTournament" fn update_tournament(
            account: Username,
            id: TournamentId,
            arena: NewArena
        ) -> Reply<TournamentSummary>;
        #[writes(Tournaments)]
        TerminateTournament = "terminateTournament" fn terminate_tournament(
            system: TournamentSystem,
            id: TournamentId,
            account: Username
        ) -> Reply<bool>;
        #[writes(Tournaments)]
        UpdateTeamBattle = "updateTeamBattle" fn update_team_battle(
            account: Username,
            id: TournamentId,
            teams: TeamIds,
            leaders: LeaderCount
        ) -> Reply<bool>;
        TournamentResults = "tournamentResults" fn tournament_results(
            id: TournamentId;
            nb: Option<ResultCount>
        ) -> Vec<TournamentStanding>;
        TournamentTeams = "tournamentTeams" fn tournament_teams(
            id: TournamentId
        ) -> Vec<TeamStanding>;
        CreatedTournaments = "createdTournaments" fn created_tournaments(
            username: Username
        ) -> Vec<TournamentSummary>;
        PlayedTournaments = "playedTournaments" fn played_tournaments(
            username: Username
        ) -> Vec<PlayedTournament>;
        #[writes(Tournaments)]
        CreateSwiss = "createSwiss" fn create_swiss(
            account: Username,
            team: TeamId,
            swiss: NewSwiss
        ) -> Reply<TournamentSummary>;
        #[writes(Tournaments)]
        UpdateSwiss = "updateSwiss" fn update_swiss(
            account: Username,
            id: TournamentId,
            swiss: NewSwiss
        ) -> Reply<TournamentSummary>;
        #[writes(Tournaments)]
        ScheduleSwissRound = "scheduleSwissRound" fn schedule_swiss_round(
            account: Username,
            id: TournamentId,
            date: RoundDate
        ) -> Reply<bool>;
        SwissTrf = "swissTrf" fn swiss_trf(id: TournamentId) -> String;
        BulkPairings = "bulkPairings" fn bulk_pairings(account: Username) -> Reply<Vec<BulkPairing>>;
        BulkPairingShow = "bulkPairing" fn bulk_pairing(
            account: Username,
            id: LichessId
        ) -> Reply<BulkPairing>;
        CreateBulkPairing = "createBulkPairing" fn create_bulk_pairing(
            account: Username,
            pairing: NewBulkPairing
        ) -> Reply<BulkPairing>;
        CancelBulkPairing = "cancelBulkPairing" fn cancel_bulk_pairing(
            account: Username,
            id: LichessId
        ) -> Reply<bool>;
        StartBulkPairingClocks = "startBulkPairingClocks" fn start_bulk_pairing_clocks(
            account: Username,
            id: LichessId
        ) -> Reply<bool>;
        #[writes(GameDb)]
        BulkPairingGames = "bulkPairingGames" fn bulk_pairing_games(
            account: Username,
            id: LichessId,
            name: DatabaseName
        ) -> Reply<GameDbSaved>;
        StartGameClocks = "startGameClocks" fn start_game_clocks(
            game: GameId,
            white: Username,
            black: Username
        ) -> Reply<bool>;
    }

    trait TeamsApi {
        TeamsOf = "teamsOf" fn teams_of(username: Username) -> Vec<LichessTeam>;
        SearchTeams = "searchTeams" fn search_teams(
            ; text: Option<TeamQuery>,
            page: Option<TeamListPage>
        ) -> TeamList;
        Team = "team" fn team(id: TeamId, account: OptionalAccount) -> LichessTeam;
        TeamTournaments = "teamTournaments" fn team_tournaments(
            id: TeamId
        ) -> Vec<TournamentSummary>;
        TeamMembers = "teamMembers" fn team_members(
            id: TeamId,
            account: OptionalAccount
        ) -> Vec<TeamMember>;
        JoinTeam = "joinTeam" fn join_team(
            account: Username,
            id: TeamId;
            message: Option<TeamJoinMessage>,
            password: Option<TeamPassword>
        ) -> Reply<bool>;
        LeaveTeam = "leaveTeam" fn leave_team(account: Username, id: TeamId) -> Reply<bool>;
        TeamUpdates = "teamUpdates" fn team_updates(
            account: Username;
            team: Option<TeamId>,
            page: Option<TeamListPage>
        ) -> Reply<TeamUpdatePage>;
        TeamRequests = "teamRequests" fn team_requests(
            account: Username,
            id: TeamId
        ) -> Reply<Vec<TeamJoinRequest>>;
        AnswerTeamRequest = "answerTeamRequest" fn answer_team_request(
            account: Username,
            id: TeamId,
            username: Username,
            accept: bool
        ) -> Reply<bool>;
        KickTeamMember = "kickTeamMember" fn kick_team_member(
            account: Username,
            id: TeamId,
            username: Username
        ) -> Reply<bool>;
        MessageTeam = "messageTeam" fn message_team(
            account: Username,
            id: TeamId,
            text: MessageText
        ) -> Reply<bool>;
    }

    trait PuzzlesApi {
        PuzzleNext = "puzzleNext" fn puzzle_next(
            request: crate::types::PuzzleRequest
        ) -> Reply<PuzzleDraw>;
        #[writes(Puzzles)]
        PuzzleSolve = "puzzleSolve" fn puzzle_solve(
            request: PuzzleSolveRequest
        ) -> Reply<PuzzleSolveResult>;
        PuzzleDaily = "puzzleDaily" fn puzzle_daily() -> Puzzle;
        PuzzleById = "puzzleById" fn puzzle_by_id(id: PuzzleId) -> Puzzle;
        PuzzleDashboard = "puzzleDashboard" fn puzzle_dashboard(
            account: Username,
            days: Days
        ) -> Reply<crate::types::PuzzleDashboard>;
        PuzzleActivity = "puzzleActivity" fn puzzle_activity(
            account: Username,
            max: ActivityMax
        ) -> Reply<Vec<PuzzleActivityEntry>>;
        PuzzleReplay = "puzzleReplay" fn puzzle_replay(
            account: Username,
            days: Days,
            theme: PuzzleAngle
        ) -> Reply<crate::types::PuzzleReplay>;
        PuzzleRace = "puzzleRace" fn puzzle_race(id: RacerId) -> crate::types::PuzzleRace;
        StormDashboard = "stormDashboard" fn storm_dashboard(
            username: Username,
            days: Days
        ) -> crate::types::StormDashboard;
        #[reads(Puzzles)]
        PuzzleDbStatus = "puzzleDbStatus" fn puzzle_db_status() -> crate::types::PuzzleDbStatus;
        #[writes(Puzzles)]
        PuzzleDbInstall = "puzzleDbInstall" fn puzzle_db_install() -> crate::types::PuzzleDbStatus;
        PuzzleDbCancel = "puzzleDbCancel" fn puzzle_db_cancel() -> ();
        #[writes(Puzzles)]
        PuzzleDbDelete = "puzzleDbDelete" fn puzzle_db_delete() -> crate::types::PuzzleDbStatus;
        LocalPuzzles = "localPuzzles" fn local_puzzles(query: LocalPuzzleQuery) -> Vec<Puzzle>;
        LocalLadder = "localLadder" fn local_ladder(query: LocalLadderQuery) -> Vec<Puzzle>;
        #[writes(Puzzles)]
        RecordPuzzleAttempt = "recordPuzzleAttempt" fn record_puzzle_attempt(
            attempt: PuzzleAttemptInput
        ) -> crate::types::PuzzleProgress;
        PuzzleProgress = "puzzleProgress" fn puzzle_progress(
            query: PuzzleProgressQuery
        ) -> crate::types::PuzzleProgress;
        PuzzleSchedule = "puzzleSchedule" fn puzzle_schedule() -> Vec<crate::types::PuzzleCard>;
        #[reads(Puzzles)]
        PuzzleSets = "puzzleSets" fn puzzle_sets() -> Vec<crate::types::PuzzleSet>;
        #[writes(Puzzles)]
        PuzzleSetMake = "puzzleSetMake" fn puzzle_set_make(
            id: PuzzleSetId,
            query: LocalPuzzleQuery
        ) -> crate::types::PuzzleSet;
        PuzzleSetPuzzles = "puzzleSetPuzzles" fn puzzle_set_puzzles(id: PuzzleSetId) -> Vec<Puzzle>;
        #[writes(Puzzles)]
        PuzzleSetAnswer = "puzzleSetAnswer" fn puzzle_set_answer(
            answer: crate::types::PuzzleSetAnswer
        ) -> crate::types::PuzzleSet;
        #[writes(Puzzles)]
        PuzzleSetDelete = "puzzleSetDelete" fn puzzle_set_delete(id: PuzzleSetId) -> ();
        #[writes(Puzzles)]
        SaveRun = "saveRun" fn save_run(run: RunInput) -> RunSaved;
        RunSummary = "runSummary" fn run_summary(kind: RunKind) -> crate::types::RunSummary;
        RunSchedule = "runSchedule" fn run_schedule(kind: RunKind) -> Vec<crate::types::RunCard>;
        #[writes(Puzzles)]
        ClearRuns = "clearRuns" fn clear_runs(; kind: Option<RunKind>) -> ();
        #[writes(VoiceHistory)]
        SaveVoiceAttempt = "saveVoiceAttempt" fn save_voice_attempt(
            attempt: VoiceAttemptInput
        ) -> i64;
        #[writes(VoiceHistory)]
        UpdateVoiceAttempt = "updateVoiceAttempt" fn update_voice_attempt(
            id: VoiceId,
            update: VoiceUpdate
        ) -> ();
        VoiceHistory = "voiceHistory" fn voice_history(limit: VoiceLimit) -> Vec<VoiceAttempt>;
        #[writes(VoiceHistory)]
        ClearVoiceHistory = "clearVoiceHistory" fn clear_voice_history() -> ();
        VoiceHistoryDocument = "voiceHistoryDocument" fn voice_history_document() -> String;
    }

    trait VoiceApi {
        VoiceStart = "voiceStart" fn voice_start(
            grammar: VoiceGrammar,
            sample_rate: SampleRate
        ) -> ();
        VoiceAccept = "voiceAccept" fn voice_accept(audio: VoiceAudio) -> crate::voice::Heard;
        VoiceFinish = "voiceFinish" fn voice_finish() -> crate::voice::Heard;
        VoiceStop = "voiceStop" fn voice_stop() -> ();
        VoiceSpeak = "voiceSpeak" fn voice_speak(
            words: SpokenWords,
            language: SpeechLanguage,
            rate: SpeechRate,
            systems_language: bool
        ) -> crate::voice::Speech;
        VoiceModelStatus = "voiceModelStatus" fn voice_model_status() -> crate::voice::Status;
        VoiceModelInstall = "voiceModelInstall" fn voice_model_install() -> ();
        VoiceModelDelete = "voiceModelDelete" fn voice_model_delete() -> ();
    }

    trait LibraryApi {
        Library = "library" fn library() -> crate::types::Library;
        #[writes(Studies)]
        StudyCommand = "studyCommand" fn study_command(
            command: crate::types::StudyCommand;
            incremental: Option<bool>,
            based_on: Option<crate::check::ChapterPgn>
        ) -> StudyCommandResult;
        #[writes(Studies)]
        DeleteCloudChapter = "deleteCloudChapter" fn delete_cloud_chapter(
            id: LibraryId,
            chapter: LibraryId
        ) -> Reply<StudyCommandResult>;
        #[writes(PlayedGames)]
        SaveArchivedGame = "saveArchivedGame" fn save_archived_game(game: ArchivedGame) -> ();
        #[writes(PlayedGames)]
        RemoveArchivedGame = "removeArchivedGame" fn remove_archived_game(id: LibraryId) -> ();
        #[writes(Drills)]
        AddMistakes = "addMistakes" fn add_mistakes(
            review_key: ReviewKey;
            color: Option<Side>
        ) -> MistakesAdded;
        #[writes(Drills)]
        PractiseTactic = "practiseTactic" fn practise_tactic(
            query: InsightsQuery,
            tactic: crate::types::MissedTactic
        ) -> MistakesAdded;
        #[writes(Drills)]
        AnswerMistake = "answerMistake" fn answer_mistake(id: LibraryId, solved: bool) -> Vec<Drill>;
        MistakeGames = "mistakeGames" fn mistake_games() -> Vec<MistakeGame>;
        #[writes(Sessions)]
        SaveSession = "saveSession" fn save_session(
            kind: SessionKind,
            session: SessionDocument;
            based_on: Option<crate::check::SessionBase>
        ) -> ();
        #[reads(Tournaments)]
        JoinedTournaments = "joinedTournaments" fn joined_tournaments() -> Vec<JoinedTournament>;
        #[reads(Sessions)]
        Session = "session" fn session(kind: SessionKind) -> Option<SessionDocument>;
        Mistakes = "mistakes" fn mistakes() -> Vec<Drill>;
        PlayedGames = "playedGames" fn played_games() -> Vec<crate::types::PlayedGame>;
        #[reads(Studies)]
        Studies = "studies" fn studies() -> Vec<crate::types::Study>;
        PracticeLibrary = "practiceLibrary" fn practice_library() -> crate::types::Library;
        #[writes(Repertoire)]
        RecordRepertoireMiss = "recordRepertoireMiss" fn record_repertoire_miss(
            key: RepertoireKey,
            fen: Position
        ) -> RepertoireMisses;
        #[writes(Repertoire)]
        ClearRepertoireMisses = "clearRepertoireMisses" fn clear_repertoire_misses(
            key: RepertoireKey
        ) -> ClearedMisses;
        #[writes(Repertoire)]
        RestoreRepertoireMisses = "restoreRepertoireMisses" fn restore_repertoire_misses(
            key: RepertoireKey,
            misses: MissCounts
        ) -> RepertoireMisses;
        #[writes(Repertoire)]
        ReviewRepertoireLine = "reviewRepertoireLine" fn review_repertoire_line(
            key: RepertoireKey,
            line: RepertoireLine,
            correct: bool
        ) -> RepertoireSchedule;
        #[reads(ViewPreferences)]
        ViewPreferences = "viewPreferences" fn view_preferences() -> crate::types::ViewPreferences;
        #[writes(ViewPreferences)]
        SetViewPreference = "setViewPreference" fn set_view_preference(
            preference: ViewPreference
        ) -> ();
        #[reads(Notifications)]
        Notifications = "notifications" fn notifications() -> Vec<NotificationEntry>;
        #[writes(Notifications)]
        RecordNotification = "recordNotification" fn record_notification(
            entry: NotificationInput
        ) -> Vec<NotificationEntry>;
        #[writes(Notifications)]
        MarkNotificationsRead = "markNotificationsRead" fn mark_notifications_read(;
            id: Option<NotificationId>
        ) -> Vec<NotificationEntry>;
        #[writes(Notifications)]
        ClearNotifications = "clearNotifications" fn clear_notifications(;
            id: Option<NotificationId>
        ) -> Vec<NotificationEntry>;
    }

    trait GameDbApi {
        #[reads(GameDb)]
        GameDbStatus = "gameDbStatus" fn game_db_status() -> crate::types::GameDbStatus;
        #[writes(GameDb)]
        GameDbImport = "gameDbImport" fn game_db_import(
            path: PgnFilePath;
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbImported;
        GameDbCancel = "gameDbCancel" fn game_db_cancel() -> ();
        #[writes(GameDb)]
        GameDbDelete = "gameDbDelete" fn game_db_delete(
            database: DatabaseId
        ) -> crate::types::GameDbStatus;
        #[writes(GameDb)]
        GameDbRename = "gameDbRename" fn game_db_rename(
            database: DatabaseId,
            name: DatabaseName
        ) -> crate::types::GameDbStatus;
        #[assist(Lookups)]
        GameDbGames = "gameDbGames" fn game_db_games(query: GameDbQuery) -> GameDbPage;
        #[assist(Lookups)]
        GameDbGame = "gameDbGame" fn game_db_game(
            database: DatabaseId,
            game: GameDbGameId
        ) -> String;
        #[writes(GameDb)]
        GameDbAddGames = "gameDbAddGames" fn game_db_add_games(
            pgn: PgnText;
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbSaved;
        #[writes(GameDb)]
        GameDbReplaceGame = "gameDbReplaceGame" fn game_db_replace_game(
            database: DatabaseId,
            game: GameDbGameId,
            pgn: PgnText
        ) -> GameDbSaved;
        #[writes(GameDb)]
        GameDbDeleteGames = "gameDbDeleteGames" fn game_db_delete_games(
            database: DatabaseId;
            games: Option<GameDbGameIds>,
            search: Option<GameDbQuery>
        ) -> u64;
        #[writes(GameDb)]
        GameDbRestoreDeleted = "gameDbRestoreDeleted" fn game_db_restore_deleted(
            database: DatabaseId
        ) -> GameDbImported;
        #[writes(GameDb)]
        GameDbCopyGames = "gameDbCopyGames" fn game_db_copy_games(
            database: DatabaseId;
            games: Option<GameDbGameIds>,
            search: Option<GameDbQuery>,
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbImported;
        GameDbExport = "gameDbExport" fn game_db_export(
            database: DatabaseId,
            path: PgnSavePath;
            games: Option<GameDbGameIds>,
            search: Option<GameDbQuery>
        ) -> u64;
        #[writes(Studies)]
        GameDbMergeGames = "gameDbMergeGames" fn game_db_merge_games(
            database: DatabaseId;
            games: Option<GameDbGameIds>,
            search: Option<GameDbQuery>,
            study: Option<LibraryId>,
            name: Option<StudyName>
        ) -> GameDbMerged;
        #[assist(Lookups)]
        GameDbOpeningReport = "gameDbOpeningReport" fn game_db_opening_report(
            fen: Fen
        ) -> crate::types::GameDbOpeningReport;
        #[assist(Lookups)]
        GameDbOpeningTrends = "gameDbOpeningTrends" fn game_db_opening_trends(
            fen: Fen
        ) -> crate::types::GameDbOpeningTrends;
        #[assist(Lookups)]
        GameDbSimilar = "gameDbSimilar" fn game_db_similar(
            fen: Fen
        ) -> Vec<crate::types::GameDbSimilarGame>;
        #[assist(Lookups)]
        GameDbStyle = "gameDbStyle" fn game_db_style(
            database: DatabaseId,
            name: PlayerName
        ) -> crate::types::GameDbStyle;
        #[assist(Lookups)]
        GameDbPlayer = "gameDbPlayer" fn game_db_player(
            database: DatabaseId,
            name: PlayerName
        ) -> GameDbPlayerReport;
        #[assist(Lookups)]
        GameDbInsights = "gameDbInsights" fn game_db_insights(
            database: DatabaseId,
            filters: crate::types::InsightsFilters
        ) -> InsightsReport;
        #[assist(Lookups)]
        GameDbEvent = "gameDbEvent" fn game_db_event(
            database: DatabaseId,
            game: GameDbGameId
        ) -> crate::types::GameDbEventReport;
        GameDbDuplicates = "gameDbDuplicates" fn game_db_duplicates(database: DatabaseId) -> u64;
        #[writes(GameDb)]
        GameDbRemoveDuplicates = "gameDbRemoveDuplicates" fn game_db_remove_duplicates(
            database: DatabaseId
        ) -> u64;
        GameDbNameGroups = "gameDbNameGroups" fn game_db_name_groups(
            database: DatabaseId
        ) -> Vec<GameDbNameGroup>;
        #[writes(GameDb)]
        GameDbMergeNames = "gameDbMergeNames" fn game_db_merge_names(
            database: DatabaseId,
            into: PlayerName,
            names: PlayerNames
        ) -> u64;
        #[assist(Lookups)]
        GameDbNovelty = "gameDbNovelty" fn game_db_novelty(
            fen: Fen,
            moves: Moves;
            white: Option<PlayerName>,
            black: Option<PlayerName>,
            database: Option<DatabaseId>,
            game: Option<GameDbGameId>
        ) -> crate::types::GameDbNovelty;
        #[assist(Lookups)]
        GameDbRepertoire = "gameDbRepertoire" fn game_db_repertoire(
            steps: RepertoireSteps
        ) -> Vec<crate::types::GameDbRepertoireCheck>;
        #[assist(Lookups)]
        GameDbRepertoireGames = "gameDbRepertoireGames" fn game_db_repertoire_games(
            steps: RepertoireSteps,
            color: Side
        ) -> crate::types::GameDbRepertoireGames;
        #[assist(Lookups)]
        GameDbRepertoirePlayer = "gameDbRepertoirePlayer" fn game_db_repertoire_player(
            steps: RepertoireSteps,
            color: Side,
            database: DatabaseId
        ) -> crate::types::GameDbRepertoireGames;
        #[assist(Lookups)]
        GameDbYourEndgames = "gameDbYourEndgames" fn game_db_your_endgames(
        ) -> crate::types::YourEndgames;
        #[assist(Lookups)]
        GameDbRepertoireBuild = "gameDbRepertoireBuild" fn game_db_repertoire_build(
            color: Side,
            database: DatabaseId
        ) -> crate::types::GameDbRepertoireBuilt;
        #[writes(GameDb)]
        GameDbMasterInstall = "gameDbMasterInstall" fn game_db_master_install(;
            months: Option<MasterMonths>
        ) -> GameDbImported;
        #[writes(GameDb)]
        GameDbTcecInstall = "gameDbTcecInstall" fn game_db_tcec_install() -> GameDbImported;
        #[writes(GameDb)]
        GameDbBroadcastInstall = "gameDbBroadcastInstall" fn game_db_broadcast_install(
            scope: BroadcastScope,
            id: LichessId;
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbImported;
        #[writes(GameDb)]
        GameDbTournamentInstall = "gameDbTournamentInstall" fn game_db_tournament_install(
            system: TournamentSystem,
            id: TournamentId;
            into: Option<DatabaseId>,
            name: Option<DatabaseName>
        ) -> GameDbImported;
        #[writes(GameDb)]
        GameDbPlayerInstall = "gameDbPlayerInstall" fn game_db_player_install(
            request: PlayerGames
        ) -> GameDbImported;
        GameDbLichessMonths = "gameDbLichessMonths" fn game_db_lichess_months() -> LichessArchive;
        GameDbLichessSize = "gameDbLichessSize" fn game_db_lichess_size(
            month: LichessMonth
        ) -> Option<u64>;
        #[writes(GameDb)]
        GameDbLichessInstall = "gameDbLichessInstall" fn game_db_lichess_install(
            request: LichessGames
        ) -> GameDbImported;
    }

    trait SystemApi {
        Usage = "usage" fn usage() -> UsageReport;
        FreeSpace = "freeSpace" fn free_space() -> Option<u64>;
        ProfileSize = "profileSize" fn profile_size() -> u64;
        LeftoverSize = "leftoverSize" fn leftover_size() -> u64;
        RemoveLeftovers = "removeLeftovers" fn remove_leftovers() -> ();
        #[writes(Usage)]
        ResetUsage = "resetUsage" fn reset_usage() -> ();
        #[writes(Accounts)]
        DeleteAllData = "deleteAllData" fn delete_all_data() -> ();
        CustomThemes = "customThemes" fn custom_themes() -> CustomThemeReport;
        Network = "network" fn network() -> crate::types::NetworkState;
        WatchNetwork = "watchNetwork" fn watch_network() -> crate::types::Revised<crate::types::NetworkState>;
    }
}
