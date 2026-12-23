use kchess_contracts::check::{SampleRate, SpokenWords, VoiceAudio, VoiceGrammar};
use kchess_contracts::core_api::VoiceApi;
use kchess_contracts::types::{SpeechLanguage, SpeechRate};
use kchess_contracts::voice::{Heard, Speech, Status};

use crate::core::Core;
use crate::voice::speech::{Manner, speak};
use kchess_contracts::error::{CoreError, Result};

const ELSEWHERE: kchess_contracts::said::Said =
    kchess_contracts::said::VOICE_INPUT_IS_IN_USE_IN_ANOTHER;
const MODEL_IN_USE: kchess_contracts::said::Said =
    kchess_contracts::said::TURN_VOICE_INPUT_OFF_TO_DELETE_ITS;

fn is_mine_or_free(owner: Option<u64>, caller: u64) -> bool {
    owner.is_none_or(|owner| owner == caller)
}

impl Core {
    pub(crate) fn release_voice(&self, connection: u64) {
        if self
            .voice_owner
            .try_lock()
            .is_ok_and(|owner| *owner != Some(connection))
        {
            return;
        }
        let owner = std::sync::Arc::clone(&self.voice_owner);
        let voice = std::sync::Arc::clone(&self.voice);
        crate::tasks::spawn(async move {
            let mut owner = owner.lock().await;
            if *owner == Some(connection) {
                *owner = None;
                voice.stop().await;
            }
        });
    }
}

impl VoiceApi for Core {
    async fn voice_start(&self, grammar: VoiceGrammar, sample_rate: SampleRate) -> Result<()> {
        let mut owner = self.voice_owner.lock().await;
        *owner = Some(crate::connection::current_or_app());
        self.voice
            .start(grammar.as_slice(), sample_rate.get())
            .await
    }

    async fn voice_accept(&self, audio: VoiceAudio) -> Result<Heard> {
        let owner = self.voice_owner.lock().await;
        if !is_mine_or_free(*owner, crate::connection::current_or_app()) {
            return Err(CoreError::new(ELSEWHERE));
        }
        self.voice.accept(audio.as_str()).await
    }

    async fn voice_finish(&self) -> Result<Heard> {
        let owner = self.voice_owner.lock().await;
        if !is_mine_or_free(*owner, crate::connection::current_or_app()) {
            return Err(CoreError::new(ELSEWHERE));
        }
        self.voice.finish().await
    }

    async fn voice_stop(&self) -> Result<()> {
        let mut owner = self.voice_owner.lock().await;
        if is_mine_or_free(*owner, crate::connection::current_or_app()) {
            *owner = None;
            self.voice.stop().await;
        }
        Ok(())
    }

    async fn voice_speak(
        &self,
        words: SpokenWords,
        language: SpeechLanguage,
        rate: SpeechRate,
        systems_language: bool,
    ) -> Result<Speech> {
        let manner = Manner {
            language,
            rate,
            systems_language,
        };
        Ok(speak(words.as_str(), manner).await)
    }

    async fn voice_model_status(&self) -> Result<Status> {
        Ok(self.voice_model.status().await)
    }

    async fn voice_model_install(&self) -> Result<()> {
        let run = crate::background::Run {
            kind: kchess_contracts::types::JobKind::VoiceModel,
            stop: || {},
            stopped: |_: &()| false,
        };
        self.run_job(run, || async {
            self.voice_model.ensure().await?;
            Ok(())
        })
        .await
    }

    async fn voice_model_delete(&self) -> Result<()> {
        let owner = self.voice_owner.lock().await;
        if owner.is_some() {
            return Err(CoreError::new(MODEL_IN_USE));
        }
        self.voice_model.delete().await
    }
}
