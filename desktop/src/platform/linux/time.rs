//! The local wall clock, through the C library's localtime_r and mktime,
//! and named zones from /usr/share/zoneinfo.

pub use crate::platform::unix::{local, to_unix, zone};
