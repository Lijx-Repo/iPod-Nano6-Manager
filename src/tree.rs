//! iTunesDB chunk tree that preserves every byte.
//!
//! Each chunk keeps its full header uninterpreted. When serializing, only the
//! sizes (offset 8) and child counters are recomputed; every other field,
//! including the ones we do not understand yet, is written as is. So reading and
//! rewriting an unchanged database produces exactly the same bytes.
//!
//! Chunk kinds:
//! - **Container** (`mhbd`, `mhsd`, `mhit`, `mhyp`, `mhip`, `mhia`, `mhii`): header,
//!   children and total size at offset 8.
//! - **List** (`mhlt`, `mhlp`, `mhla`, `mhli`): header only; offset 8 is the number
//!   of items, which follow right after it, inside the parent `mhsd`.
//! - **Leaf** (`mhod` and unknown ones): header + data.

use crate::bytes::{tag_str, Reader};
use crate::{fmt_err, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub tag: [u8; 4],
    /// Full header (including the tag and the size fields).
    pub header: Vec<u8>,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// Data after the header (mhod, unknown chunks).
    Leaf(Vec<u8>),
    /// Child chunks (containers).
    Children(Vec<Chunk>),
    /// List: its items (written right after the list header).
    List(Vec<Chunk>),
}

// Also works for ArtworkDB (mhfd → mhsd → mhli/mhla/mhlf → mhii/mhif).
const LISTS: [&[u8; 4]; 5] = [b"mhlt", b"mhlp", b"mhla", b"mhli", b"mhlf"];
const CONTAINERS: [&[u8; 4]; 9] = [b"mhbd", b"mhfd", b"mhsd", b"mhit", b"mhyp", b"mhip", b"mhia", b"mhii", b"mhif"];

fn is_list(tag: &[u8; 4]) -> bool {
    LISTS.contains(&tag)
}
fn is_container(tag: &[u8; 4]) -> bool {
    CONTAINERS.contains(&tag)
}

impl Chunk {
    pub fn tag_str(&self) -> String {
        tag_str(&self.tag)
    }

    pub fn children(&self) -> &[Chunk] {
        match &self.body {
            Body::Children(c) | Body::List(c) => c,
            Body::Leaf(_) => &[],
        }
    }

    pub fn children_mut(&mut self) -> Option<&mut Vec<Chunk>> {
        match &mut self.body {
            Body::Children(c) | Body::List(c) => Some(c),
            Body::Leaf(_) => None,
        }
    }

    pub fn header_u32(&self, off: usize) -> Option<u32> {
        self.header.get(off..off + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }

    pub fn set_header_u32(&mut self, off: usize, v: u32) {
        if off + 4 <= self.header.len() {
            self.header[off..off + 4].copy_from_slice(&v.to_le_bytes());
        }
    }

    /// Reads a chunk at `off`. Returns the chunk and how many bytes it takes.
    /// For a list, the bytes include its items.
    pub fn parse(buf: &[u8], off: usize) -> Result<(Chunk, usize)> {
        let r = Reader::new(buf);
        let tag = r.tag(off)?;
        let header_len = r.u32(off + 4)? as usize;
        if header_len < 12 {
            return fmt_err(format!("chunk '{}' at {off:#x} has a {header_len}-byte header", tag_str(&tag)));
        }
        let header = r.slice(off, header_len)?.to_vec();

        if is_list(&tag) {
            let count = r.u32(off + 8)? as usize;
            let mut items = Vec::with_capacity(count);
            let mut pos = off + header_len;
            for _ in 0..count {
                let (c, n) = Chunk::parse(buf, pos)?;
                items.push(c);
                pos += n;
            }
            return Ok((Chunk { tag, header, body: Body::List(items) }, pos - off));
        }

        let total = r.u32(off + 8)? as usize;
        if total < header_len {
            return fmt_err(format!("chunk '{}' at {off:#x}: size {total} < header {header_len}", tag_str(&tag)));
        }
        r.slice(off, total)?; // bounds check
        if is_container(&tag) {
            let mut children = Vec::new();
            let mut pos = off + header_len;
            while pos < off + total {
                let (c, n) = Chunk::parse(buf, pos)?;
                if n == 0 {
                    return fmt_err(format!("empty chunk at {pos:#x}"));
                }
                children.push(c);
                pos += n;
            }
            if pos != off + total {
                return fmt_err(format!("children of '{}' at {off:#x} overflow its size", tag_str(&tag)));
            }
            Ok((Chunk { tag, header, body: Body::Children(children) }, total))
        } else {
            let data = buf[off + header_len..off + total].to_vec();
            Ok((Chunk { tag, header, body: Body::Leaf(data) }, total))
        }
    }

    /// Reads a sequence of chunks spanning all of `buf`.
    pub fn parse_all(buf: &[u8]) -> Result<Vec<Chunk>> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < buf.len() {
            let (c, n) = Chunk::parse(buf, pos)?;
            out.push(c);
            pos += n;
        }
        Ok(out)
    }

    /// Header counters that depend on the children: (offset, value).
    fn child_counts(tag: &[u8; 4], children: &[Chunk]) -> Vec<(usize, u32)> {
        let count = |t: &[u8; 4]| children.iter().filter(|x| &x.tag == t).count() as u32;
        match tag {
            b"mhbd" | b"mhfd" => vec![(0x14, count(b"mhsd"))],
            b"mhit" | b"mhip" | b"mhia" | b"mhii" => vec![(0x0C, count(b"mhod"))],
            b"mhyp" => vec![(0x0C, count(b"mhod")), (0x10, count(b"mhip"))],
            _ => vec![],
        }
    }

    /// Serializes the chunk (and its children) at the end of `out`.
    pub fn write(&self, out: &mut Vec<u8>) {
        let start = out.len();
        out.extend_from_slice(&self.header);
        let put = |out: &mut Vec<u8>, off: usize, v: u32| {
            if off + 4 <= self.header.len() {
                out[start + off..start + off + 4].copy_from_slice(&v.to_le_bytes());
            }
        };
        match &self.body {
            Body::List(items) => {
                put(out, 8, items.len() as u32);
                for it in items {
                    it.write(out);
                }
            }
            Body::Children(children) => {
                for (off, v) in Self::child_counts(&self.tag, children) {
                    put(out, off, v);
                }
                for c in children {
                    c.write(out);
                }
                let total = (out.len() - start) as u32;
                put(out, 8, total);
            }
            Body::Leaf(data) => {
                out.extend_from_slice(data);
                let total = (out.len() - start) as u32;
                put(out, 8, total);
            }
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::new();
        self.write(&mut v);
        v
    }
}
