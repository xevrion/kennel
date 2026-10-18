//! The local wall clock, through the C library's localtime_r and mktime.

pub use crate::platform::unix::{local, to_unix};
