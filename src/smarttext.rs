//! Reglas de listas inteligentes escritas como texto, para la línea de órdenes y la API en C.
//!
//! Una regla es `<campo> <operación> <valor>`; mayúsculas y tildes dan igual:
//!
//! - Texto (`titulo`, `album`, `artista`, `artista-album`, `genero`, `compositor`,
//!   `comentario`, `clase`): `es`, `no-es`, `contiene`, `no-contiene`, `empieza`,
//!   `no-empieza`, `termina`, `no-termina`. Ej.: `artista contiene Uematsu`.
//! - Números (`anio`, `pista`, `disco`, `bitrate` en kbps, `frecuencia` en Hz, `tamano` en MB,
//!   `bytes`, `duracion` en segundos, `duracion-ms`, `reproducciones`, `saltos`, `estrellas`
//!   de 0 a 5, `valoracion` de 0 a 100): `=`, `!=`, `>`, `>=`, `<`, `<=`, `entre A y B`,
//!   `fuera-de A y B`. Ej.: `estrellas >= 4`, `anio entre 1990 y 1999`.
//! - Fechas (`anadida`, `modificada`, `escuchada`, `saltada`): `en-los-ultimos N dias|semanas|meses`,
//!   `no-en-los-ultimos …`, `antes AAAA-MM-DD`, `despues AAAA-MM-DD`, `entre F y F`,
//!   `fuera-de F y F`. Ej.: `anadida en-los-ultimos 30 dias`.
//! - `recopilatorio`, `no-recopilatorio`.
//! - `tipo es musica|audiolibro|podcast` (o varios separados por comas), `tipo no-es …`.
//! - `en-lista <lista>`, `no-en-lista <lista>` (nombre o id).
//!
//! Un límite es `N canciones|minutos|horas|mb|gb [orden]`, con orden `azar` (por defecto),
//! `titulo`, `album`, `artista`, `genero`, `recientes`, `antiguas`, `mas-escuchadas`,
//! `menos-escuchadas`, `escuchadas-hace-poco`, `escuchadas-hace-mucho`, `mejor-valoradas` o
//! `peor-valoradas`. Ej.: `25 canciones mas-escuchadas`.

use crate::audio::MediaKind;
use crate::smart::*;
use crate::{Error, Result};

fn norm(s: &str) -> String {
    s.trim()
        .chars()
        .map(|c| match c {
            'á' | 'Á' => 'a',
            'é' | 'É' => 'e',
            'í' | 'Í' => 'i',
            'ó' | 'Ó' => 'o',
            'ú' | 'Ú' | 'ü' | 'Ü' => 'u',
            'ñ' | 'Ñ' => 'n',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

fn bad<T>(msg: String) -> Result<T> {
    Err(Error::Format(msg))
}

const TEXT_FIELDS: [(&str, TextField); 8] = [
    ("titulo", TextField::Title),
    ("album", TextField::Album),
    ("artista", TextField::Artist),
    ("artista-album", TextField::AlbumArtist),
    ("genero", TextField::Genre),
    ("compositor", TextField::Composer),
    ("comentario", TextField::Comment),
    ("clase", TextField::Kind),
];
const TEXT_OPS: [(&str, TextOp); 8] = [
    ("es", TextOp::Is),
    ("no-es", TextOp::IsNot),
    ("contiene", TextOp::Contains),
    ("no-contiene", TextOp::DoesNotContain),
    ("empieza", TextOp::StartsWith),
    ("no-empieza", TextOp::DoesNotStartWith),
    ("termina", TextOp::EndsWith),
    ("no-termina", TextOp::DoesNotEndWith),
];
/// (nombre, campo, multiplicador del valor escrito)
const NUM_FIELDS: [(&str, NumField, u64); 14] = [
    ("anio", NumField::Year, 1),
    ("ano", NumField::Year, 1),
    ("pista", NumField::TrackNumber, 1),
    ("disco", NumField::DiscNumber, 1),
    ("bitrate", NumField::Bitrate, 1),
    ("frecuencia", NumField::SampleRate, 1),
    ("tamano", NumField::Size, 1 << 20),
    ("bytes", NumField::Size, 1),
    ("duracion", NumField::Duration, 1000),
    ("duracion-ms", NumField::Duration, 1),
    ("reproducciones", NumField::PlayCount, 1),
    ("saltos", NumField::SkipCount, 1),
    ("estrellas", NumField::Rating, 20),
    ("valoracion", NumField::Rating, 1),
];
const NUM_OPS: [(&str, NumOp); 6] = [
    ("=", NumOp::Is),
    ("!=", NumOp::IsNot),
    (">", NumOp::GreaterThan),
    ("<=", NumOp::NotGreaterThan),
    ("<", NumOp::LessThan),
    (">=", NumOp::NotLessThan),
];
const DATE_FIELDS: [(&str, DateField); 4] = [
    ("anadida", DateField::Added),
    ("modificada", DateField::Modified),
    ("escuchada", DateField::LastPlayed),
    ("saltada", DateField::LastSkipped),
];
const UNITS: [(&str, TimeUnit); 6] = [
    ("dias", TimeUnit::Days),
    ("dia", TimeUnit::Days),
    ("semanas", TimeUnit::Weeks),
    ("semana", TimeUnit::Weeks),
    ("meses", TimeUnit::Months),
    ("mes", TimeUnit::Months),
];
const KINDS: [(&str, MediaKind); 3] = [("musica", MediaKind::Music), ("audiolibro", MediaKind::Audiobook), ("podcast", MediaKind::Podcast)];
const LIMIT_KINDS: [(&str, LimitKind); 5] = [
    ("canciones", LimitKind::Songs),
    ("minutos", LimitKind::Minutes),
    ("horas", LimitKind::Hours),
    ("mb", LimitKind::Megabytes),
    ("gb", LimitKind::Gigabytes),
];
const ORDERS: [(&str, LimitOrder); 13] = [
    ("azar", LimitOrder::Random),
    ("titulo", LimitOrder::Title),
    ("album", LimitOrder::Album),
    ("artista", LimitOrder::Artist),
    ("genero", LimitOrder::Genre),
    ("recientes", LimitOrder::MostRecentlyAdded),
    ("antiguas", LimitOrder::LeastRecentlyAdded),
    ("mas-escuchadas", LimitOrder::MostPlayed),
    ("menos-escuchadas", LimitOrder::LeastPlayed),
    ("escuchadas-hace-poco", LimitOrder::MostRecentlyPlayed),
    ("escuchadas-hace-mucho", LimitOrder::LeastRecentlyPlayed),
    ("mejor-valoradas", LimitOrder::HighestRating),
    ("peor-valoradas", LimitOrder::LowestRating),
];

fn find<T: Copy>(table: &[(&str, T)], key: &str) -> Option<T> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}
fn name_of<T: PartialEq>(table: &[(&'static str, T)], v: &T) -> &'static str {
    table.iter().find(|(_, x)| x == v).map(|(k, _)| *k).unwrap_or("?")
}

fn number(s: &str) -> Result<u64> {
    s.parse::<u64>().or_else(|_| bad(format!("'{s}' no es un número")))
}

/// AAAA-MM-DD (hora local) → segundos Unix del comienzo de ese día.
fn date(s: &str) -> Result<i64> {
    let p: Vec<&str> = s.split('-').collect();
    let n = |x: &str| x.parse::<i64>().ok();
    let (Some(y), Some(m), Some(d)) = (p.first().and_then(|x| n(x)), p.get(1).and_then(|x| n(x)), p.get(2).and_then(|x| n(x))) else {
        return bad(format!("'{s}' no es una fecha AAAA-MM-DD"));
    };
    if p.len() != 3 || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return bad(format!("'{s}' no es una fecha AAAA-MM-DD"));
    }
    // Fecha civil → días desde 1970 (algoritmo de Howard Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Ok(crate::localtime::local_to_utc(days * 86_400))
}

/// Segundos Unix → AAAA-MM-DD en hora local.
fn show_date(t: i64) -> String {
    let days = crate::localtime::utc_to_local(t).div_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `A y B` → (A, B)
fn pair<'a>(words: &[&'a str]) -> Result<(&'a str, &'a str)> {
    match words {
        [a, y, b] if norm(y) == "y" => Ok((a, b)),
        _ => bad("se esperaba '<valor> y <valor>'".into()),
    }
}

impl Rule {
    /// Lee una regla escrita como texto (ver el módulo). `playlist` traduce el nombre o id de
    /// una lista a su id, para `en-lista`.
    pub fn parse(text: &str, playlist: &dyn Fn(&str) -> Result<u64>) -> Result<Rule> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let Some(first) = words.first() else { return bad("regla vacía".into()) };
        let field = norm(first);
        let op = words.get(1).map(|w| norm(w)).unwrap_or_default();
        let rest = words.get(2..).unwrap_or(&[]);
        let value = rest.join(" ");
        let value = value.trim_matches('"');

        match field.as_str() {
            "recopilatorio" if words.len() == 1 => return Ok(Rule::Compilation(true)),
            "no-recopilatorio" if words.len() == 1 => return Ok(Rule::Compilation(false)),
            "en-lista" | "no-en-lista" => {
                let name = words[1..].join(" ");
                if name.is_empty() {
                    return bad(format!("{field} necesita una lista"));
                }
                return Ok(Rule::Playlist { id: playlist(name.trim_matches('"'))?, negate: field == "no-en-lista" });
            }
            "tipo" => {
                let negate = match op.as_str() {
                    "es" => false,
                    "no-es" => true,
                    _ => return bad("tipo: usa 'es' o 'no-es'".into()),
                };
                let mut kinds = 0;
                for k in value.split(',') {
                    kinds |= find(&KINDS, &norm(k))
                        .ok_or_else(|| Error::Format(format!("tipo '{k}': musica, audiolibro o podcast")))?
                        .code();
                }
                return Ok(Rule::MediaKind { kinds, negate });
            }
            _ => {}
        }
        if let Some(f) = find(&TEXT_FIELDS, &field) {
            let op = find(&TEXT_OPS, &op).ok_or_else(|| Error::Format(format!("{field}: operación '{op}' desconocida")))?;
            return Ok(Rule::Text { field: f, op, value: value.to_owned() });
        }
        if let Some((_, f, mul)) = NUM_FIELDS.iter().find(|(k, ..)| *k == field) {
            let v = |s: &str| -> Result<u64> { Ok(number(s)? * mul) };
            return match op.as_str() {
                "entre" | "fuera-de" => {
                    let (a, b) = pair(rest)?;
                    Ok(Rule::NumberRange { field: *f, from: v(a)?, to: v(b)?, negate: op == "fuera-de" })
                }
                _ => {
                    let o = find(&NUM_OPS, &op).ok_or_else(|| Error::Format(format!("{field}: operación '{op}' desconocida")))?;
                    match rest {
                        [x] => Ok(Rule::Number { field: *f, op: o, value: v(x)? }),
                        _ => bad(format!("{field} {op}: falta el número")),
                    }
                }
            };
        }
        if let Some(f) = find(&DATE_FIELDS, &field) {
            return match op.as_str() {
                "en-los-ultimos" | "no-en-los-ultimos" => match rest {
                    [n, u] => Ok(Rule::InTheLast {
                        field: f,
                        amount: u32::try_from(number(n)?).or_else(|_| bad(format!("'{n}' es demasiado grande")))?,
                        unit: find(&UNITS, &norm(u)).ok_or_else(|| Error::Format(format!("'{u}': dias, semanas o meses")))?,
                        negate: op.starts_with("no-"),
                    }),
                    _ => bad(format!("{field} {op}: se esperaba '<número> dias|semanas|meses'")),
                },
                "antes" | "despues" => match rest {
                    [d] if op == "antes" => Ok(Rule::Date { field: f, op: NumOp::LessThan, value: date(d)? }),
                    [d] => Ok(Rule::Date { field: f, op: NumOp::GreaterThan, value: date(d)? + 86_399 }),
                    _ => bad(format!("{field} {op}: falta la fecha")),
                },
                "entre" | "fuera-de" => {
                    let (a, b) = pair(rest)?;
                    Ok(Rule::DateRange { field: f, from: date(a)?, to: date(b)? + 86_399, negate: op == "fuera-de" })
                }
                _ => bad(format!("{field}: operación '{op}' desconocida")),
            };
        }
        bad(format!("campo '{first}' desconocido"))
    }

    /// La regla como texto, en la misma forma que lee [`Rule::parse`]. `playlist` da el
    /// nombre de una lista a partir de su id.
    pub fn describe(&self, playlist: &dyn Fn(u64) -> String) -> String {
        match self {
            Rule::Text { field, op, value } => {
                format!("{} {} {value}", name_of(&TEXT_FIELDS, field), name_of(&TEXT_OPS, op))
            }
            Rule::Number { field, op, value } => {
                let (name, v) = num_name(*field, &[*value]);
                format!("{name} {} {}", name_of(&NUM_OPS, op), v[0])
            }
            Rule::NumberRange { field, from, to, negate } => {
                let (name, v) = num_name(*field, &[*from, *to]);
                format!("{name} {} {} y {}", if *negate { "fuera-de" } else { "entre" }, v[0], v[1])
            }
            Rule::Date { field, op, value } => {
                let f = name_of(&DATE_FIELDS, field);
                match op {
                    NumOp::LessThan => format!("{f} antes {}", show_date(*value)),
                    NumOp::GreaterThan => format!("{f} despues {}", show_date(*value)),
                    _ => format!("{f} {} {}", name_of(&NUM_OPS, op), show_date(*value)),
                }
            }
            Rule::DateRange { field, from, to, negate } => format!(
                "{} {} {} y {}",
                name_of(&DATE_FIELDS, field),
                if *negate { "fuera-de" } else { "entre" },
                show_date(*from),
                show_date(*to)
            ),
            Rule::InTheLast { field, amount, unit, negate } => format!(
                "{} {}en-los-ultimos {amount} {}",
                name_of(&DATE_FIELDS, field),
                if *negate { "no-" } else { "" },
                match unit {
                    TimeUnit::Days => "dias",
                    TimeUnit::Weeks => "semanas",
                    TimeUnit::Months => "meses",
                }
            ),
            Rule::Compilation(true) => "recopilatorio".into(),
            Rule::Compilation(false) => "no-recopilatorio".into(),
            Rule::MediaKind { kinds, negate } => {
                let names: Vec<&str> = KINDS.iter().filter(|(_, k)| kinds & k.code() != 0).map(|(n, _)| *n).collect();
                let known = KINDS.iter().fold(0, |a, (_, k)| a | k.code());
                let mut s = names.join(",");
                if kinds & !known != 0 {
                    s = format!("{s}{}(otros {:#x})", if s.is_empty() { "" } else { "," }, kinds & !known);
                }
                format!("tipo {} {s}", if *negate { "no-es" } else { "es" })
            }
            Rule::Playlist { id, negate } => format!("{}en-lista {}", if *negate { "no-" } else { "" }, playlist(*id)),
            Rule::Other { field, action, .. } => format!("(regla que ipodkit no entiende: campo {field:#x}, operación {action:#x})"),
        }
    }
}

/// Nombre del campo y valores en las unidades más cómodas que se puedan leer de vuelta.
fn num_name(field: NumField, vals: &[u64]) -> (&'static str, Vec<u64>) {
    NUM_FIELDS
        .iter()
        .filter(|(_, f, _)| *f == field)
        .rev()
        .max_by_key(|(_, _, mul)| if vals.iter().all(|v| v % mul == 0) { *mul } else { 0 })
        .map(|(n, _, mul)| (*n, vals.iter().map(|v| v / mul).collect()))
        .unwrap()
}

impl Limit {
    /// Lee un límite: `N canciones|minutos|horas|mb|gb [orden]`.
    pub fn parse(text: &str) -> Result<Limit> {
        let w: Vec<String> = text.split_whitespace().map(norm).collect();
        let (value, kind, order) = match w.as_slice() {
            [n, k] => (n, k, "azar"),
            [n, k, o] => (n, k, o.as_str()),
            _ => return bad("límite: '<número> canciones|minutos|horas|mb|gb [orden]'".into()),
        };
        let value = u32::try_from(number(value)?).or_else(|_| bad("límite demasiado grande".into()))?;
        Ok(Limit {
            value,
            kind: find(&LIMIT_KINDS, kind).ok_or_else(|| Error::Format(format!("límite en '{kind}': canciones, minutos, horas, mb o gb")))?,
            order: find(&ORDERS, order).ok_or_else(|| Error::Format(format!("orden '{order}' desconocido")))?,
        })
    }

    pub fn describe(&self) -> String {
        format!("{} {} {}", self.value, name_of(&LIMIT_KINDS, &self.kind), name_of(&ORDERS, &self.order))
    }
}

impl SmartRules {
    /// Las reglas como texto, una por línea: `todas`/`alguna`, las reglas y `límite …`.
    pub fn describe(&self, playlist: &dyn Fn(u64) -> String) -> String {
        let mut s = String::new();
        if self.rules.is_empty() {
            s += "todas las canciones\n";
        } else {
            s += match self.matching {
                Match::All => "cumplen todas:\n",
                Match::Any => "cumplen alguna:\n",
            };
            for r in &self.rules {
                s += &format!("  {}\n", r.describe(playlist));
            }
        }
        if let Some(l) = &self.limit {
            s += &format!("límite: {}\n", l.describe());
        }
        s
    }
}
