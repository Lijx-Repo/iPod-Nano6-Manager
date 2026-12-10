//! Árbol de bloques de iTunesDB que conserva todos los bytes.
//!
//! Cada bloque guarda su cabecera completa sin interpretar. Al serializar sólo se
//! recalculan los tamaños (offset 8) y los contadores de hijos; el resto de campos,
//! incluidos los que aún no entendemos, se escriben tal cual. Así, leer y volver a
//! escribir una base sin cambios produce exactamente los mismos bytes.
//!
//! Tipos de bloque:
//! - **Contenedor** (`mhbd`, `mhsd`, `mhit`, `mhyp`, `mhip`, `mhia`, `mhii`): cabecera,
//!   hijos y tamaño total en el offset 8.
//! - **Lista** (`mhlt`, `mhlp`, `mhla`, `mhli`): sólo cabecera; el offset 8 es el número
//!   de elementos, que van justo después, dentro del `mhsd` padre.
//! - **Hoja** (`mhod` y desconocidos): cabecera + datos.

use crate::bytes::{tag_str, Reader};
use crate::{fmt_err, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub tag: [u8; 4],
    /// Cabecera completa (incluye la etiqueta y los campos de tamaño).
    pub header: Vec<u8>,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Body {
    /// Datos tras la cabecera (mhod, bloques desconocidos).
    Leaf(Vec<u8>),
    /// Bloques hijos (contenedores).
    Children(Vec<Chunk>),
    /// Lista: sus elementos (se escriben a continuación de la cabecera de la lista).
    List(Vec<Chunk>),
}

// También sirve para ArtworkDB (mhfd → mhsd → mhli/mhla/mhlf → mhii/mhif).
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

    /// Lee un bloque en `off`. Devuelve el bloque y cuántos bytes ocupa.
    /// Para una lista, los bytes incluyen sus elementos.
    pub fn parse(buf: &[u8], off: usize) -> Result<(Chunk, usize)> {
        let r = Reader::new(buf);
        let tag = r.tag(off)?;
        let header_len = r.u32(off + 4)? as usize;
        if header_len < 12 {
            return fmt_err(format!("bloque '{}' en {off:#x} con cabecera de {header_len} bytes", tag_str(&tag)));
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
            return fmt_err(format!("bloque '{}' en {off:#x}: tamaño {total} < cabecera {header_len}", tag_str(&tag)));
        }
        r.slice(off, total)?; // comprueba límites
        if is_container(&tag) {
            let mut children = Vec::new();
            let mut pos = off + header_len;
            while pos < off + total {
                let (c, n) = Chunk::parse(buf, pos)?;
                if n == 0 {
                    return fmt_err(format!("bloque vacío en {pos:#x}"));
                }
                children.push(c);
                pos += n;
            }
            if pos != off + total {
                return fmt_err(format!("los hijos de '{}' en {off:#x} se salen de su tamaño", tag_str(&tag)));
            }
            Ok((Chunk { tag, header, body: Body::Children(children) }, total))
        } else {
            let data = buf[off + header_len..off + total].to_vec();
            Ok((Chunk { tag, header, body: Body::Leaf(data) }, total))
        }
    }

    /// Lee una secuencia de bloques que ocupa todo `buf`.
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

    /// Contadores de la cabecera que dependen de los hijos: (offset, valor).
    fn child_counts(tag: &[u8; 4], children: &[Chunk]) -> Vec<(usize, u32)> {
        let count = |t: &[u8; 4]| children.iter().filter(|x| &x.tag == t).count() as u32;
        match tag {
            b"mhbd" | b"mhfd" => vec![(0x14, count(b"mhsd"))],
            b"mhit" | b"mhip" | b"mhia" | b"mhii" => vec![(0x0C, count(b"mhod"))],
            b"mhyp" => vec![(0x0C, count(b"mhod")), (0x10, count(b"mhip"))],
            _ => vec![],
        }
    }

    /// Serializa el bloque (y sus hijos) al final de `out`.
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
