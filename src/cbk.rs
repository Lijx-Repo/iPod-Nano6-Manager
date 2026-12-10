//! `Locations.itdb.cbk`: signature of `Locations.itdb`.
//!
//! Format (nano 6G, hashAB):
//! ```text
//! [57 bytes]  hashAB(final_sha1, uuid)
//! [20 bytes]  final_sha1 = SHA1(sha1_block_0 || sha1_block_1 || …)
//! [20 bytes]  SHA1 of each 1024-byte block of Locations.itdb
//! ```
//! The two SHA1 parts are checked here; the hashAB signature is checked with
//! [`crate::hashab::verify`] over `final_sha1`.

use crate::{fmt_err, Result};
use sha1::{Digest, Sha1};

pub const BLOCK_SIZE: usize = 1024;

#[derive(Debug, Clone)]
pub struct Cbk {
    pub signature: Vec<u8>,
    pub final_sha1: [u8; 20],
    pub block_sha1s: Vec<[u8; 20]>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CbkCheck {
    pub blocks_expected: usize,
    pub blocks_in_cbk: usize,
    /// Indices of blocks whose SHA1 does not match.
    pub mismatched_blocks: Vec<usize>,
    pub final_sha1_ok: bool,
}

impl CbkCheck {
    pub fn sha1_parts_ok(&self) -> bool {
        self.blocks_expected == self.blocks_in_cbk && self.mismatched_blocks.is_empty() && self.final_sha1_ok
    }
}

impl Cbk {
    /// `signature_len`: 57 for hashAB, 46 for hash72.
    pub fn parse(data: &[u8], signature_len: usize) -> Result<Self> {
        let rest = data.len().checked_sub(signature_len + 20);
        match rest {
            Some(r) if r % 20 == 0 => {}
            _ => return fmt_err(format!("cbk size {} incompatible with a {signature_len}-byte signature", data.len())),
        }
        let signature = data[..signature_len].to_vec();
        let final_sha1 = data[signature_len..signature_len + 20].try_into().unwrap();
        let block_sha1s = data[signature_len + 20..]
            .chunks_exact(20)
            .map(|c| c.try_into().unwrap())
            .collect();
        Ok(Self { signature, final_sha1, block_sha1s })
    }

    /// Checks the SHA1s against the current contents of `Locations.itdb`.
    pub fn check(&self, locations_itdb: &[u8]) -> CbkCheck {
        let computed = block_hashes(locations_itdb);
        let mismatched_blocks = computed
            .iter()
            .zip(&self.block_sha1s)
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| i)
            .collect();
        CbkCheck {
            blocks_expected: computed.len(),
            blocks_in_cbk: self.block_sha1s.len(),
            mismatched_blocks,
            final_sha1_ok: final_hash(&self.block_sha1s) == self.final_sha1,
        }
    }
}

/// Builds a hashAB-signed `Locations.itdb.cbk` for the contents of `Locations.itdb`.
pub fn build_hashab(locations_itdb: &[u8], uuid: &[u8; 8], rnd: &[u8; 23]) -> Vec<u8> {
    let blocks = block_hashes(locations_itdb);
    let final_sha1 = final_hash(&blocks);
    let sig = crate::hashab::compute(&final_sha1, uuid, rnd);
    let mut out = Vec::with_capacity(sig.len() + 20 * (blocks.len() + 1));
    out.extend_from_slice(&sig);
    out.extend_from_slice(&final_sha1);
    for b in &blocks {
        out.extend_from_slice(b);
    }
    out
}

/// SHA1 of each full 1024-byte block. As in libgpod, a trailing partial block
/// is ignored (it does not happen in practice: SQLite uses pages of 1024 bytes or more).
pub fn block_hashes(data: &[u8]) -> Vec<[u8; 20]> {
    data.chunks_exact(BLOCK_SIZE).map(|b| Sha1::digest(b).into()).collect()
}

/// SHA1 of the concatenated block SHA1s.
pub fn final_hash(blocks: &[[u8; 20]]) -> [u8; 20] {
    let mut h = Sha1::new();
    for b in blocks {
        h.update(b);
    }
    h.finalize().into()
}
