use kchess_contracts::calls;
use kchess_contracts::check::{SampleRate, VoiceAudio, VoiceGrammar};
use kchess_ui::text;
use kchess_ui_app::log::ResultExt as _;
use std::collections::VecDeque;
use std::sync::Arc;

use futures::future::Shared;
use futures::{FutureExt as _, StreamExt as _};
use gpui_kit::*;
use kchess_contracts::check::VoiceId;
use kchess_contracts::types::{
    VoiceAttemptInput, VoiceAttemptInputFields, VoiceUpdate, VoiceUpdateFields, VoiceWord,
};
pub use kchess_contracts::types::{VoiceOutcome, VoiceSource};
use kchess_contracts::voice as model;

use crate::core::AppCore;

pub(crate) mod bar;
pub mod capture;
pub mod control;
pub mod moves;

pub(crate) use bar::voice_bar;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    Loading,
    Paused,
    Listening,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Denied,
    Missing,
    Model,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub word: String,
    pub conf: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub text: String,
    pub raw: String,
    pub confidence: f64,
    pub words: Vec<Word>,
    pub unclear: bool,
}

impl Heard {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn clear(text: &str) -> Heard {
        Heard {
            text: text.into(),
            raw: text.into(),
            confidence: 1.,
            words: Vec::new(),
            unclear: false,
        }
    }
}

#[derive(Clone, Debug)]
pub enum VoiceEvent {
    Heard { owner: u64, heard: Heard },
    Missed { owner: u64, heard: Heard },
}

impl EventEmitter<VoiceEvent> for Voice {}

enum Request {
    Start {
        grammar: Vec<String>,
        rate: f64,
        epoch: u64,
    },
    Accept {
        audio: String,
        epoch: u64,
    },
    Finish {
        epoch: u64,
    },
    Stop,
}

pub struct Voice {
    owner: Option<u64>,
    next_owner: u64,
    pub state: State,
    pub error: Option<(String, ErrorKind)>,
    pub partial: String,
    pub level: f32,
    pub preparing: String,
    grammar: Vec<String>,
    active: bool,
    push_to_talk: bool,
    held: bool,
    muted: bool,
    epoch: u64,
    ready: bool,
    capture: Option<capture::Capture>,
    rate: f64,
    requests: Option<futures::channel::mpsc::UnboundedSender<Request>>,
    _pump: Option<Task<()>>,
    _opening: Option<Task<()>>,
    _worker: Option<Task<()>>,
}

#[derive(Clone)]
pub(crate) struct VoiceHandle(pub Entity<Voice>);

impl Global for VoiceHandle {}

pub fn handle(cx: &App) -> Entity<Voice> {
    cx.global::<VoiceHandle>().0.clone()
}

type Listener = Arc<dyn Fn(&model::Progress) + Send + Sync>;

pub fn model_status(cx: &App) -> impl Future<Output = Option<model::Status>> + 'static + use<> {
    let status = cx.global::<AppCore>().request(calls::VoiceModelStatus {});
    async move { status.await.warn_on_err() }
}

fn install_model(
    progress: Listener,
    cx: &mut App,
) -> impl Future<Output = Result<(), kchess_contracts::CoreError>> + 'static + use<> {
    let listening = Arc::new(std::sync::Mutex::new(Some(progress)));
    let hearing = Arc::clone(&listening);
    let events = cx.global::<AppCore>().events.clone();
    let reports = cx.subscribe(&events, move |_, event: &crate::core::ClientEvent, _| {
        let listener = hearing.lock().ok().and_then(|listener| listener.clone());
        if let Some(listener) = listener
            && let Some(update) = event.core().and_then(progress_of)
        {
            listener(&update);
        }
    });
    let install = cx.global::<AppCore>().request(calls::VoiceModelInstall {});
    async move {
        let installed = install.await;
        drop(reports);
        if let Ok(mut listener) = listening.lock() {
            listener.take();
        }
        installed.map(|_| ())
    }
}

pub fn delete_model(
    cx: &App,
) -> impl Future<Output = Result<(), kchess_contracts::CoreError>> + 'static + use<> {
    let delete = cx.global::<AppCore>().request(calls::VoiceModelDelete {});
    async move { delete.await.map(|_| ()) }
}

fn progress_of(event: &crate::core::CoreEvent) -> Option<model::Progress> {
    match event {
        crate::core::CoreEvent::VoiceModelProgress(progress) => Some(progress.clone()),
        _ => None,
    }
}

pub fn download_model(
    cx: &App,
) -> impl Future<Output = Result<(), kchess_contracts::said::Said>> + 'static + use<> {
    let install = cx.global::<AppCore>().request(calls::VoiceModelInstall {});
    async move { install.await.map(|_| ()).map_err(|cause| cause.said) }
}

const NOISE_MARKER: &str = "[unk]";

const CLEAR_CONFIDENCE: f64 = 0.6;

pub(crate) fn heard_of(result: &model::Utterance) -> Option<Heard> {
    let raw = result.text.trim().to_string();
    if raw.is_empty() {
        return None;
    }
    let words: Vec<Word> = result
        .words
        .iter()
        .filter(|word| word.word != NOISE_MARKER)
        .map(|word| Word {
            word: word.word.clone(),
            conf: (word.conf * 1000.).round() / 1000.,
        })
        .collect();
    let confidence = if words.is_empty() {
        0.
    } else {
        words.iter().map(|word| word.conf).sum::<f64>() / words.len() as f64
    };
    let text = raw
        .split_whitespace()
        .filter(|word| *word != NOISE_MARKER)
        .collect::<Vec<_>>()
        .join(" ");
    let unclear = text.is_empty() || confidence < CLEAR_CONFIDENCE;
    Some(Heard {
        text,
        raw,
        confidence,
        words,
        unclear,
    })
}

impl Voice {
    pub(crate) fn new_owner(&mut self) -> u64 {
        self.next_owner += 1;
        self.next_owner
    }

    pub(crate) fn owner(&self) -> Option<u64> {
        self.owner
    }

    pub(crate) fn enable(
        &mut self,
        owner: u64,
        grammar: Vec<String>,
        active: bool,
        push_to_talk: bool,
        cx: &mut Context<Self>,
    ) {
        if self.owner != Some(owner) {
            self.disable_now(cx);
        }
        self.owner = Some(owner);
        self.grammar = grammar;
        self.active = active;
        self.push_to_talk = push_to_talk;
        self.held = false;
        self.error = None;
        self.partial.clear();
        if self.capture.is_some() {
            self.reset(cx);
        } else {
            self.open(cx);
        }
        cx.notify();
    }

    pub(crate) fn update(
        &mut self,
        owner: u64,
        grammar: Vec<String>,
        active: bool,
        push_to_talk: bool,
        cx: &mut Context<Self>,
    ) {
        if self.owner != Some(owner) || self.state == State::Error {
            return;
        }
        let changed =
            grammar != self.grammar || active != self.active || push_to_talk != self.push_to_talk;
        self.grammar = grammar;
        self.active = active;
        self.push_to_talk = push_to_talk;
        self.partial.clear();
        if changed && self.capture.is_some() {
            self.held = false;
            self.reset(cx);
        }
        cx.notify();
    }

    pub(crate) fn disable(&mut self, owner: u64, cx: &mut Context<Self>) {
        if self.owner == Some(owner) {
            self.disable_now(cx);
            self.owner = None;
            cx.notify();
        }
    }

    fn disable_now(&mut self, _cx: &mut Context<Self>) {
        self.epoch += 1;
        self.capture = None;
        self._opening = None;
        self._pump = None;
        if let Some(requests) = &self.requests {
            let _ = requests.unbounded_send(Request::Stop);
        }
        self.state = State::Off;
        self.partial.clear();
        self.level = 0.;
        self.held = false;
    }

    pub fn release(&mut self, cx: &mut Context<Self>) {
        if self.owner.is_some() {
            self.disable_now(cx);
            self.owner = None;
            cx.notify();
        }
    }

    pub fn talk(&mut self, held: bool, cx: &mut Context<Self>) {
        if !self.can_talk() || held == self.held {
            return;
        }
        self.held = held;
        if held {
            self.muted = false;
            cx.defer(crate::speech::hush);
            self.reset(cx);
        } else {
            if let Some(requests) = &self.requests {
                let _ = requests.unbounded_send(Request::Finish { epoch: self.epoch });
            }
            self.level = 0.;
            self.state = State::Paused;
        }
        cx.notify();
    }

    pub fn can_talk(&self) -> bool {
        self.active && self.push_to_talk && self.capture.is_some()
    }

    fn listening(&self) -> bool {
        self.wanted() && !self.muted
    }

    fn wanted(&self) -> bool {
        self.active && (!self.push_to_talk || self.held)
    }

    fn mute(&mut self, muted: bool, cx: &mut Context<Self>) {
        if self.muted == muted {
            return;
        }
        self.muted = muted;
        if self.wanted() {
            self.partial.clear();
            self.reset(cx);
        }
    }

    fn open(&mut self, cx: &mut Context<Self>) {
        self.state = State::Loading;
        self.preparing = text::audio::PREPARING_VOICE_INPUT.into();
        cx.notify();
        let (progress, mut progress_updates) =
            futures::channel::mpsc::unbounded::<model::Progress>();
        let listener: Listener = Arc::new(move |update: &model::Progress| {
            let _ = progress.unbounded_send(update.clone());
        });
        let ensure = install_model(listener, cx).map(Some);
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            let watch = {
                let this = this.clone();
                let cx = cx.clone();
                async move {
                    while let Some(update) = progress_updates.next().await {
                        let mut cx = cx.clone();
                        this.update(&mut cx, |this, cx| {
                            this.preparing = match update.phase {
                                model::Phase::Downloading => match update.total {
                                    Some(total) if total > 0 => {
                                        text::audio::downloading_voice_model(
                                            (update.received * 100 / total).min(100),
                                        )
                                    }
                                    _ => text::audio::DOWNLOADING_VOICE_MODEL_ABOUT_40_MB.into(),
                                },
                                model::Phase::Preparing => {
                                    text::audio::PREPARING_VOICE_MODEL.into()
                                }
                                model::Phase::Checking => text::audio::LOADING_VOICE_MODEL.into(),
                            };
                            cx.notify();
                        })
                        .ok();
                    }
                }
            };
            let (ensured, ()) = futures::join!(ensure, watch);
            this.update(cx, |this, cx| {
                if this.epoch != epoch || this.owner.is_none() {
                    return;
                }
                match ensured {
                    Some(Ok(_)) => {
                        this.ready = true;
                        this.open_microphone(cx);
                    }
                    Some(Err(cause)) => this.fail(
                        kchess_ui_app::loading::failure("voice", &cause),
                        ErrorKind::Model,
                        cx,
                    ),
                    None => this.fail(
                        text::audio::THE_VOICE_MODEL_COULD_NOT_DOWNLOAD.into(),
                        ErrorKind::Model,
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_microphone(&mut self, cx: &mut Context<Self>) {
        let opening = capture::start(cx);
        self.adopt_microphone(opening, cx);
    }

    fn adopt_microphone(&mut self, opening: capture::Opening, cx: &mut Context<Self>) {
        let epoch = self.epoch;
        self._opening = Some(cx.spawn(async move |this, cx| {
            let opened = cx.background_spawn(async move { opening.wait() }).await;
            this.update(cx, |this, cx| {
                if this.epoch == epoch && this.owner.is_some() {
                    this.microphone_opened(opened, cx);
                }
            })
            .ok();
        }));
    }

    fn microphone_opened(
        &mut self,
        opened: Result<(capture::Capture, capture::ChunkReceiver), capture::CaptureError>,
        cx: &mut Context<Self>,
    ) {
        let (capture, mut chunks) = match opened {
            Ok(opened) => opened,
            Err(cause) => {
                let kind = match cause {
                    capture::CaptureError::Denied => ErrorKind::Denied,
                    capture::CaptureError::Missing => ErrorKind::Missing,
                    capture::CaptureError::Busy(_) => ErrorKind::Other,
                };
                return self.fail(cause.message(), kind, cx);
            }
        };
        self.rate = capture.sample_rate;
        self.capture = Some(capture);
        self.ensure_worker(cx);
        self._pump = Some(cx.spawn(async move |this, cx| {
            while let Some(chunk) = chunks.next().await {
                let alive = this.update(cx, |this, cx| this.chunk(chunk, cx)).is_ok();
                if !alive {
                    return;
                }
            }
        }));
        self.reset(cx);
    }

    fn chunk(&mut self, chunk: capture::Chunk, cx: &mut Context<Self>) {
        if !self.listening() || self.grammar.is_empty() {
            return;
        }
        self.level = capture::level(&chunk);
        if let Some(requests) = &self.requests {
            let _ = requests.unbounded_send(Request::Accept {
                audio: capture::pcm_base64(&chunk),
                epoch: self.epoch,
            });
        }
        cx.notify();
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        if !self.ready || self.capture.is_none() {
            return;
        }
        self.epoch += 1;
        if self.active
            && !self.grammar.is_empty()
            && let Some(requests) = &self.requests
        {
            let _ = requests.unbounded_send(Request::Start {
                grammar: self.grammar.clone(),
                rate: self.rate,
                epoch: self.epoch,
            });
        }
        self.state = if self.listening() {
            State::Listening
        } else {
            State::Paused
        };
        if !self.listening() {
            self.level = 0.;
        }
        cx.notify();
    }

    fn ensure_worker(&mut self, cx: &mut Context<Self>) {
        if self.requests.is_some() {
            return;
        }
        let (sender, mut queue) = futures::channel::mpsc::unbounded::<Request>();
        self.requests = Some(sender);
        let core = cx.global::<AppCore>().clone();
        self._worker = Some(cx.spawn(async move |this, cx| {
            let mut pending: VecDeque<Request> = VecDeque::new();
            loop {
                let request = match pending.pop_front() {
                    Some(request) => request,
                    None => match queue.next().await {
                        Some(request) => request,
                        None => return,
                    },
                };
                let (call, epoch) = match request {
                    Request::Start {
                        grammar,
                        rate,
                        epoch,
                    } => (
                        core.request(calls::build(|| {
                            Ok(calls::VoiceStart {
                                grammar: VoiceGrammar::new(grammar)?,
                                sample_rate: SampleRate::new(rate)?,
                            })
                        }))
                        .map(|started| started.map(|()| None))
                        .boxed_local(),
                        Some(epoch),
                    ),
                    Request::Accept { audio, epoch } => (
                        core.request(calls::build(|| {
                            Ok(calls::VoiceAccept {
                                audio: VoiceAudio::new(audio)?,
                            })
                        }))
                        .map(|heard| heard.map(Some))
                        .boxed_local(),
                        Some(epoch),
                    ),
                    Request::Finish { epoch } => (
                        core.request(calls::VoiceFinish {})
                            .map(|heard| heard.map(Some))
                            .boxed_local(),
                        Some(epoch),
                    ),
                    Request::Stop => (
                        core.request(calls::VoiceStop {})
                            .map(|stopped| stopped.map(|()| None))
                            .boxed_local(),
                        None,
                    ),
                };
                let answer = call.await;
                let Some(epoch) = epoch else {
                    continue;
                };
                let alive = this
                    .update(cx, |this, cx| this.answered(epoch, answer, cx))
                    .is_ok();
                if !alive {
                    return;
                }
            }
        }));
    }

    fn answered(
        &mut self,
        epoch: u64,
        answer: Result<Option<model::Heard>, kchess_contracts::CoreError>,
        cx: &mut Context<Self>,
    ) {
        if epoch != self.epoch || self.owner.is_none() {
            return;
        }
        let heard = match answer {
            Ok(heard) => heard.unwrap_or_default(),
            Err(cause) => {
                return self.fail(
                    kchess_ui_app::loading::failure("voice", &cause),
                    ErrorKind::Model,
                    cx,
                );
            }
        };
        if let Some(result) = &heard.result {
            self.partial.clear();
            if let (Some(heard), Some(owner)) = (heard_of(result), self.owner) {
                let event = if heard.text.is_empty() {
                    VoiceEvent::Missed { owner, heard }
                } else {
                    VoiceEvent::Heard { owner, heard }
                };
                cx.emit(event);
            }
            if self.epoch == epoch {
                self.reset(cx);
            }
        } else if let Some(partial) = heard.partial {
            self.partial = partial;
            cx.notify();
        }
    }

    fn fail(&mut self, message: String, kind: ErrorKind, cx: &mut Context<Self>) {
        self.capture = None;
        self._pump = None;
        self.state = State::Error;
        self.error = Some((message, kind));
        self.level = 0.;
        cx.notify();
    }

    pub(crate) fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(owner) = self.owner {
            let (grammar, active, push) = (self.grammar.clone(), self.active, self.push_to_talk);
            self.disable_now(cx);
            self.enable(owner, grammar, active, push, cx);
        }
    }
}

pub fn init(cx: &mut App) {
    let voice = cx.new(|_| Voice {
        owner: None,
        next_owner: 0,
        state: State::Off,
        error: None,
        partial: String::new(),
        level: 0.,
        preparing: String::new(),
        grammar: Vec::new(),
        active: false,
        push_to_talk: false,
        held: false,
        muted: false,
        epoch: 0,
        ready: false,
        capture: None,
        rate: 16_000.,
        requests: None,
        _pump: None,
        _opening: None,
        _worker: None,
    });
    let events = cx.global::<AppCore>().events.clone();
    cx.subscribe(&events, {
        let voice = voice.downgrade();
        move |_, event: &crate::core::ClientEvent, cx| {
            if *event == crate::core::ClientEvent::Reconnected {
                voice.update(cx, |voice, cx| voice.reset(cx)).ok();
            }
        }
    })
    .detach();
    if let Some(speech) = crate::speech::handle(cx) {
        let voice = voice.downgrade();
        cx.observe(&speech, move |speech, cx| {
            let speaking = speech.read(cx).is_speaking();
            voice.update(cx, |voice, cx| voice.mute(speaking, cx)).ok();
        })
        .detach();
    }
    cx.set_global(VoiceHandle(voice));
    cx.set_global(crate::SpaceTalks(|cx| handle(cx).read(cx).can_talk()));
}

pub(crate) type Entry = Shared<Task<Option<i64>>>;

pub struct Attempt<'a> {
    pub source: VoiceSource,
    pub heard: &'a Heard,
    pub outcome: VoiceOutcome,
    pub parsed: Option<&'a str>,
    pub expected: Option<&'a str>,
    pub fen: Option<&'a str>,
}

pub fn log(attempt: &Attempt, retry: Option<Entry>, cx: &App) -> Option<Entry> {
    let keep = cx
        .global::<crate::settings::SettingsHandle>()
        .0
        .read(cx)
        .settings
        .core
        .voice_history;
    if !keep {
        return None;
    }
    let heard = attempt.heard;
    let mut record = VoiceAttemptInputFields {
        source: attempt.source,
        heard: heard.raw.chars().take(200).collect(),
        confidence: (heard.confidence.clamp(0., 1.) * 1000.).round() / 1000.,
        words: heard
            .words
            .iter()
            .take(40)
            .map(|word| VoiceWord {
                word: word.word.chars().take(40).collect(),
                conf: word.conf.clamp(0., 1.),
            })
            .collect(),
        outcome: attempt.outcome,
        parsed: attempt
            .parsed
            .map(|parsed| parsed.chars().take(120).collect()),
        expected: attempt.expected.map(str::to_string),
        fen: attempt
            .fen
            .filter(|fen| !fen.is_empty())
            .map(str::to_string),
        retry_of: None,
    };
    let core = cx.global::<AppCore>().clone();
    let entry = cx
        .foreground_executor()
        .spawn(async move {
            if let Some(retry) = retry
                && let Some(id) = retry.await
            {
                record.retry_of = Some(id);
            }
            match core
                .request(calls::build(|| {
                    Ok(calls::SaveVoiceAttempt {
                        attempt: VoiceAttemptInput::new(record)?,
                    })
                }))
                .await
            {
                Ok(id) => Some(id),
                Err(cause) => {
                    crate::log::write(
                        kchess_contracts::Level::Warn,
                        "voice-log",
                        &format!("saving a voice attempt failed: {}", cause.message),
                    );
                    None
                }
            }
        })
        .shared();
    cx.foreground_executor()
        .spawn(entry.clone().map(|_| ()))
        .detach();
    Some(entry)
}

pub(crate) fn amend(entry: Entry, update: VoiceUpdateFields, cx: &App) {
    let core = cx.global::<AppCore>().clone();
    cx.foreground_executor()
        .spawn(async move {
            let Some(id) = entry.await else { return };
            if let Err(cause) = core
                .request(calls::build(|| {
                    Ok(calls::UpdateVoiceAttempt {
                        id: VoiceId::new(id)?,
                        update: VoiceUpdate::new(update)?,
                    })
                }))
                .await
            {
                crate::log::write(
                    kchess_contracts::Level::Warn,
                    "voice-log",
                    &format!("updating a voice attempt failed: {}", cause.message),
                );
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    use super::ErrorKind;
    use super::handle;
    use super::progress_of;
    use super::{heard_of, model};
    use kchess_contracts::CoreError;

    use serde_json::json;

    fn utterance(value: serde_json::Value) -> model::Utterance {
        serde_json::from_value(value).expect("an utterance")
    }

    #[test]
    fn confidence_ignores_noise_markers() {
        let heard = heard_of(&utterance(json!({
            "text": "[unk] e four",
            "words": [
                { "word": "[unk]", "conf": 0.1 },
                { "word": "e", "conf": 0.9 },
                { "word": "four", "conf": 0.7 },
            ],
        })))
        .unwrap();
        assert_eq!(heard.text, "e four");
        assert_eq!(heard.raw, "[unk] e four");
        assert!((heard.confidence - 0.8).abs() < 1e-9);
        assert!(!heard.unclear);
        let noise = heard_of(&utterance(
            json!({ "text": "[unk]", "words": [{ "word": "[unk]", "conf": 1 }] }),
        ))
        .unwrap();
        assert!(noise.text.is_empty() && noise.unclear);
        assert!(heard_of(&utterance(json!({ "text": " ", "words": [] }))).is_none());
    }

    fn started(cx: &mut gpui_kit::TestAppContext) -> kchess_ui_app::tests::TestCore {
        cx.update(|cx| {
            gpui_kit::init(cx);
            let core = kchess_ui_app::tests::start_core(cx);
            kchess_ui_app::settings::init_for_tests(cx);
            super::init(cx);
            core
        })
    }

    #[gpui_kit::test]
    fn the_microphone_opens_without_freezing_the_windows(cx: &mut gpui_kit::TestAppContext) {
        let _core = started(cx);
        let (opening, answer) = super::capture::Opening::pending();
        let voice = cx.update(|cx| handle(cx));
        let waiting = cx.update(|cx| {
            voice.update(cx, |voice, cx| {
                voice.owner = Some(1);
                voice.ready = true;
                voice.state = super::State::Loading;
                let began = std::time::Instant::now();
                voice.adopt_microphone(opening, cx);
                (began.elapsed(), voice.capture.is_some(), voice.state)
            })
        });
        assert!(
            waiting.0 < std::time::Duration::from_secs(1),
            "waited {:?}",
            waiting.0
        );
        assert_eq!((waiting.1, waiting.2), (false, super::State::Loading));
        answer.send(Ok((16_000., "Headset".into()))).unwrap();
        cx.run_until_parked();
        let opened = cx.update(|cx| voice.read(cx).capture.as_ref().map(|c| c.device.clone()));
        assert_eq!(opened.as_deref(), Some("Headset"));
    }

    #[gpui_kit::test]
    fn a_failed_start_says_only_what_the_core_said(cx: &mut gpui_kit::TestAppContext) {
        let _core = started(cx);
        let message = "Voice input isn’t available in this build.";
        let error = cx.update(|cx| {
            let voice = handle(cx);
            voice.update(cx, |voice, cx| {
                voice.owner = Some(1);
                let epoch = voice.epoch;
                voice.answered(
                    epoch,
                    Err(CoreError::new(kchess_contracts::said::Said::data(message))),
                    cx,
                );
                voice.error.clone()
            })
        });
        assert_eq!(error, Some((message.to_string(), ErrorKind::Model)));
    }

    #[gpui_kit::test]
    fn a_reconnect_while_voice_opens_keeps_the_opening(cx: &mut gpui_kit::TestAppContext) {
        let _core = started(cx);
        let (before, after) = cx.update(|cx| {
            handle(cx).update(cx, |voice, cx| {
                voice.owner = Some(1);
                voice.state = super::State::Loading;
                let before = voice.epoch;
                voice.reset(cx);
                (before, voice.epoch)
            })
        });
        assert_eq!(after, before);
    }

    #[gpui_kit::test]
    fn the_microphone_is_deaf_while_kchess_speaks(cx: &mut gpui_kit::TestAppContext) {
        let _core = started(cx);
        cx.update(|cx| {
            handle(cx).update(cx, |voice, cx| {
                (voice.owner, voice.active, voice.ready) = (Some(1), true, true);
                voice.capture = Some(super::capture::Capture::running().0);
                voice.reset(cx);
                let before = voice.epoch;
                assert!(voice.listening());

                voice.mute(true, cx);
                assert!(!voice.listening());
                assert_eq!(voice.state, super::State::Paused);
                assert!(voice.epoch > before, "what was half heard is dropped");

                voice.mute(false, cx);
                assert!(voice.listening());
                assert_eq!(voice.state, super::State::Listening);

                voice.push_to_talk = true;
                voice.mute(true, cx);
                voice.talk(true, cx);
                assert!(voice.listening(), "holding to talk speaks over KChess");
                voice.talk(false, cx);
                let finishing = voice.epoch;
                voice.mute(true, cx);
                voice.mute(false, cx);
                assert_eq!(voice.epoch, finishing, "the last words are still awaited");
            });
        });
    }

    #[test]
    fn only_the_model_s_progress_reaches_its_listener() {
        use crate::core::CoreEvent;
        let report = model::Progress {
            phase: model::Phase::Downloading,
            received: 3,
            total: Some(9),
        };
        assert_eq!(
            progress_of(&CoreEvent::VoiceModelProgress(report.clone())),
            Some(report)
        );
        let puzzles = kchess_contracts::types::PuzzleDbProgress {
            phase: kchess_contracts::types::PuzzleDbPhase::Downloading,
            received: 3,
            kept: 0,
            total: Some(9),
            message: None,
        };
        assert_eq!(progress_of(&CoreEvent::PuzzleDbProgress(puzzles)), None);
    }

    #[gpui_kit::test]
    fn turning_voice_on_starts_preparing_it(cx: &mut gpui_kit::TestAppContext) {
        cx.executor().allow_parking();
        let _core = started(cx);
        let (loading, preparing) = cx.update(|cx| {
            handle(cx).update(cx, |voice, cx| {
                let owner = voice.new_owner();
                voice.enable(owner, Vec::new(), true, false, cx);
                (
                    matches!(voice.state, super::State::Loading),
                    voice.preparing.clone(),
                )
            })
        });
        assert!(loading);
        assert_eq!(preparing, "Preparing voice input…");
    }
}
