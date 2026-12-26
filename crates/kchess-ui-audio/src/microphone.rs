#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(any(target_os = "macos", target_os = "windows", test)),
    allow(dead_code, reason = "Linux reports no refusal before recording starts")
)]
pub enum Access {
    Granted,
    Denied,
    Restricted,
    NotDetermined,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Host {
    pub access: Access,
    pub from_terminal: bool,
    pub privacy_settings: Option<&'static str>,
}

const MACOS_PRIVACY: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone";

impl Host {
    #[cfg(any(test, feature = "test-support"))]
    pub const TEST: Host = Host {
        access: Access::NotDetermined,
        from_terminal: false,
        privacy_settings: Some(MACOS_PRIVACY),
    };

    #[cfg_attr(
        any(test, feature = "test-support"),
        allow(dead_code, reason = "tests never read the machine")
    )]
    fn system() -> Host {
        Host {
            access: status(),
            from_terminal: launched_from_terminal(),
            privacy_settings: privacy_settings_url(),
        }
    }
}

#[track_caller]
pub fn host() -> Host {
    crate::slow_calls::call("the system's microphone access (microphone::host)");
    #[cfg(any(test, feature = "test-support"))]
    return Host::TEST;
    #[cfg(not(any(test, feature = "test-support")))]
    Host::system()
}

pub(crate) fn privacy_settings() -> Option<&'static str> {
    #[cfg(any(test, feature = "test-support"))]
    return Host::TEST.privacy_settings;
    #[cfg(not(any(test, feature = "test-support")))]
    privacy_settings_url()
}

pub fn ask(done: impl FnOnce(Access) + Send + 'static) {
    #[cfg(any(test, feature = "test-support"))]
    return done(host().access);
    #[cfg(not(any(test, feature = "test-support")))]
    request(done)
}

fn privacy_settings_url() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some(MACOS_PRIVACY)
    } else if cfg!(target_os = "windows") {
        Some("ms-settings:privacy-microphone")
    } else {
        None
    }
}

fn launched_from_terminal() -> bool {
    cfg!(target_os = "macos")
        && (cfg!(debug_assertions)
            || !std::env::current_exe()
                .is_ok_and(|exe| exe.to_string_lossy().contains(".app/Contents/MacOS/")))
}

fn status() -> Access {
    #[cfg(target_os = "macos")]
    return mac::status();
    #[cfg(target_os = "windows")]
    return win::status();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    if cfg!(target_os = "linux") {
        Access::Granted
    } else {
        Access::Unknown
    }
}

#[cfg_attr(
    not(target_os = "windows"),
    allow(dead_code, reason = "only Windows keeps these switches")
)]
fn windows_access(machine: Option<&str>, user: Option<&str>, desktop: Option<&str>) -> Access {
    let denies =
        |value: Option<&str>| value.is_some_and(|value| value.eq_ignore_ascii_case("Deny"));
    if denies(machine) {
        Access::Restricted
    } else if denies(user) || denies(desktop) {
        Access::Denied
    } else {
        Access::Granted
    }
}

#[cfg(target_os = "windows")]
mod win {
    use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

    use super::Access;

    const MICROPHONE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

    fn switch_value_if_set(root: &Key, path: &str) -> windows_registry::Result<Option<String>> {
        let key = match root.open(path) {
            Ok(key) => key,
            Err(error) if error.code().0 == ERROR_FILE_NOT_FOUND_HRESULT => return Ok(None),
            Err(error) => return Err(error),
        };
        match key.get_string("Value") {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.code().0 == ERROR_FILE_NOT_FOUND_HRESULT => Ok(None),
            Err(error) => Err(error),
        }
    }

    #[allow(
        clippy::cast_possible_wrap,
        reason = "an HRESULT is the same bits, signed"
    )]
    const ERROR_FILE_NOT_FOUND_HRESULT: i32 = 0x8007_0002_u32 as i32;

    pub(super) fn status() -> Access {
        let read = || -> windows_registry::Result<Access> {
            let machine = switch_value_if_set(LOCAL_MACHINE, MICROPHONE)?;
            let user = switch_value_if_set(CURRENT_USER, MICROPHONE)?;
            let desktop = switch_value_if_set(CURRENT_USER, &format!(r"{MICROPHONE}\NonPackaged"))?;
            Ok(super::windows_access(
                machine.as_deref(),
                user.as_deref(),
                desktop.as_deref(),
            ))
        };
        read().unwrap_or(Access::Unknown)
    }
}

#[cfg_attr(
    any(test, feature = "test-support"),
    allow(dead_code, reason = "tests never ask the machine")
)]
fn request(done: impl FnOnce(Access) + Send + 'static) {
    #[cfg(target_os = "macos")]
    return mac::request(done);
    #[cfg(not(target_os = "macos"))]
    done(status());
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "AVFoundation's bindings are unsafe to call; nothing else in the app needs it"
)]
mod mac {
    use std::sync::Mutex;

    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};

    use super::Access;

    pub(super) fn status() -> Access {
        // SAFETY: AVMediaTypeAudio is an immutable framework constant, linked with AVFoundation.
        let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
            return Access::Unknown;
        };
        // SAFETY: a class method that only reads the app's privacy state; audio is one of the
        // two media types it accepts, so it raises no exception.
        let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
        match status {
            AVAuthorizationStatus::Authorized => Access::Granted,
            AVAuthorizationStatus::Denied => Access::Denied,
            AVAuthorizationStatus::Restricted => Access::Restricted,
            AVAuthorizationStatus::NotDetermined => Access::NotDetermined,
            _ => Access::Unknown,
        }
    }

    pub(super) fn request(done: impl FnOnce(Access) + Send + 'static) {
        if status() != Access::NotDetermined {
            return done(status());
        }
        // SAFETY: as in `status`.
        let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
            return done(Access::Unknown);
        };
        let done = Mutex::new(Some(done));
        let handler = RcBlock::new(move |_granted: Bool| {
            if let Some(done) = done.lock().ok().and_then(|mut done| done.take()) {
                done(status());
            }
        });
        // SAFETY: audio is an accepted media type; the block owns everything it uses and may
        // run on any queue, as the handler is documented to.
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &handler) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_switches_add_up_to_the_access_shown() {
        let (on, off) = (Some("Allow"), Some("Deny"));
        assert_eq!(windows_access(on, on, on), Access::Granted);
        assert_eq!(windows_access(None, None, None), Access::Granted);
        assert_eq!(windows_access(on, off, on), Access::Denied);
        assert_eq!(windows_access(on, on, off), Access::Denied);
        assert_eq!(windows_access(off, on, on), Access::Restricted);
        assert_eq!(windows_access(off, off, off), Access::Restricted);
    }

    #[test]
    fn a_blocked_microphone_is_seen_in_every_language() {
        use kchess_ui::text::{Language, use_language_on_this_thread};
        let access = Language::CHOOSABLE.map(|language| {
            use_language_on_this_thread(Some(language));
            windows_access(Some("Allow"), Some("Deny"), Some("Allow"))
        });
        use_language_on_this_thread(None);
        assert_eq!(access, [Access::Denied; Language::CHOOSABLE.len()]);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_switches_read_on_this_machine() {
        assert_ne!(super::win::status(), Access::Unknown);
    }
}
