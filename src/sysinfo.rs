//! `SysInfoExtended`: plist XML que el iPod escribe con su identidad y capacidades.

use crate::{Error, Result};
use std::path::Path;

#[derive(Debug, Clone)]
pub struct SysInfo {
    pub serial_number: Option<String>,
    /// GUID de 8 bytes. En el nano 6G/7G hace de UUID para la firma hashAB.
    pub firewire_guid: Option<Vec<u8>>,
    pub family_id: Option<u64>,
    pub updater_family_id: Option<u64>,
    pub visible_build_id: Option<String>,
    pub build_id: Option<String>,
    /// Diccionario completo, para campos que todavía no se interpretan.
    pub raw: plist::Dictionary,
}

impl SysInfo {
    pub fn from_file(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path)?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        // Algunos iPods dejan basura (o ceros) después del </plist>.
        let end = find(bytes, b"</plist>")
            .map(|i| i + b"</plist>".len())
            .unwrap_or(bytes.len());
        let value: plist::Value = plist::from_bytes(&bytes[..end])?;
        let raw = value
            .into_dictionary()
            .ok_or_else(|| Error::Format("SysInfoExtended no es un diccionario".into()))?;

        let s = |k: &str| raw.get(k).and_then(|v| v.as_string()).map(str::to_owned);
        let n = |k: &str| raw.get(k).and_then(|v| v.as_unsigned_integer());

        let firewire_guid = s("FireWireGUID").and_then(|h| parse_hex(&h));
        let visible_build_id = s("VisibleBuildID").or_else(|| n("VisibleBuildID").map(|v| format!("{v:#x}")));
        let build_id = s("BuildID").or_else(|| n("BuildID").map(|v| format!("{v:#x}")));

        Ok(Self {
            serial_number: s("SerialNumber"),
            firewire_guid,
            family_id: n("FamilyID"),
            updater_family_id: n("UpdaterFamilyID"),
            visible_build_id,
            build_id,
            raw,
        })
    }

    /// Nombre comercial a partir de FamilyID / UpdaterFamilyID.
    /// Sólo incluye combinaciones comprobadas con un dispositivo real; ampliar al verificar otras.
    pub fn model_name(&self) -> &'static str {
        match (self.family_id, self.updater_family_id) {
            (Some(17), Some(36)) => "iPod nano (6ª generación)",
            _ => "desconocido",
        }
    }

    /// Tipo de firma que exige la base de datos de este modelo (sólo modelos comprobados).
    pub fn checksum_kind(&self) -> ChecksumKind {
        match (self.family_id, self.updater_family_id) {
            (Some(17), Some(36)) => ChecksumKind::HashAB,
            _ => ChecksumKind::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumKind {
    None,
    Hash58,
    Hash72,
    HashAB,
    Unknown,
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn parse_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().trim_start_matches("0x");
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}
