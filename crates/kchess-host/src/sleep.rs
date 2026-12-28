use std::time::Duration;

pub const INSTANTS_COUNT_SLEEP: bool = cfg!(windows);

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn slept() -> Duration {
    use std::sync::LazyLock;
    use std::time::Instant;

    use rustix::time::{ClockId, clock_gettime};

    fn counting_sleep() -> Duration {
        #[cfg(target_os = "linux")]
        let clock = ClockId::Boottime;
        #[cfg(target_os = "macos")]
        let clock = ClockId::Monotonic;
        Duration::try_from(clock_gettime(clock)).unwrap_or_default()
    }

    static START: LazyLock<(Instant, Duration)> =
        LazyLock::new(|| (Instant::now(), counting_sleep()));
    let (awake_since, counted_since) = *START;
    let awake = awake_since.elapsed();
    counting_sleep()
        .saturating_sub(counted_since)
        .saturating_sub(awake)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn slept() -> Duration {
    Duration::ZERO
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_that_stays_awake_has_not_slept() {
        slept();
        std::thread::sleep(Duration::from_millis(50));
        assert!(slept() < Duration::from_millis(50), "{:?}", slept());
    }
}
