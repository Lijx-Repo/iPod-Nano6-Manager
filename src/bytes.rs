//! Lectura little-endian con comprobación de límites.

use crate::{fmt_err, Result};

#[derive(Clone, Copy)]
pub(crate) struct Reader<'a> {
    pub buf: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf }
    }

    pub fn slice(&self, off: usize, len: usize) -> Result<&'a [u8]> {
        match off.checked_add(len) {
            Some(end) if end <= self.buf.len() => Ok(&self.buf[off..end]),
            _ => fmt_err(format!(
                "lectura fuera de límites: {off:#x}+{len} (tamaño {:#x})",
                self.buf.len()
            )),
        }
    }

    pub fn u8(&self, off: usize) -> Result<u8> {
        Ok(self.slice(off, 1)?[0])
    }
    pub fn u16(&self, off: usize) -> Result<u16> {
        Ok(u16::from_le_bytes(self.slice(off, 2)?.try_into().unwrap()))
    }
    pub fn u32(&self, off: usize) -> Result<u32> {
        Ok(u32::from_le_bytes(self.slice(off, 4)?.try_into().unwrap()))
    }
    pub fn u64(&self, off: usize) -> Result<u64> {
        Ok(u64::from_le_bytes(self.slice(off, 8)?.try_into().unwrap()))
    }
    pub fn tag(&self, off: usize) -> Result<[u8; 4]> {
        Ok(self.slice(off, 4)?.try_into().unwrap())
    }

    /// Lee un campo que sólo existe si la cabecera es lo bastante larga.
    pub fn u32_if(&self, off: usize, header_len: usize) -> Result<u32> {
        if off + 4 <= header_len {
            self.u32(off)
        } else {
            Ok(0)
        }
    }
    pub fn u64_if(&self, off: usize, header_len: usize) -> Result<u64> {
        if off + 8 <= header_len {
            self.u64(off)
        } else {
            Ok(0)
        }
    }
    pub fn u8_if(&self, off: usize, header_len: usize) -> Result<u8> {
        if off < header_len {
            self.u8(off)
        } else {
            Ok(0)
        }
    }
}

pub(crate) fn tag_str(tag: &[u8; 4]) -> String {
    String::from_utf8_lossy(tag).into_owned()
}
