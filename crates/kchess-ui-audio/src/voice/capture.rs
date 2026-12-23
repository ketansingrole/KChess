use kchess_ui::text;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use futures::channel::mpsc;

pub(crate) type Chunk = Vec<f32>;

pub type ChunkReceiver = mpsc::UnboundedReceiver<Chunk>;

type Opened = Result<(f64, String), CaptureError>;

type Running = Sender<()>;

type Stopped = Receiver<()>;

pub struct Capture {
    _running: Running,
    pub sample_rate: f64,
    pub device: String,
}

impl Capture {
    pub(super) fn running() -> (Capture, Stopped) {
        let (running, stopped) = std::sync::mpsc::channel();
        let capture = Capture {
            _running: running,
            sample_rate: 0.,
            device: String::new(),
        };
        (capture, stopped)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CaptureError {
    Missing,
    Denied,
    Busy(String),
}

impl CaptureError {
    pub fn message(&self) -> String {
        match self {
            CaptureError::Missing => text::audio::NO_MICROPHONE_WAS_FOUND_CONNECT_ONE.into(),
            CaptureError::Denied => text::audio::KCHESS_ISNT_ALLOWED_TO_USE_THE.into(),
            CaptureError::Busy(detail) => {
                text::audio::the_microphone_could_not_start_another(detail)
            }
        }
    }
}

pub struct TestAudio(pub PathBuf);

impl gpui_kit::Global for TestAudio {}

fn test_audio(cx: &gpui_kit::App) -> Option<PathBuf> {
    cx.try_global::<TestAudio>()
        .map(|TestAudio(path)| path.clone())
}

pub struct Opening {
    capture: Capture,
    chunks: mpsc::UnboundedReceiver<Chunk>,
    opened: std::sync::mpsc::Receiver<Opened>,
}

impl Opening {
    pub fn wait(self) -> Result<(Capture, mpsc::UnboundedReceiver<Chunk>), CaptureError> {
        let Opening {
            mut capture,
            chunks,
            opened,
        } = self;
        let (sample_rate, device) = await_open(&opened, OPEN_TIMEOUT)?;
        capture.sample_rate = sample_rate;
        capture.device = device;
        Ok((capture, chunks))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn pending() -> (Self, std::sync::mpsc::Sender<Opened>) {
        let (ready, opened) = std::sync::mpsc::channel();
        let (_, chunks) = mpsc::unbounded();
        let (capture, _) = Capture::running();
        (
            Opening {
                capture,
                chunks,
                opened,
            },
            ready,
        )
    }
}

pub fn start(cx: &gpui_kit::App) -> Opening {
    let (sender, receiver) = mpsc::unbounded();
    let (capture, stopped) = Capture::running();
    let (ready, opened) = std::sync::mpsc::channel::<Opened>();
    let opening = Opening {
        capture,
        chunks: receiver,
        opened,
    };
    if let Some(path) = test_audio(cx) {
        match read_wav(&path) {
            Ok((samples, rate)) => {
                std::thread::spawn(move || play_file(samples, rate, sender, &stopped));
                let _ = ready.send(Ok((f64::from(rate), text::audio::TEST_AUDIO.into())));
            }
            Err(cause) => {
                let _ = ready.send(Err(CaptureError::Busy(cause)));
            }
        }
        return opening;
    }
    std::thread::spawn(move || listen(&ready, sender, &stopped));
    opening
}

fn listen(ready: &Sender<Opened>, sender: mpsc::UnboundedSender<Chunk>, stopped: &Stopped) {
    let host = cpal::default_host();
    let Some(device) = host.default_input_device() else {
        let _ = ready.send(Err(CaptureError::Missing));
        return;
    };
    let config = match device.default_input_config() {
        Ok(config) => config,
        Err(cause) => {
            let _ = ready.send(Err(classify(&cause)));
            return;
        }
    };
    let rate = config.sample_rate();
    let channels = usize::from(config.channels()).max(1);
    let chunk_len = chunk_len(rate);
    let mut buffer: Chunk = Vec::with_capacity(chunk_len);
    let mut push = move |mono: f32| {
        buffer.push(mono);
        if buffer.len() >= chunk_len {
            let _ = sender.unbounded_send(std::mem::replace(
                &mut buffer,
                Vec::with_capacity(chunk_len),
            ));
        }
    };
    let failed = |cause: cpal::Error| {
        crate::log::write(
            kchess_contracts::Level::Warn,
            "voice",
            &format!("Microphone: {cause}"),
        );
    };
    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config.into(),
            move |data: &[f32], _| {
                for frame in data.chunks(channels) {
                    push(frame.iter().sum::<f32>() / frame.len() as f32);
                }
            },
            failed,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_input_stream(
            config.into(),
            move |data: &[i16], _| {
                for frame in data.chunks(channels) {
                    let sum: f32 = frame.iter().map(|s| f32::from(*s) / 32768.).sum();
                    push(sum / frame.len() as f32);
                }
            },
            failed,
            None,
        ),
        format => {
            let _ = ready.send(Err(CaptureError::Busy(
                text::audio::unsupported_sample_format(format!("{format:?}")),
            )));
            return;
        }
    };
    let stream = match stream {
        Ok(stream) => stream,
        Err(cause) => {
            let _ = ready.send(Err(classify(&cause)));
            return;
        }
    };
    if let Err(cause) = stream.play() {
        let _ = ready.send(Err(classify(&cause)));
        return;
    }
    let name = device
        .description()
        .map(|description| description.name().to_string())
        .unwrap_or_default();
    if ready.send(Ok((f64::from(rate), name))).is_err() {
        return;
    }
    stopped.recv().ok();
    drop(stream);
}

const OPEN_TIMEOUT: Duration = Duration::from_secs(10);

fn await_open(opened: &Receiver<Opened>, timeout: Duration) -> Opened {
    opened.recv_timeout(timeout).unwrap_or_else(|_| {
        Err(CaptureError::Busy(
            text::audio::THE_MICROPHONE_DID_NOT_ANSWER.into(),
        ))
    })
}

fn classify(cause: &cpal::Error) -> CaptureError {
    match cause.kind() {
        cpal::ErrorKind::PermissionDenied => CaptureError::Denied,
        cpal::ErrorKind::DeviceNotAvailable | cpal::ErrorKind::HostUnavailable => {
            CaptureError::Missing
        }
        _ => CaptureError::Busy(cause.to_string()),
    }
}

const CHUNK_TIME: Duration = Duration::from_millis(100);

fn chunk_len(rate: u32) -> usize {
    (rate / 10).max(1) as usize
}

fn play_file(
    samples: Vec<f32>,
    rate: u32,
    sender: mpsc::UnboundedSender<Chunk>,
    stopped: &Stopped,
) {
    let chunk_len = chunk_len(rate);
    let silence = std::iter::repeat_n(0., chunk_len * 20);
    let all: Vec<f32> = samples.into_iter().chain(silence).collect();
    let chunks = all
        .chunks(chunk_len)
        .map(<[f32]>::to_vec)
        .chain(std::iter::repeat_with(|| vec![0.; chunk_len]));
    for chunk in chunks {
        if sender.unbounded_send(chunk).is_err() {
            return;
        }
        if stopped.recv_timeout(CHUNK_TIME) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
}

pub(crate) fn read_wav(path: &std::path::Path) -> Result<(Vec<f32>, u32), String> {
    let bytes = std::fs::read(path).map_err(|cause| cause.to_string())?;
    parse_wav(&bytes)
}

fn parse_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let invalid = || text::audio::NOT_A_16_BIT_PCM_WAV.to_string();
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(invalid());
    }
    let u16_at = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let u32_at =
        |at: usize| u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    let (mut channels, mut rate, mut bits) = (0u16, 0u32, 0u16);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32_at(at + 4) as usize;
        let body = at + 8;
        if body + len > bytes.len() {
            break;
        }
        if id == b"fmt " && len >= 16 {
            channels = u16_at(body + 2);
            rate = u32_at(body + 4);
            bits = u16_at(body + 14);
        } else if id == b"data" {
            if bits != 16 || channels == 0 {
                return Err(invalid());
            }
            let frame = usize::from(channels) * 2;
            let samples = bytes[body..body + len]
                .chunks_exact(frame)
                .map(|frame| {
                    let sum: f32 = frame
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|s| f32::from(i16::from_le_bytes(*s)) / 32768.)
                        .sum();
                    sum / f32::from(channels)
                })
                .collect();
            return Ok((samples, rate));
        }
        at = body + len + (len & 1);
    }
    Err(invalid())
}

pub(crate) fn wav_of(base64: &str) -> Option<(Vec<f32>, u32)> {
    use base64::Engine as _;
    let wav = base64::engine::general_purpose::STANDARD
        .decode(base64)
        .ok()?;
    parse_wav(&wav)
        .ok()
        .filter(|(samples, _)| !samples.is_empty())
}

pub(crate) fn pcm_base64(audio: &[f32]) -> String {
    use base64::Engine as _;
    let bytes: Vec<u8> = audio
        .iter()
        .flat_map(|sample| ((sample.clamp(-1., 1.) * 32767.).round() as i16).to_le_bytes())
        .collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

const METER_FLOOR_DB: f32 = -60.;
const METER_FULL_DB: f32 = -20.;

pub fn level(audio: &[f32]) -> f32 {
    if audio.is_empty() {
        return 0.;
    }
    let power: f32 = audio.iter().map(|s| s * s).sum::<f32>() / audio.len() as f32;
    if power <= 0. {
        return 0.;
    }
    let db = 10. * power.log10();
    ((db - METER_FLOOR_DB) / (METER_FULL_DB - METER_FLOOR_DB)).clamp(0., 1.)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Nothing,
    Quiet,
}

pub fn heard(loudest: f32, chunks: usize) -> Option<Heard> {
    const SPEECH: f32 = 0.6;
    if chunks >= 30 && loudest <= 0. {
        Some(Heard::Nothing)
    } else if chunks >= 50 && loudest < SPEECH {
        Some(Heard::Quiet)
    } else {
        None
    }
}

impl Heard {
    pub fn message(self, device: &str) -> String {
        let device = if device.is_empty() {
            text::audio::THE_MICROPHONE.as_str()
        } else {
            device
        };
        match self {
            Heard::Nothing => text::audio::no_sound_from_check_that_its(device),
            Heard::Quiet => text::audio::sounds_quiet_speak_up_or_raise(device),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Heard;
    use super::heard;
    use super::level;
    use super::parse_wav;
    use super::pcm_base64;
    use super::*;

    use futures::StreamExt as _;

    fn wav(rate: u32, channels: u16, frames: &[&[i16]]) -> Vec<u8> {
        let data: Vec<u8> = frames
            .iter()
            .flat_map(|frame| frame.iter().flat_map(|sample| sample.to_le_bytes()))
            .collect();
        let block = channels * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        bytes.extend_from_slice(&block.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&data);
        bytes
    }

    #[test]
    fn a_stereo_test_recording_is_heard_as_its_channels_averaged() {
        let path = std::env::temp_dir().join(format!("kchess-voice-{}.wav", std::process::id()));
        std::fs::write(
            &path,
            wav(16_000, 2, &[&[16_384, 0], &[-16_384, -16_384], &[0, 8_192]]),
        )
        .unwrap();
        let read = read_wav(&path);
        std::fs::remove_file(&path).unwrap();
        let (samples, rate) = read.unwrap();
        assert_eq!(rate, 16_000);
        assert_eq!(samples, [0.25, -0.5, 0.125]);
    }

    #[test]
    fn dropping_the_capture_stops_its_test_recording() {
        let (capture, stopped) = Capture::running();
        let (sender, mut chunks) = mpsc::unbounded();
        let playing =
            std::thread::spawn(move || play_file(vec![0.5; 1_600], 16_000, sender, &stopped));
        assert!(futures::executor::block_on(chunks.next()).is_some());
        drop(capture);
        playing.join().unwrap();
    }

    #[test]
    fn a_silent_or_quiet_microphone_is_named() {
        assert_eq!(
            heard(0., 10),
            None,
            "not yet: the player may not have spoken"
        );
        assert_eq!(heard(0., 30), Some(Heard::Nothing));

        assert_eq!(heard(0.5, 30), None);
        assert_eq!(heard(0.5, 50), Some(Heard::Quiet));

        assert_eq!(heard(0.75, 50), None);
        assert!(
            Heard::Nothing
                .message("Headset")
                .starts_with("No sound from Headset.")
        );
        assert!(
            Heard::Quiet
                .message("")
                .starts_with("The microphone sounds quiet.")
        );
    }

    #[gpui_kit::test]
    fn the_recording_the_app_set_plays(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            assert_eq!(super::test_audio(cx), None);
            cx.set_global(super::TestAudio("voice.wav".into()));
            assert_eq!(super::test_audio(cx), Some("voice.wav".into()));
        });
    }

    #[test]
    fn a_wav_reads_as_mono_samples() {
        let (samples, rate) = parse_wav(&wav(16_000, 2, &[&[16384, -16384], &[0, 0]])).unwrap();
        assert_eq!(rate, 16_000);
        assert_eq!(samples, vec![0., 0.]);
        let (mono, _) = parse_wav(&wav(8_000, 1, &[&[16384]])).unwrap();
        assert_eq!(mono, vec![0.5]);
        assert!(parse_wav(b"not a wav").is_err());
    }

    #[test]
    fn samples_travel_as_little_endian_pcm() {
        assert_eq!(pcm_base64(&[0., 1.]), "AAD/fw==");
        assert_eq!(level(&[]), 0.);
        assert_eq!(level(&[0.; 10]), 0.);
        assert!((level(&[0.2; 10]) - 1.).abs() < 1e-6);

        let speech = level(&[0.0316; 10]);
        assert!((speech - 0.75).abs() < 0.01, "{speech}");

        let room = level(&[0.00178; 10]);
        assert!((room - 0.125).abs() < 0.01, "{room}");
        assert_eq!(level(&[0.0005; 10]), 0.);

        assert!(level(&[0.01; 10]) < speech && speech < level(&[0.08; 10]));
    }
}
