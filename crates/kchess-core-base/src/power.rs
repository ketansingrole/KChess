pub fn on_battery() -> bool {
    os::on_battery()
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod os {
    use std::ffi::{CStr, c_char, c_void};

    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;

    const UTF8: u32 = 0x0800_0100;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
        fn IOPSGetProvidingPowerSourceType(snapshot: CFTypeRef) -> CFStringRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(
            string: CFStringRef,
            buffer: *mut c_char,
            size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(object: CFTypeRef);
    }

    pub(crate) fn on_battery() -> bool {
        // SAFETY: the snapshot is an owned CF object (the Copy rule), checked for null and
        // released once, after its last use.
        let snapshot = unsafe { IOPSCopyPowerSourcesInfo() };
        if snapshot.is_null() {
            return false;
        }
        // SAFETY: the snapshot is valid until it is released below. The source type it returns
        // is borrowed from it (the Get rule), checked for null and read before the release.
        let source = unsafe { IOPSGetProvidingPowerSourceType(snapshot) };
        let mut name = [0 as c_char; 32];
        let named = !source.is_null()
            // SAFETY: `name` is writable for its whole length, which is the size passed;
            // CFStringGetCString writes a terminated string, or reports that it did not.
            && unsafe { CFStringGetCString(source, name.as_mut_ptr(), name.len() as isize, UTF8) }
                != 0;
        // SAFETY: released once, after the last use of the snapshot and of `source`.
        unsafe { CFRelease(snapshot) };
        // SAFETY: CFStringGetCString succeeded, so `name` holds a terminated string.
        named && unsafe { CStr::from_ptr(name.as_ptr()) }.to_bytes() == b"Battery Power"
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod os {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

    pub(crate) fn on_battery() -> bool {
        // SAFETY: SYSTEM_POWER_STATUS is plain data, so all zeros is a valid value.
        let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
        // SAFETY: `status` is a valid, writable SYSTEM_POWER_STATUS for the whole call.
        let read = unsafe { GetSystemPowerStatus(&mut status) } != 0;
        read && status.ACLineStatus == 0
    }
}

#[cfg(target_os = "linux")]
mod os {
    pub(crate) fn on_battery() -> bool {
        super::supplies_on_battery(std::path::Path::new("/sys/class/power_supply"))
    }
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
mod os {
    pub(crate) fn on_battery() -> bool {
        false
    }
}

#[cfg(target_os = "linux")]
fn supplies_on_battery(dir: &std::path::Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let read = |supply: &std::path::Path, name: &str| {
        std::fs::read_to_string(supply.join(name))
            .map(|text| text.trim().to_string())
            .unwrap_or_default()
    };
    let mut discharging = false;
    for supply in entries.flatten().map(|entry| entry.path()) {
        if read(&supply, "scope") == "Device" {
            continue;
        }
        if read(&supply, "type") == "Battery" {
            discharging |= read(&supply, "status") == "Discharging";
        } else if read(&supply, "online") == "1" {
            return false;
        }
    }
    discharging
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::supplies_on_battery;

    fn supplies(list: &[(&str, &[(&str, &str)])]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("supplies");
        for (supply, values) in list {
            let supply = dir.path().join(supply);
            std::fs::create_dir(&supply).expect("supply");
            for (name, value) in *values {
                std::fs::write(supply.join(name), format!("{value}\n")).expect("value");
            }
        }
        dir
    }

    const LAPTOP: (&str, &[(&str, &str)]) =
        ("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
    const MOUSE: (&str, &[(&str, &str)]) = (
        "hidpp_battery_0",
        &[
            ("type", "Battery"),
            ("scope", "Device"),
            ("status", "Discharging"),
        ],
    );

    #[test]
    fn a_wireless_mouse_is_not_the_computers_battery() {
        assert!(!supplies_on_battery(supplies(&[MOUSE]).path()));
        assert!(supplies_on_battery(supplies(&[MOUSE, LAPTOP]).path()));
    }

    #[test]
    fn a_charger_that_is_online_means_plugged_in() {
        let charger: (&str, &[(&str, &str)]) = ("AC", &[("type", "Mains"), ("online", "1")]);
        assert!(!supplies_on_battery(supplies(&[LAPTOP, charger]).path()));
    }
}
