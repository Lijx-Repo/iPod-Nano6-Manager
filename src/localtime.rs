//! Local time versus UTC.
//!
//! iTunesCDB stores dates (date added, last played, playlists) in local time, as seconds
//! since 1904; the SQLite databases use UTC since 2001. This converts using the system time
//! zone, daylight saving included (on Windows; on other systems UTC is assumed).

/// Unix seconds in UTC → the same instant in local time.
pub fn utc_to_local(unix: i64) -> i64 {
    sys::convert(unix, true)
}

/// Unix seconds in local time → UTC.
pub fn local_to_utc(local: i64) -> i64 {
    sys::convert(local, false)
}

#[cfg(windows)]
mod sys {
    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn FileTimeToSystemTime(ft: *const FileTime, st: *mut SystemTime) -> i32;
        fn SystemTimeToFileTime(st: *const SystemTime, ft: *mut FileTime) -> i32;
        fn SystemTimeToTzSpecificLocalTime(tz: *const u8, utc: *const SystemTime, local: *mut SystemTime) -> i32;
        fn TzSpecificLocalTimeToSystemTime(tz: *const u8, local: *const SystemTime, utc: *mut SystemTime) -> i32;
    }

    const UNIX_TO_FILETIME: i64 = 11_644_473_600;

    pub fn convert(t: i64, to_local: bool) -> i64 {
        let v = (t + UNIX_TO_FILETIME) * 10_000_000;
        if v < 0 {
            return t;
        }
        let ft = FileTime { low: v as u32, high: (v >> 32) as u32 };
        let (mut a, mut b, mut out) = (SystemTime::default(), SystemTime::default(), FileTime::default());
        // SAFETY: local structs of the size the functions expect; NULL tz = current zone.
        let ok = unsafe {
            FileTimeToSystemTime(&ft, &mut a) != 0
                && if to_local {
                    SystemTimeToTzSpecificLocalTime(std::ptr::null(), &a, &mut b) != 0
                } else {
                    TzSpecificLocalTimeToSystemTime(std::ptr::null(), &a, &mut b) != 0
                }
                && SystemTimeToFileTime(&b, &mut out) != 0
        };
        if !ok {
            return t;
        }
        ((out.high as i64) << 32 | out.low as i64) / 10_000_000 - UNIX_TO_FILETIME
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn convert(t: i64, _to_local: bool) -> i64 {
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for t in [0i64, 1_000_000_000, 1_700_000_000, 1_720_000_000, 1_800_000_000] {
            assert_eq!(local_to_utc(utc_to_local(t)), t);
            // The offset is a whole number of quarter hours and under 15 h.
            let d = utc_to_local(t) - t;
            assert!(d.abs() <= 14 * 3600 && d % 900 == 0, "{d}");
        }
    }
}
