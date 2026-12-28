use kchess_contracts::Perf;
use kchess_contracts::check::{
    FideId, FideQuery, FriendList, LichessId, MessageText, NoteText, OptionalAccount, PgnText,
    Username,
};
use kchess_contracts::core_api::SocialApi;
use kchess_contracts::types::{
    ActivityDay, Crosstable, FidePlayer, FideRatingHistory, ImportedGame, LeaderboardEntry,
    LichessGame, LichessRelation, LichessUser, MessageSent, PerfStats, PlayerNote,
    PlayerSuggestion, RelationAction, Reply, TimelineEntry, TopList, UploadedGame,
};

use crate::core::Core;
use kchess_contracts::error::Result;

impl SocialApi for Core {
    async fn player_perf(&self, username: Username, perf: Perf) -> Result<PerfStats> {
        self.services
            .lichess()
            .player_perf(username.as_str(), perf)
            .await
    }

    async fn crosstable(&self, a: Username, b: Username) -> Result<Crosstable> {
        self.services
            .lichess()
            .crosstable(a.as_str(), b.as_str())
            .await
    }

    async fn recent_games(
        &self,
        username: Username,
        rated: Option<bool>,
    ) -> Result<Vec<LichessGame>> {
        let lichess = self.services.lichess();
        lichess
            .recent_games(username.as_str(), rated == Some(true))
            .await
    }

    async fn send_message(
        &self,
        account: Username,
        username: Username,
        text: MessageText,
    ) -> Result<Reply<MessageSent>> {
        let sent = self
            .services
            .lichess()
            .send_message(account.as_str(), username.as_str(), text.as_str())
            .await?;
        Ok(sent.map(|()| MessageSent { sent: true }))
    }

    async fn relation(
        &self,
        account: Username,
        username: Username,
    ) -> Result<Reply<LichessRelation>> {
        self.services
            .lichess()
            .relation(account.as_str(), username.as_str())
            .await
    }

    async fn set_relation(
        &self,
        account: Username,
        username: Username,
        action: RelationAction,
    ) -> Result<Reply<bool>> {
        let done = self
            .services
            .lichess()
            .set_relation(account.as_str(), username.as_str(), action)
            .await?;
        Ok(done.map(|()| true))
    }

    async fn profiles(&self, usernames: FriendList) -> Result<Vec<LichessUser>> {
        self.services.lichess().profiles(usernames.as_slice()).await
    }

    async fn leaderboard(&self, perf: Perf) -> Result<Vec<LeaderboardEntry>> {
        self.services.lichess().leaderboard(perf).await
    }

    async fn search_players(&self, term: Username) -> Result<Vec<PlayerSuggestion>> {
        self.services.lichess().search_players(term.as_str()).await
    }

    async fn search_fide_players(&self, query: FideQuery) -> Result<Vec<FidePlayer>> {
        self.services
            .lichess()
            .search_fide_players(query.as_str())
            .await
    }

    async fn fide_player(&self, id: FideId) -> Result<FidePlayer> {
        self.services.lichess().fide_player(id.get()).await
    }

    async fn fide_ratings(&self, id: FideId) -> Result<FideRatingHistory> {
        self.services.lichess().fide_ratings(id.get()).await
    }

    async fn activity(&self, username: Username) -> Result<Vec<ActivityDay>> {
        self.services.lichess().activity(username.as_str()).await
    }

    async fn timeline(&self) -> Result<Vec<TimelineEntry>> {
        self.services.lichess().timeline().await
    }

    async fn cached_timeline(&self) -> Result<Vec<TimelineEntry>> {
        self.services.lichess().cached_timeline().await
    }

    async fn import_game(&self, account: OptionalAccount, pgn: PgnText) -> Result<ImportedGame> {
        self.services
            .lichess()
            .import_game(account.as_str(), pgn.as_str())
            .await
    }

    async fn bookmarked_games(&self, account: Username) -> Result<Reply<Vec<LichessGame>>> {
        self.services
            .lichess()
            .bookmarked_games(account.as_str())
            .await
    }

    async fn set_bookmark(
        &self,
        account: Username,
        id: LichessId,
        on: bool,
    ) -> Result<Reply<bool>> {
        let done = self
            .services
            .lichess()
            .set_bookmark(account.as_str(), id.as_str(), on)
            .await?;
        Ok(done.map(|()| true))
    }

    async fn imported_games(&self, account: Username) -> Result<Reply<Vec<UploadedGame>>> {
        self.services
            .lichess()
            .imported_games(account.as_str())
            .await
    }

    async fn top_players(&self) -> Result<Vec<TopList>> {
        self.services.lichess().top_players().await
    }

    async fn player_notes(
        &self,
        account: Username,
        username: Username,
    ) -> Result<Reply<Vec<PlayerNote>>> {
        self.services
            .lichess()
            .player_notes(account.as_str(), username.as_str())
            .await
    }

    async fn add_player_note(
        &self,
        account: Username,
        username: Username,
        text: NoteText,
    ) -> Result<Reply<bool>> {
        let done = self
            .services
            .lichess()
            .add_player_note(account.as_str(), username.as_str(), text.as_str())
            .await?;
        Ok(done.map(|()| true))
    }
}
