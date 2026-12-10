//! Hora local frente a UTC.
//!
//! iTunesCDB guarda las fechas (alta, última reproducción, listas) en hora local, como
//! segundos desde 1904; las bases SQLite, en UTC desde 2001. Aquí se convierte con la zona
//! horaria del sistema, horario de verano incluido (en Windows; en otros sistemas se toma UTC).

/// Segundos Unix en UTC → los mismos en hora local.
pub fn utc_to_local(unix: i64) -> i64 {
    sys::convert(unix, true)
}

/// Segundos Unix en hora local → UTC.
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
        // SAFETY: estructuras locales del tamaño que esperan las funciones; tz NULL = zona actual.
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
    fn ida_y_vuelta() {
        for t in [0i64, 1_000_000_000, 1_700_000_000, 1_720_000_000, 1_800_000_000] {
            assert_eq!(local_to_utc(utc_to_local(t)), t);
            // La diferencia es un número entero de cuartos de hora y menor de 15 h.
            let d = utc_to_local(t) - t;
            assert!(d.abs() <= 14 * 3600 && d % 900 == 0, "{d}");
        }
    }
}
