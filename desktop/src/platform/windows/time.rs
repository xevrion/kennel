//! The local wall clock, through the C runtime's localtime_s and mktime.

use crate::platform::{LocalTime, Zone};

// Windows keeps no tz database by IANA names, so a time an agent printed
// with one reads as local time.
pub fn zone(_name: &str) -> Option<Zone> {
    None
}

unsafe extern "C" {
    // mktime for a 64-bit time_t; the libc crate has no binding for it.
    fn _mktime64(tm: *mut libc::tm) -> i64;
}

pub fn local(unix: i64) -> Option<LocalTime> {
    let time: libc::time_t = unix;
    // SAFETY: localtime_s only writes the tm it is given, and both pointers
    // live for the call.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let failed = unsafe { libc::localtime_s(&mut tm, &time) };
    (failed == 0).then_some(LocalTime {
        year: tm.tm_year + 1900,
        month: tm.tm_mon + 1,
        day: tm.tm_mday,
        hour: tm.tm_hour,
        minute: tm.tm_min,
        weekday: tm.tm_wday,
        day_of_year: tm.tm_yday,
    })
}

pub fn to_unix(year: i32, month: i32, day: i32, hour: i32, minute: i32) -> Option<i64> {
    // SAFETY: _mktime64 reads and normalizes the tm it is given.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = year - 1900;
    tm.tm_mon = month - 1;
    tm.tm_mday = day;
    tm.tm_hour = hour;
    tm.tm_min = minute;
    tm.tm_isdst = -1;
    let at = unsafe { _mktime64(&mut tm) };
    (at != -1).then_some(at)
}
