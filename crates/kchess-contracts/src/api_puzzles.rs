macro_rules! with_puzzles_api {
    ($api:ident! { $($areas:tt)* }) => {
        $api! {
            $($areas)*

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
        }
    };
}

pub(crate) use with_puzzles_api;
