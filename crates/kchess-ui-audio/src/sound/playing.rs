use kchess_ui::text;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait as _, HostTrait as _};
use kchess_contracts::Level;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as SessionStatus,
};
use windows::Media::Playback::MediaPlayer;
use windows::Media::{MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls};
use windows::core::{HSTRING, Result};

const IDLE: Duration = Duration::from_secs(180);

const OPENING: Duration = Duration::from_millis(100);

#[derive(Debug, Default)]
struct Signal {
    last_sound: Option<Instant>,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Keep,
    TurnOn,
    TurnOff,
}

impl Signal {
    fn sound(
        &mut self,
        now: Instant,
        bluetooth: bool,
        others_playing: impl FnOnce() -> bool,
    ) -> Step {
        match (self.last_sound.is_some(), bluetooth) {
            (true, true) => {
                self.last_sound = Some(now);
                Step::Keep
            }
            (true, false) => {
                self.last_sound = None;
                Step::TurnOff
            }
            (false, true) if !others_playing() => {
                self.last_sound = Some(now);
                Step::TurnOn
            }
            (false, _) => Step::Keep,
        }
    }

    fn pressed(&mut self) -> Step {
        if self.last_sound.take().is_some() {
            Step::TurnOff
        } else {
            Step::Keep
        }
    }

    fn deadline(&self) -> Option<Instant> {
        self.last_sound.map(|last| last + IDLE)
    }

    fn tick(&mut self, now: Instant) -> Step {
        if self.deadline().is_some_and(|deadline| now >= deadline) {
            self.last_sound = None;
            return Step::TurnOff;
        }
        Step::Keep
    }
}

fn endpoint_key(endpoint: &str) -> Option<&str> {
    let start = endpoint.rfind('{')?;
    let key = &endpoint[start..];
    (key.len() > 2 && key.ends_with('}')).then_some(key)
}

pub(super) fn default_is_bluetooth() -> bool {
    const ENUMERATOR: &str = "{a45c254e-df1c-4efd-8020-67d146a850e0},24";
    let Some(device) = cpal::default_host().default_output_device() else {
        return false;
    };
    let Ok(id) = device.id() else {
        return false;
    };
    let Some(key) = endpoint_key(id.id()) else {
        return false;
    };
    windows_registry::LOCAL_MACHINE
        .open(format!(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render\{key}\Properties"
        ))
        .and_then(|properties| properties.get_string(ENUMERATOR))
        .is_ok_and(|enumerator| enumerator.eq_ignore_ascii_case("BTHENUM"))
}

enum Message {
    Sound {
        bluetooth: bool,
        reply: mpsc::Sender<Duration>,
    },
    Pressed,
}

pub(super) struct Playing(mpsc::Sender<Message>);

impl Playing {
    pub(super) fn start() -> std::io::Result<Self> {
        let (sender, queue) = mpsc::channel();
        let presses = sender.clone();
        std::thread::Builder::new()
            .name("kchess-playing".into())
            .spawn(move || run(&queue, presses))?;
        Ok(Self(sender))
    }

    pub(super) fn before_sound(&self, bluetooth: bool) -> Duration {
        let (reply, answer) = mpsc::channel();
        if self.0.send(Message::Sound { bluetooth, reply }).is_err() {
            return Duration::ZERO;
        }
        answer
            .recv_timeout(OPENING * 5)
            .unwrap_or(Duration::ZERO)
            .min(OPENING)
    }
}

fn run(queue: &mpsc::Receiver<Message>, presses: mpsc::Sender<Message>) {
    let mut signal = Signal::default();
    let mut session = Session::new(presses);
    loop {
        let next = match signal.deadline() {
            Some(deadline) => {
                queue.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            }
            None => queue
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
        };
        match next {
            Ok(Message::Sound { bluetooth, reply }) => {
                let step = signal.sound(Instant::now(), bluetooth, || session.others_playing());
                let wait = if session.apply(&step) && step == Step::TurnOn {
                    OPENING
                } else {
                    Duration::ZERO
                };
                reply.send(wait).ok();
            }
            Ok(Message::Pressed) => {
                let step = signal.pressed();
                session.apply(&step);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let step = signal.tick(Instant::now());
                session.apply(&step);
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

struct Session {
    controls: Option<(MediaPlayer, SystemMediaTransportControls)>,
    presses: mpsc::Sender<Message>,
    failure_logged: bool,
}

impl Session {
    fn new(presses: mpsc::Sender<Message>) -> Self {
        Self {
            controls: None,
            presses,
            failure_logged: false,
        }
    }

    fn apply(&mut self, step: &Step) -> bool {
        let done = match step {
            Step::Keep => return true,
            Step::TurnOn => self.controls().and_then(|controls| {
                controls.SetIsEnabled(true)?;
                controls.SetPlaybackStatus(MediaPlaybackStatus::Playing)
            }),
            Step::TurnOff => match &self.controls {
                Some((_, controls)) => controls
                    .SetPlaybackStatus(MediaPlaybackStatus::Stopped)
                    .and_then(|()| controls.SetIsEnabled(false)),
                None => Ok(()),
            },
        };
        self.said(
            done,
            text::audio::WINDOWS_MEDIA_CONTROLS_REFUSED_KCHESSS_PLAYING.as_str(),
        )
    }

    fn controls(&mut self) -> Result<SystemMediaTransportControls> {
        if let Some((_, controls)) = &self.controls {
            return Ok(controls.clone());
        }
        let player = MediaPlayer::new()?;
        player.CommandManager()?.SetIsEnabled(false)?;
        let controls = player.SystemMediaTransportControls()?;
        for enable in [
            SystemMediaTransportControls::SetIsPlayEnabled,
            SystemMediaTransportControls::SetIsStopEnabled,
            SystemMediaTransportControls::SetIsNextEnabled,
            SystemMediaTransportControls::SetIsPreviousEnabled,
        ] {
            enable(&controls, false)?;
        }
        controls.SetIsPauseEnabled(true)?;
        let presses = self.presses.clone();
        controls.ButtonPressed(&TypedEventHandler::new(move |_, _| {
            presses.send(Message::Pressed).ok();
            Ok(())
        }))?;
        let display = controls.DisplayUpdater()?;
        display.SetType(MediaPlaybackType::Music)?;
        display
            .MusicProperties()?
            .SetTitle(&HSTRING::from(text::audio::KCHESS.as_str()))?;
        display.Update()?;
        self.controls = Some((player, controls.clone()));
        Ok(controls)
    }

    fn others_playing(&mut self) -> bool {
        let playing = Sessions::RequestAsync()
            .and_then(|request| request.join())
            .and_then(|sessions| sessions.GetSessions())
            .and_then(|sessions| {
                for index in 0..sessions.Size()? {
                    let status = sessions.GetAt(index)?.GetPlaybackInfo()?.PlaybackStatus()?;
                    if status == SessionStatus::Playing {
                        return Ok(true);
                    }
                }
                Ok(false)
            });
        let known = playing.as_ref().copied().unwrap_or(false);
        self.said(
            playing.map(|_| ()),
            text::audio::WINDOWS_MEDIA_SESSIONS_COULD_NOT_BE.as_str(),
        );
        known
    }

    fn said(&mut self, done: Result<()>, what: &str) -> bool {
        match done {
            Ok(()) => {
                self.failure_logged = false;
                true
            }
            Err(cause) => {
                if !self.failure_logged {
                    self.failure_logged = true;
                    crate::log::write(Level::Warn, "sound", &format!("{what}: {cause}"));
                }
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_on_bluetooth_turns_the_signal_on_until_a_quiet_spell() {
        let start = Instant::now();
        let mut signal = Signal::default();
        assert_eq!(signal.sound(start, true, || false), Step::TurnOn);
        let later = start + Duration::from_secs(30);
        assert_eq!(signal.sound(later, true, || unreachable!()), Step::Keep);
        assert_eq!(signal.deadline(), Some(later + IDLE));
        assert_eq!(
            signal.tick(later + IDLE - Duration::from_secs(1)),
            Step::Keep
        );
        assert_eq!(signal.tick(later + IDLE), Step::TurnOff);
        assert_eq!(signal.deadline(), None);
        assert_eq!(signal.sound(later + IDLE * 2, true, || false), Step::TurnOn);
    }

    #[test]
    fn media_already_playing_leaves_the_signal_off() {
        let mut signal = Signal::default();
        assert_eq!(signal.sound(Instant::now(), true, || true), Step::Keep);
        assert_eq!(signal.deadline(), None);
    }

    #[test]
    fn pause_pressed_turns_the_signal_off() {
        let now = Instant::now();
        let mut signal = Signal::default();
        assert_eq!(signal.pressed(), Step::Keep);
        assert_eq!(signal.sound(now, true, || false), Step::TurnOn);
        assert_eq!(signal.pressed(), Step::TurnOff);
        assert_eq!(signal.deadline(), None);

        assert_eq!(signal.sound(now, true, || true), Step::Keep);
    }

    #[test]
    fn an_output_that_is_not_bluetooth_never_has_the_signal() {
        let now = Instant::now();
        let mut signal = Signal::default();
        assert_eq!(signal.sound(now, false, || unreachable!()), Step::Keep);
        assert_eq!(signal.sound(now, true, || false), Step::TurnOn);
        assert_eq!(signal.sound(now, false, || unreachable!()), Step::TurnOff);
        assert_eq!(signal.deadline(), None);
    }

    #[test]
    fn an_endpoint_id_names_its_key() {
        assert_eq!(
            endpoint_key("{0.0.0.00000000}.{c260f4c5-792f-4684-8af9-c124697a7553}"),
            Some("{c260f4c5-792f-4684-8af9-c124697a7553}")
        );
        assert_eq!(endpoint_key("default"), None);
        assert_eq!(endpoint_key("{0.0.0.00000000}.{"), None);
    }
}
