use kchess_contracts::check::{
    ChatText, FullFen, GameId, OnlineGameOptions, PresenceUsers, Uci, Username,
};
use kchess_contracts::core_api::OnlineApi;
use kchess_contracts::types::{
    Assistance, ChallengeInfo, ChatLine, ChatRoom, DeclineReason, GameLinks, OngoingGame,
    OnlineAction, OnlineBot, OnlineConnection, PresenceReport, Reply, Resumed, Revised,
    StartResult,
};

use crate::core::Core;
use kchess_contracts::error::{CoreError, ErrorKind, Result};

impl Core {
    fn known_challenge(&self, id: &str) -> Result<ChallengeInfo> {
        let found = self.services.online().challenges().get(id);
        found.ok_or_else(|| CoreError::new(NO_LONGER_OPEN))
    }

    fn answered(&self, id: &str, outcome: Result<()>) -> Result<()> {
        let gone = match &outcome {
            Ok(()) => true,
            Err(cause) => cause.kind == Some(ErrorKind::NotFound),
        };
        if gone {
            self.services.online().challenges().remove(id);
        }
        outcome.map_err(|cause| match cause.kind {
            Some(ErrorKind::NotFound) => {
                CoreError::new(NO_LONGER_OPEN).with_kind(ErrorKind::NotFound)
            }
            _ => cause,
        })
    }
}

const NO_LONGER_OPEN: kchess_contracts::said::Said =
    kchess_contracts::said::THAT_CHALLENGE_IS_NO_LONGER_OPEN;

impl OnlineApi for Core {
    async fn start_online(&self, options: OnlineGameOptions) -> Result<StartResult> {
        self.services.online().start(options.options()).await
    }

    async fn resume_online(&self) -> Result<Option<Resumed>> {
        self.services.online().resume_until_answered().await
    }

    async fn assistance_status(&self) -> Result<Assistance> {
        Ok(self.services.online().assistance())
    }

    async fn watch_online(&self) -> Result<Revised<Option<OnlineConnection>>> {
        Ok(self.services.online().revised())
    }

    async fn watch_online_game(&self) -> Result<Revised<kchess_contracts::types::GameFacts>> {
        Ok(self.services.online().game())
    }

    async fn cancel_online(&self) -> Result<()> {
        self.services.online().cancel();
        Ok(())
    }

    async fn play_online(&self, id: GameId, r#move: Uci, after: Option<u32>) -> Result<()> {
        self.services
            .online()
            .move_uci(id.as_str(), &r#move.into_string(), after)
            .await
    }

    async fn correspondence_turn(
        &self,
        account: Username,
        id: GameId,
        fen: FullFen,
    ) -> Result<u32> {
        let online = self.services.online();
        online
            .correspondence_turn(account.as_str(), id.as_str(), fen.as_str())
            .await
    }

    async fn play_correspondence(
        &self,
        account: Username,
        id: GameId,
        fen: FullFen,
        plies: u32,
        r#move: Uci,
    ) -> Result<()> {
        let online = self.services.online();
        online
            .move_correspondence(
                account.as_str(),
                id.as_str(),
                fen.as_str(),
                plies,
                &r#move.into_string(),
            )
            .await
    }

    async fn online_action(&self, id: GameId, action: OnlineAction) -> Result<()> {
        self.services.online().action(id.as_str(), action).await
    }

    async fn online_chat(&self, id: GameId) -> Result<Vec<ChatLine>> {
        self.services.online().chat(id.as_str()).await
    }

    async fn send_chat(&self, id: GameId, room: ChatRoom, text: ChatText) -> Result<()> {
        let online = self.services.online();
        online
            .send_chat(id.as_str(), room.as_str(), text.as_str())
            .await
    }

    async fn presence(&self, usernames: PresenceUsers) -> Result<PresenceReport> {
        self.services.online().presence(usernames.as_slice()).await
    }

    async fn challenges(&self) -> Result<Vec<ChallengeInfo>> {
        Ok(self.services.online().challenges().list())
    }

    async fn accept_challenge(&self, id: GameId) -> Result<()> {
        let challenge = self.known_challenge(id.as_str())?;
        if challenge.direction != kchess_contracts::types::ChallengeDirection::In
            || !challenge.playable
        {
            let problem = challenge
                .problem
                .unwrap_or(kchess_contracts::said::ONLY_CHALLENGES_SENT_TO_YOU_CAN_BE);
            return Err(CoreError::new(problem));
        }
        let accepted = self.services.online().accept_challenge(&challenge).await;
        self.answered(id.as_str(), accepted)
    }

    async fn decline_challenge(&self, id: GameId, reason: DeclineReason) -> Result<()> {
        let challenge = self.known_challenge(id.as_str())?;
        if challenge.direction != kchess_contracts::types::ChallengeDirection::In {
            return Err(CoreError::new(
                kchess_contracts::said::WITHDRAW_YOUR_OWN_CHALLENGE_INSTEAD,
            ));
        }
        let declined = self
            .services
            .online()
            .decline_challenge(&challenge, reason.as_str())
            .await;
        self.answered(id.as_str(), declined)
    }

    async fn cancel_challenge(&self, id: GameId) -> Result<()> {
        let challenge = self.known_challenge(id.as_str())?;
        if challenge.direction != kchess_contracts::types::ChallengeDirection::Out {
            return Err(CoreError::new(
                kchess_contracts::said::DECLINE_A_CHALLENGE_SENT_TO_YOU_INSTEAD,
            ));
        }
        let withdrawn = self.services.online().withdraw_challenge(&challenge).await;
        self.answered(id.as_str(), withdrawn)
    }

    async fn create_game_link(&self, options: OnlineGameOptions) -> Result<Reply<GameLinks>> {
        let options = options.into_options();
        let account = match options.account.clone() {
            Some(account) => account,
            None => self
                .services
                .lichess()
                .connected_accounts()
                .await?
                .into_iter()
                .next()
                .ok_or_else(|| {
                    CoreError::new(
                        kchess_contracts::said::CONNECT_YOUR_LICHESS_ACCOUNT_IN_SETTINGS_ACCOUNTS,
                    )
                })?,
        };
        let lichess = self.services.lichess();
        lichess.create_game_link(&account, &options).await
    }

    async fn cancel_game_link(&self, account: Username, id: GameId) -> Result<Reply<bool>> {
        self.services
            .lichess()
            .cancel_game_link(account.as_str(), id.as_str())
            .await
    }

    async fn show_challenge(&self, account: Username, id: GameId) -> Result<Reply<ChallengeInfo>> {
        let shown = self
            .services
            .lichess()
            .show_challenge(account.as_str(), id.as_str())
            .await?;
        shown.try_map(|raw| {
            self.services
                .online()
                .challenges()
                .shown(account.as_str(), &raw)
        })
    }

    async fn online_bots(&self) -> Result<Vec<OnlineBot>> {
        self.services.lichess().online_bots().await
    }

    async fn ongoing_games(&self) -> Result<Vec<OngoingGame>> {
        self.services.online().ongoing().await
    }

    async fn open_game(&self, account: Username, id: GameId) -> Result<()> {
        self.services
            .online()
            .open(account.as_str(), id.as_str())
            .await
    }
}
