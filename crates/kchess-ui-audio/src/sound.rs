#[cfg(windows)]
mod playing;
mod speaking;
mod synth;

use std::collections::HashMap;
use std::fmt::Display;
use std::io::Cursor;
use std::num::NonZero;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use cpal::traits::{DeviceTrait as _, HostTrait as _};
use gpui_kit::{App, Global};
use kchess_contracts::Level;
use kchess_contracts::types::SoundTheme;
use kchess_domain::color::Color;
use kchess_domain::games::Outcome;
use kchess_domain::variant::Variant;
pub(crate) use speaking::Playing;
use speaking::Speaking;

pub use crate::speech::By;
use rodio::buffer::SamplesBuffer;
use rodio::{Decoder, DeviceSinkBuilder, DeviceSinkError, MixerDeviceSink, Source};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    Move,
    Capture,
    LowTime,
    GenericNotify,
    Victory,
    Defeat,
    Draw,
    Berserk,
    Explosion,
}

enum Clip {
    File(String),
    Made(fn() -> Vec<f32>),
}

impl Sound {
    #[doc(hidden)]
    pub const ALL: [Sound; 9] = [
        Sound::Move,
        Sound::Capture,
        Sound::LowTime,
        Sound::GenericNotify,
        Sound::Victory,
        Sound::Defeat,
        Sound::Draw,
        Sound::Berserk,
        Sound::Explosion,
    ];

    fn file(self) -> &'static str {
        match self {
            Sound::Move => "Move.mp3",
            Sound::Capture => "Capture.mp3",
            Sound::LowTime => "LowTime.mp3",
            Sound::GenericNotify => "GenericNotify.mp3",
            Sound::Victory => "Victory.mp3",
            Sound::Defeat => "Defeat.mp3",
            Sound::Draw => "Draw.mp3",
            Sound::Berserk => "Berserk.mp3",
            Sound::Explosion => "Explosion.mp3",
        }
    }

    fn clip(self, theme: SoundTheme) -> Clip {
        match (theme, self) {
            (SoundTheme::Standard, Sound::Victory) => Clip::Made(synth::victory),
            (SoundTheme::Standard, Sound::Defeat) => Clip::Made(synth::defeat),
            (SoundTheme::Standard, Sound::Draw) => Clip::Made(synth::draw),
            (SoundTheme::Standard, Sound::Berserk) => Clip::Made(synth::berserk),
            (SoundTheme::Standard, Sound::Explosion) => Clip::Made(synth::explosion),
            (SoundTheme::Standard, _) => Clip::File(self.file().into()),
            (themed, _) => Clip::File(format!("{}/{}", themed.as_str(), self.file())),
        }
    }

    pub fn ending(outcome: Outcome, player: Option<Color>) -> Sound {
        match outcome {
            Outcome::Draw => Sound::Draw,
            Outcome::Wins(winner) if player.is_none_or(|player| player == winner) => Sound::Victory,
            Outcome::Wins(_) => Sound::Defeat,
        }
    }
}

enum Request {
    Clip(Sound, SoundTheme, f32),
    Speech(Speaking),
}

struct Player(mpsc::Sender<Request>);

impl Global for Player {}

pub fn init(cx: &mut App) {
    let (sender, queue) = mpsc::channel::<Request>();
    let started = std::thread::Builder::new()
        .name("kchess-sound".into())
        .spawn(move || {
            let mut output = Output::default();
            let mut clips: HashMap<(Sound, SoundTheme), SamplesBuffer> = HashMap::new();
            #[cfg(windows)]
            let playing = playing::Playing::start()
                .inspect_err(|cause| {
                    crate::log::write(
                        Level::Warn,
                        "sound",
                        &format!("the playing signal's thread could not start: {cause}"),
                    );
                })
                .ok();
            while let Ok(request) = queue.recv() {
                let Some(device) = output.ready(open_default) else {
                    continue;
                };
                let source: Box<dyn Source + Send> = match request {
                    Request::Speech(speaking) => Box::new(speaking),
                    Request::Clip(sound, theme, volume) => {
                        let key = (sound, theme);
                        let clip = match clips.get(&key) {
                            Some(clip) => clip.clone(),
                            None => match decode(sound, theme) {
                                Some(clip) => clips.entry(key).or_insert(clip).clone(),
                                None => continue,
                            },
                        };
                        Box::new(clip.amplify(volume))
                    }
                };
                #[cfg(windows)]
                if let Some(playing) = &playing {
                    let wait = playing.before_sound(playing::default_is_bluetooth());
                    if !wait.is_zero() {
                        std::thread::sleep(wait);
                    }
                }
                device.mixer().add(source);
            }
        });
    match started {
        Ok(_) => cx.set_global(Player(sender)),
        Err(cause) => crate::log::write(
            Level::Warn,
            "sound",
            &format!("the sound thread could not start: {cause}"),
        ),
    }
}

struct Output<D> {
    device: Option<(D, Arc<AtomicBool>)>,
    failed: bool,
}

impl<D> Default for Output<D> {
    fn default() -> Self {
        Self {
            device: None,
            failed: false,
        }
    }
}

impl<D> Output<D> {
    fn ready<E: Display>(
        &mut self,
        open: impl FnOnce(Arc<AtomicBool>) -> Result<D, E>,
    ) -> Option<&D> {
        if self
            .device
            .as_ref()
            .is_some_and(|(_, ended)| ended.load(Ordering::Acquire))
        {
            self.device = None;
        }
        if self.device.is_none() {
            let ended = Arc::new(AtomicBool::new(false));
            match open(ended.clone()) {
                Ok(device) => {
                    self.failed = false;
                    self.device = Some((device, ended));
                }
                Err(cause) => {
                    if !self.failed {
                        self.failed = true;
                        crate::log::write(
                            Level::Warn,
                            "sound",
                            &format!("opening the sound device failed: {cause}"),
                        );
                    }
                    return None;
                }
            }
        }
        self.device.as_ref().map(|(device, _)| device)
    }
}

fn stream_error(ended: &AtomicBool, cause: &cpal::Error) {
    use cpal::ErrorKind;
    if matches!(
        cause.kind(),
        ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
    ) {
        return;
    }
    if !ended.swap(true, Ordering::AcqRel) {
        crate::log::write(
            Level::Warn,
            "sound",
            &format!("the sound device stopped, opening it again at the next sound: {cause}"),
        );
    }
}

fn open_default(ended: Arc<AtomicBool>) -> Result<MixerDeviceSink, DeviceSinkError> {
    let on_error = move |cause: cpal::Error| stream_error(&ended, &cause);
    let open = |builder: DeviceSinkBuilder| {
        builder
            .with_error_callback(on_error.clone())
            .open_sink_or_fallback()
    };
    let mut opened = DeviceSinkBuilder::from_default_device()
        .and_then(open)
        .or_else(|first| {
            let Ok(devices) = cpal::default_host().output_devices() else {
                return Err(first);
            };
            devices
                .filter(|device| {
                    device
                        .description()
                        .is_ok_and(|about| about.driver().is_some_and(|driver| driver != "null"))
                })
                .find_map(|device| DeviceSinkBuilder::from_device(device).and_then(open).ok())
                .ok_or(first)
        })?;
    opened.log_on_drop(false);
    Ok(opened)
}

fn decode(sound: Sound, theme: SoundTheme) -> Option<SamplesBuffer> {
    let file = match sound.clip(theme) {
        Clip::File(file) => file,
        Clip::Made(make) => {
            return Some(SamplesBuffer::new(
                NonZero::<u16>::MIN,
                NonZero::new(synth::RATE)?,
                make(),
            ));
        }
    };
    let bytes = crate::clip(&file)?;
    let decoder = match Decoder::new(Cursor::new(bytes)) {
        Ok(decoder) => decoder,
        Err(cause) => {
            crate::log::write(
                Level::Warn,
                "sound",
                &format!("{file} could not be decoded: {cause}"),
            );
            return None;
        }
    };
    let (channels, rate) = (decoder.channels(), decoder.sample_rate());
    Some(SamplesBuffer::new(
        channels,
        rate,
        decoder.collect::<Vec<_>>(),
    ))
}

pub fn move_sound(san: &str, by: By, cx: &mut App) {
    move_sound_in(san, Variant::Standard, by, cx);
}

pub fn move_sound_in(san: &str, variant: Variant, by: By, cx: &mut App) {
    play(move_clip(san, variant), cx);
    crate::speech::say_move(san, by, cx);
}

fn move_clip(san: &str, variant: Variant) -> Sound {
    match (san.contains('x'), variant) {
        (true, Variant::Atomic) => Sound::Explosion,
        (true, _) => Sound::Capture,
        (false, _) => Sound::Move,
    }
}

#[derive(Debug, Default)]
pub struct EndSound {
    over: bool,
}

impl EndSound {
    pub fn opened(over: bool) -> Self {
        Self { over }
    }

    pub fn changed(&mut self, outcome: Option<Outcome>, player: Option<Color>, cx: &mut App) {
        let ended = outcome.is_some() && !self.over;
        self.over = outcome.is_some();
        if ended && let Some(outcome) = outcome {
            end_sound(outcome, player, cx);
        }
    }
}

pub fn end_sound(outcome: Outcome, player: Option<Color>, cx: &mut App) {
    play(Sound::ending(outcome, player), cx);
    crate::speech::say_result(outcome, player, cx);
}

pub fn play(sound: Sound, cx: &mut App) {
    play_at(sound, 1., cx);
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub struct Played(pub Vec<Sound>);

#[cfg(any(test, feature = "test-support"))]
impl Global for Played {}

pub fn play_at(sound: Sound, gain: f64, cx: &mut App) {
    #[cfg(any(test, feature = "test-support"))]
    if cx.has_global::<Played>() {
        cx.global_mut::<Played>().0.push(sound);
    }
    let frontend = &crate::settings::frontend(cx);
    if !frontend.sound_enabled {
        return;
    }
    let volume = (frontend.sound_volume.clamp(0., 1.) * gain) as f32;
    if let Some(player) = cx.try_global::<Player>() {
        let _ = player
            .0
            .send(Request::Clip(sound, frontend.sound_theme, volume));
    }
}

pub(crate) fn play_speech(samples: Vec<f32>, rate: u32, cx: &App) -> Option<Playing> {
    let volume = crate::settings::frontend(cx).sound_volume.clamp(0., 1.) as f32;
    let player = cx.try_global::<Player>()?;
    let (speaking, playing) = Speaking::new(samples, rate, volume)?;
    player.0.send(Request::Speech(speaking)).ok()?;
    Some(playing)
}

#[cfg(test)]
mod theme_tests {
    use super::*;

    #[test]
    fn each_sound_theme_can_decode_every_game_event() {
        for &theme in SoundTheme::ALL {
            for event in Sound::ALL {
                let clip = decode(event, theme);
                assert!(
                    clip.is_some_and(|clip| clip.count() > 0),
                    "{theme:?}: {event:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui_kit::test]
    fn the_clips_played_are_kept_for_a_test(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            kchess_ui_app::settings::init_for_tests(cx);
            cx.set_global(Played::default());
            play_at(Sound::Capture, 1., cx);
            play_at(Sound::LowTime, 0.5, cx);
            assert!(matches!(
                cx.global::<Played>().0.as_slice(),
                [Sound::Capture, Sound::LowTime]
            ));
        });
    }

    #[test]
    fn an_atomic_capture_explodes() {
        assert_eq!(move_clip("exd5", Variant::Atomic), Sound::Explosion);
        assert_eq!(move_clip("Nxf7+", Variant::Atomic), Sound::Explosion);
        assert_eq!(move_clip("e4", Variant::Atomic), Sound::Move);
        assert_eq!(move_clip("exd5", Variant::Standard), Sound::Capture);
        assert_eq!(move_clip("N@f3", Variant::Crazyhouse), Sound::Move);
    }

    #[test]
    fn an_ending_sounds_as_the_player_saw_it() {
        let white = Outcome::Wins(Color::White);
        assert_eq!(Sound::ending(white, Some(Color::White)), Sound::Victory);
        assert_eq!(Sound::ending(white, Some(Color::Black)), Sound::Defeat);
        assert_eq!(Sound::ending(white, None), Sound::Victory);
        assert_eq!(
            Sound::ending(Outcome::Draw, Some(Color::Black)),
            Sound::Draw
        );
        assert_eq!(Sound::ending(Outcome::Draw, None), Sound::Draw);
    }

    #[gpui_kit::test]
    fn an_end_sounds_once_as_it_happens(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            kchess_ui_app::settings::init_for_tests(cx);
            cx.set_global(Played::default());
            let won = Some(Outcome::Wins(Color::White));
            let mut end = EndSound::opened(true);
            end.changed(won, Some(Color::White), cx);
            assert!(cx.global::<Played>().0.is_empty());

            let mut end = EndSound::default();
            end.changed(None, Some(Color::White), cx);
            end.changed(won, Some(Color::White), cx);
            end.changed(won, Some(Color::White), cx);

            end.changed(None, Some(Color::White), cx);
            end.changed(Some(Outcome::Draw), Some(Color::White), cx);
            assert_eq!(cx.global::<Played>().0, [Sound::Victory, Sound::Draw]);
        });
    }

    fn open_counting<'a>(
        next: &'a mut u32,
        flags: &'a mut Vec<Arc<AtomicBool>>,
    ) -> impl FnOnce(Arc<AtomicBool>) -> Result<u32, &'static str> + 'a {
        move |ended| {
            *next += 1;
            flags.push(ended);
            Ok(*next)
        }
    }

    #[test]
    fn a_stream_that_ended_is_opened_again_at_the_next_sound() {
        let (mut next, mut flags) = (0, Vec::new());
        let mut output = Output::default();
        assert_eq!(output.ready(open_counting(&mut next, &mut flags)), Some(&1));
        assert_eq!(output.ready(open_counting(&mut next, &mut flags)), Some(&1));

        stream_error(
            &flags[0],
            &cpal::Error::new(cpal::ErrorKind::StreamInvalidated),
        );
        assert_eq!(output.ready(open_counting(&mut next, &mut flags)), Some(&2));
        assert_eq!(output.ready(open_counting(&mut next, &mut flags)), Some(&2));

        stream_error(
            &flags[1],
            &cpal::Error::new(cpal::ErrorKind::DeviceNotAvailable),
        );
        assert_eq!(output.ready(open_counting(&mut next, &mut flags)), Some(&3));
    }

    #[test]
    fn a_stream_that_survives_its_error_is_kept() {
        let (mut next, mut flags) = (0, Vec::new());
        let mut output = Output::default();
        output.ready(open_counting(&mut next, &mut flags));
        for kind in [
            cpal::ErrorKind::Xrun,
            cpal::ErrorKind::DeviceChanged,
            cpal::ErrorKind::RealtimeDenied,
        ] {
            stream_error(&flags[0], &cpal::Error::new(kind));
        }
        assert_eq!(output.ready(open_counting(&mut next, &mut flags)), Some(&1));
    }

    #[test]
    fn a_device_that_failed_to_open_is_tried_at_each_sound() {
        let mut output = Output::<u32>::default();
        let mut tries = 0;
        for _ in 0..2 {
            let missing = output.ready(|_| {
                tries += 1;
                Err("no device")
            });
            assert_eq!(missing, None);
        }
        assert_eq!(output.ready(|_| Ok::<_, &str>(7)), Some(&7));
        assert_eq!(tries, 2);
    }
}
