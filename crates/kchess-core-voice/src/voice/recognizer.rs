use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
#[doc(hidden)]
pub use kchess_contracts::types::VoiceWord;
#[doc(hidden)]
pub use kchess_contracts::voice::{Heard, Utterance};
use kchess_voice::protocol::Recognized;
use kchess_voice::protocol::{self, Answer, Grammar, MAX_LINE, MAX_PAYLOAD, Tag};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;

use crate::host::{Host, Level};
use kchess_contracts::error::{CoreError, Result};

const STARTUP_DEADLINE: Duration = Duration::from_secs(60);
const REQUEST_DEADLINE: Duration = Duration::from_secs(10);

const UNAVAILABLE: kchess_contracts::said::Said =
    kchess_contracts::said::VOICE_INPUT_ISNT_AVAILABLE_IN_THIS_BUILD;
const NOT_INSTALLED: kchess_contracts::said::Said =
    kchess_contracts::said::THE_OFFLINE_VOICE_MODEL_ISNT_INSTALLED_DOWNLOAD;
const STOPPED: kchess_contracts::said::Said =
    kchess_contracts::said::SPEECH_RECOGNITION_STOPPED_TRY_AGAIN;

struct Helper {
    _killed_on_drop: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Helper {
    async fn send(&mut self, tag: Tag, payload: &[u8]) -> std::io::Result<()> {
        let frame = protocol::frame(tag, payload)
            .ok_or_else(|| std::io::Error::other("request too large"))?;
        self.stdin.write_all(&frame).await?;
        self.stdin.flush().await
    }

    async fn answer(&mut self) -> std::io::Result<Answer> {
        let mut line = Vec::new();
        let read = (&mut self.stdout)
            .take(MAX_LINE)
            .read_until(b'\n', &mut line)
            .await?;
        if read == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "the helper exited",
            ));
        }
        Answer::read(&line).map_err(std::io::Error::other)
    }

    async fn request(&mut self, tag: Tag, payload: &[u8]) -> std::io::Result<Answer> {
        self.send(tag, payload).await?;
        self.answer().await
    }
}

pub struct VoiceRecognizer {
    host: Arc<dyn Host>,
    helper_path: Option<PathBuf>,
    model_dir: PathBuf,
    startup_deadline: Duration,
    request_deadline: Duration,
    helper: Mutex<Option<Helper>>,
}

impl VoiceRecognizer {
    pub fn new(host: Arc<dyn Host>, helper_path: Option<PathBuf>, model_dir: PathBuf) -> Self {
        VoiceRecognizer {
            host,
            helper_path,
            model_dir,
            startup_deadline: STARTUP_DEADLINE,
            request_deadline: REQUEST_DEADLINE,
            helper: Mutex::new(None),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn with_deadlines(mut self, startup: Duration, request: Duration) -> Self {
        self.startup_deadline = startup;
        self.request_deadline = request;
        self
    }

    fn log(&self, level: Level, message: &str) {
        self.host.log(level, "voice", message);
    }

    async fn spawn(&self) -> Result<Helper> {
        let path = self
            .helper_path
            .as_ref()
            .ok_or_else(|| CoreError::new(UNAVAILABLE))?;
        if !tokio::fs::try_exists(&self.model_dir)
            .await
            .unwrap_or(false)
        {
            return Err(CoreError::new(NOT_INSTALLED));
        }
        let mut child = crate::process::spawn(
            Command::new(path)
                .arg(&self.model_dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true),
        )
        .map_err(|cause| {
            self.log(
                Level::Error,
                &format!("Voice helper did not start: {cause}"),
            );
            CoreError::new(UNAVAILABLE)
        })?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(CoreError::new(UNAVAILABLE));
        };
        let mut helper = Helper {
            _killed_on_drop: child,
            stdin,
            stdout: BufReader::new(stdout),
        };
        match tokio::time::timeout(self.startup_deadline, helper.answer()).await {
            Ok(Ok(Answer::Ready(true))) => Ok(helper),
            Ok(Ok(Answer::Error(message))) => {
                self.log(
                    Level::Warn,
                    &format!("Voice helper refused to start: {message}"),
                );
                Err(CoreError::new(
                    kchess_contracts::said::THE_OFFLINE_VOICE_MODEL_COULD_NOT_LOAD,
                ))
            }
            Ok(Ok(_)) => Err(CoreError::new(STOPPED)),
            Ok(Err(cause)) => {
                self.log(
                    Level::Warn,
                    &format!("Voice helper failed to start: {cause}"),
                );
                Err(CoreError::new(STOPPED))
            }
            Err(_) => Err(CoreError::new(
                kchess_contracts::said::THE_VOICE_MODEL_TOOK_TOO_LONG_TO,
            )),
        }
    }

    async fn exchange(&self, tag: Tag, payload: &[u8], deadline: Duration) -> Result<Answer> {
        let mut slot = self.helper.lock().await;
        let mut helper = slot
            .take()
            .ok_or_else(|| CoreError::new(kchess_contracts::said::VOICE_INPUT_ISNT_LISTENING))?;
        match tokio::time::timeout(deadline, helper.request(tag, payload)).await {
            Ok(Ok(Answer::Error(message))) => {
                *slot = Some(helper);
                self.log(
                    Level::Warn,
                    &format!("Speech recognition failed: {message}"),
                );
                Err(CoreError::new(STOPPED))
            }
            Ok(Ok(answer)) => {
                *slot = Some(helper);
                Ok(answer)
            }
            outcome => {
                let cause = match outcome {
                    Ok(Err(cause)) => cause.to_string(),
                    _ => "no answer in time".into(),
                };
                self.log(Level::Warn, &format!("Voice helper stopped: {cause}"));
                Err(CoreError::new(STOPPED))
            }
        }
    }

    pub async fn start(&self, grammar: &[String], sample_rate: f64) -> Result<()> {
        {
            let mut slot = self.helper.lock().await;
            if slot.is_none() {
                *slot = Some(self.spawn().await?);
            }
        }
        let grammar = Grammar {
            sample_rate: sample_rate as f32,
            grammar: grammar.to_vec(),
        };
        let payload = serde_json::to_vec(&grammar).unwrap_or_default();
        if payload.len() > MAX_PAYLOAD {
            return Err(CoreError::new(
                kchess_contracts::said::CHECK_INVALID_VOICE_GRAMMAR,
            ));
        }
        match self
            .exchange(Tag::Grammar, &payload, self.startup_deadline)
            .await?
        {
            Answer::Ok(true) => Ok(()),
            _ => Err(CoreError::new(STOPPED)),
        }
    }

    pub async fn accept(&self, audio: &str) -> Result<Heard> {
        let pcm = STANDARD
            .decode(audio)
            .map_err(|_| CoreError::new(kchess_contracts::said::CHECK_INVALID_AUDIO))?;
        if pcm.len() % 2 != 0 || pcm.len() > MAX_PAYLOAD {
            return Err(CoreError::new(kchess_contracts::said::CHECK_INVALID_AUDIO));
        }
        heard(
            self.exchange(Tag::Audio, &pcm, self.request_deadline)
                .await?,
        )
    }

    pub async fn finish(&self) -> Result<Heard> {
        heard(
            self.exchange(Tag::Final, &[], self.request_deadline)
                .await?,
        )
    }

    pub async fn stop(&self) {
        self.helper.lock().await.take();
    }
}

fn heard(answer: Answer) -> Result<Heard> {
    match answer {
        Answer::Result(result) => Ok(Heard {
            partial: None,
            result: Some(utterance(result)),
        }),
        Answer::Partial(partial) => Ok(Heard {
            partial: Some(partial),
            result: None,
        }),
        _ => Err(CoreError::new(STOPPED)),
    }
}

fn utterance(recognized: Recognized) -> Utterance {
    let words = recognized.words.into_iter();
    Utterance {
        text: recognized.text,
        words: words
            .map(|word| VoiceWord {
                word: word.word,
                conf: word.conf,
            })
            .collect(),
    }
}
