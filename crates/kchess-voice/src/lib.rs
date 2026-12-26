#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]

use kchess_hack as _;

pub mod protocol;

#[cfg(target_os = "macos")]
pub const LIBRARY: &str = "libvosk.dylib";
#[cfg(target_os = "windows")]
pub const LIBRARY: &str = "libvosk.dll";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const LIBRARY: &str = "libvosk.so";
