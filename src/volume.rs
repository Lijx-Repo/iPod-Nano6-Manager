//! Expulsar y volver a montar el iPod sin desenchufarlo (de momento sólo en Windows).
//!
//! - [`eject`]: bloquea el volumen (falla si hay archivos abiertos, así nunca se expulsa a
//!   medio escribir), lo desmonta y expulsa el medio, como «Expulsar» del Explorador.
//!   El iPod sale del modo disco y se puede desconectar.
//! - [`mount`]: pide a la unidad que vuelva a cargar el medio (lo contrario de expulsar)
//!   y espera a que aparezca `iPod_Control`. No necesita permisos de administrador.
//!
//! Ambas reciben la raíz de la unidad (`F:\`, `F:` o `F`).

use crate::{Error, Result};
use std::path::Path;
use std::time::{Duration, Instant};

/// Letra de unidad a partir de `F`, `F:`, `F:\` o `F:/`.
pub fn drive_letter(root: &Path) -> Result<char> {
    let s = root.to_string_lossy();
    let s = s.trim_end_matches(['\\', '/']);
    let s = s.strip_suffix(':').unwrap_or(s);
    let mut c = s.chars();
    match (c.next(), c.next()) {
        (Some(l), None) if l.is_ascii_alphabetic() => Ok(l.to_ascii_uppercase()),
        _ => Err(Error::Format(format!("'{}' no es la raíz de una unidad (p. ej. F:\\)", root.display()))),
    }
}

fn root_of(letter: char) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{letter}:\\"))
}

/// Expulsa la unidad y espera (hasta `timeout`) a que deje de estar accesible.
pub fn eject(root: &Path, timeout: Duration) -> Result<()> {
    let letter = drive_letter(root)?;
    sys::eject(letter)?;
    let start = Instant::now();
    while root_of(letter).join("iPod_Control").exists() {
        if start.elapsed() > timeout {
            return Err(Error::Device(format!("{letter}: sigue montada tras expulsarla")));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

/// Vuelve a cargar el medio de una unidad expulsada y espera (hasta `timeout`) a que
/// aparezca `iPod_Control`.
pub fn mount(root: &Path, timeout: Duration) -> Result<()> {
    let letter = drive_letter(root)?;
    let probe = root_of(letter).join("iPod_Control");
    if probe.exists() {
        return Ok(()); // ya montada
    }
    sys::load(letter)?;
    let start = Instant::now();
    while !probe.exists() {
        if start.elapsed() > timeout {
            return Err(Error::Device(format!("{letter}: no ha vuelto a montarse (¿está conectado el iPod?)")));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

#[cfg(windows)]
mod sys {
    use crate::{Error, Result};
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const INVALID: Handle = -1isize as Handle;
    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const SHARE_RW: u32 = 0x1 | 0x2;
    const OPEN_EXISTING: u32 = 3;

    const FSCTL_LOCK_VOLUME: u32 = 0x0009_0018;
    const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;
    const IOCTL_STORAGE_MEDIA_REMOVAL: u32 = 0x002D_4804;
    const IOCTL_STORAGE_EJECT_MEDIA: u32 = 0x002D_4808;
    const IOCTL_STORAGE_LOAD_MEDIA2: u32 = 0x002D_080C;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *mut c_void, disp: u32, flags: u32, tmpl: Handle) -> Handle;
        fn DeviceIoControl(
            h: Handle,
            code: u32,
            inb: *const c_void,
            insz: u32,
            outb: *mut c_void,
            outsz: u32,
            ret: *mut u32,
            ov: *mut c_void,
        ) -> i32;
        fn CloseHandle(h: Handle) -> i32;
    }

    struct Volume(Handle);
    impl Drop for Volume {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    fn open(letter: char, access: u32) -> Result<Volume> {
        let name: Vec<u16> = format!("\\\\.\\{letter}:").encode_utf16().chain([0]).collect();
        let h = unsafe { CreateFileW(name.as_ptr(), access, SHARE_RW, std::ptr::null_mut(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
        if h == INVALID {
            return Err(Error::Io(std::io::Error::last_os_error()));
        }
        Ok(Volume(h))
    }

    fn ioctl(v: &Volume, code: u32, input: &[u8], what: &str) -> Result<()> {
        let mut ret = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                v.0,
                code,
                input.as_ptr() as *const c_void,
                input.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut ret,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            let e = std::io::Error::last_os_error();
            return Err(Error::Device(format!("{what}: {e}")));
        }
        Ok(())
    }

    pub fn eject(letter: char) -> Result<()> {
        let v = open(letter, GENERIC_READ | GENERIC_WRITE)?;
        // Reintenta el bloqueo un momento por si el sistema aún está cerrando archivos.
        let mut tries = 0;
        loop {
            match ioctl(&v, FSCTL_LOCK_VOLUME, &[], "no se puede bloquear el volumen (¿hay archivos abiertos?)") {
                Ok(()) => break,
                Err(e) if tries >= 10 => return Err(e),
                Err(_) => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
            }
        }
        ioctl(&v, FSCTL_DISMOUNT_VOLUME, &[], "no se puede desmontar el volumen")?;
        ioctl(&v, IOCTL_STORAGE_MEDIA_REMOVAL, &[0], "no se puede permitir la extracción")?;
        ioctl(&v, IOCTL_STORAGE_EJECT_MEDIA, &[], "no se puede expulsar")
    }

    pub fn load(letter: char) -> Result<()> {
        // Sin derechos de acceso: basta para esta orden y no requiere administrador.
        let v = open(letter, 0)?;
        ioctl(&v, IOCTL_STORAGE_LOAD_MEDIA2, &[], "no se puede volver a cargar el medio")
    }
}

#[cfg(not(windows))]
mod sys {
    use crate::{Error, Result};
    pub fn eject(_: char) -> Result<()> {
        Err(Error::Device("expulsar sólo está implementado en Windows".into()))
    }
    pub fn load(_: char) -> Result<()> {
        Err(Error::Device("montar sólo está implementado en Windows".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letras_de_unidad() {
        for s in ["F", "f", "F:", "F:\\", "f:/"] {
            assert_eq!(drive_letter(Path::new(s)).unwrap(), 'F', "{s}");
        }
        for s in ["", "FF", "F:\\iPod_Control", "1:", "C:\\Users"] {
            assert!(drive_letter(Path::new(s)).is_err(), "{s}");
        }
    }
}
