//! API en C de ipodkit. La documentación para quien la usa está en `include/ipodkit.h`.
//!
//! Convenciones:
//! - Los textos van en UTF-8 terminados en NUL.
//! - Las funciones devuelven un código `IPODKIT_*` (0 = bien). El mensaje del último error del
//!   hilo se lee con `ipodkit_last_error()`.
//! - Lo que devuelve la biblioteca se libera con su función `*_free`. Los textos de una lista
//!   valen mientras no se libere la lista.
//! - Ningún pánico de Rust cruza la frontera: se convierte en `IPODKIT_ERR_INTERNAL`.

#![allow(clippy::missing_safety_doc)]

use crate::audio::TrackInfo;
use crate::batch::Batch;
use crate::edit::TrackEdit;
use crate::hashab::LIBGPOD_RND;
use crate::itunesdb::{mac_to_unix, Track};
use crate::playlist::PlaylistSummary;
use crate::{Error, Ipod};
use std::cell::RefCell;
use std::ffi::{c_char, c_int, CStr, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Duration;

pub const IPODKIT_OK: c_int = 0;
pub const IPODKIT_ERR_ARGUMENT: c_int = 1;
pub const IPODKIT_ERR_IO: c_int = 2;
pub const IPODKIT_ERR_FORMAT: c_int = 3;
pub const IPODKIT_ERR_NOT_FOUND: c_int = 4;
pub const IPODKIT_ERR_DATABASE: c_int = 5;
pub const IPODKIT_ERR_DEVICE: c_int = 6;
pub const IPODKIT_ERR_INTERNAL: c_int = 7;

/// Valor de los números de `ipodkit_track_edit` que significa "no cambiar".
pub const IPODKIT_KEEP: i32 = -1;
/// Tipos de contenido (`media_kind`).
pub const IPODKIT_MEDIA_MUSIC: i32 = 1;
pub const IPODKIT_MEDIA_PODCAST: i32 = 4;
pub const IPODKIT_MEDIA_AUDIOBOOK: i32 = 8;

fn media_kind(v: i32) -> R<Option<crate::audio::MediaKind>> {
    match v {
        IPODKIT_KEEP => Ok(None),
        v => crate::audio::MediaKind::from_code(v.max(0) as u32)
            .filter(|_| v > 0)
            .map(Some)
            .ok_or_else(|| Fail::Arg(format!("media_kind = {v}: usa IPODKIT_MEDIA_* o IPODKIT_KEEP"))),
    }
}

// ---------------------------------------------------------------- errores

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn set_error(msg: &str) {
    let s = CString::new(msg.replace('\0', " ")).unwrap_or_default();
    LAST_ERROR.with(|e| *e.borrow_mut() = s);
}

enum Fail {
    Arg(String),
    Lib(Error),
}

impl From<Error> for Fail {
    fn from(e: Error) -> Self {
        Fail::Lib(e)
    }
}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail::Lib(Error::Io(e))
    }
}

type R<T> = std::result::Result<T, Fail>;

fn code(e: &Error) -> c_int {
    match e {
        Error::Io(_) => IPODKIT_ERR_IO,
        Error::Plist(_) | Error::Sqlite(_) => IPODKIT_ERR_DATABASE,
        Error::Format(_) => IPODKIT_ERR_FORMAT,
        Error::NotFound(_) => IPODKIT_ERR_NOT_FOUND,
        Error::Device(_) => IPODKIT_ERR_DEVICE,
    }
}

/// Ejecuta `f` sin dejar escapar pánicos y traduce el resultado a un código.
fn guard(f: impl FnOnce() -> R<()>) -> c_int {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(())) => {
            set_error("");
            IPODKIT_OK
        }
        Ok(Err(Fail::Arg(m))) => {
            set_error(&m);
            IPODKIT_ERR_ARGUMENT
        }
        Ok(Err(Fail::Lib(e))) => {
            set_error(&e.to_string());
            code(&e)
        }
        Err(p) => {
            let m = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            set_error(&format!("error interno de ipodkit: {m}"));
            IPODKIT_ERR_INTERNAL
        }
    }
}

unsafe fn text<'a>(p: *const c_char, what: &str) -> R<&'a str> {
    if p.is_null() {
        return Err(Fail::Arg(format!("{what} es NULL")));
    }
    CStr::from_ptr(p).to_str().map_err(|_| Fail::Arg(format!("{what} no es UTF-8 válido")))
}

unsafe fn opt_text<'a>(p: *const c_char, what: &str) -> R<Option<&'a str>> {
    if p.is_null() {
        Ok(None)
    } else {
        text(p, what).map(Some)
    }
}

unsafe fn handle<'a, T>(p: *const T, what: &str) -> R<&'a T> {
    p.as_ref().ok_or_else(|| Fail::Arg(format!("{what} es NULL")))
}

unsafe fn put<T>(p: *mut T, v: T) {
    if !p.is_null() {
        p.write(v);
    }
}

fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', " ")).unwrap_or_default()
}

fn opt_cstring(s: Option<&str>) -> Option<CString> {
    s.map(cstring)
}

fn cptr(s: &Option<CString>) -> *const c_char {
    s.as_ref().map_or(ptr::null(), |s| s.as_ptr())
}

/// Mensaje del último error en este hilo ("" si la última llamada fue bien). Vale hasta la
/// siguiente llamada a ipodkit en el mismo hilo; no hay que liberarlo.
#[no_mangle]
pub extern "C" fn ipodkit_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Versión de la biblioteca ("0.1.0"). No hay que liberarla.
#[no_mangle]
pub extern "C" fn ipodkit_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

/// Libera un texto devuelto por ipodkit.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

// ---------------------------------------------------------------- iPod

/// Abre el iPod montado en `root` (la carpeta que contiene `iPod_Control`, p. ej. "F:\\").
#[no_mangle]
pub unsafe extern "C" fn ipodkit_open(root: *const c_char, out: *mut *mut Ipod) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        let ipod = Ipod::open(text(root, "root")?)?;
        out.write(Box::into_raw(Box::new(ipod)));
        Ok(())
    })
}

/// Cierra un iPod abierto con `ipodkit_open`. Admite NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_close(ipod: *mut Ipod) {
    if !ipod.is_null() {
        drop(Box::from_raw(ipod));
    }
}

/// Modelo ("iPod nano (6ª generación)") y número de serie (puede ser NULL). Liberar con
/// `ipodkit_string_free`. Cualquiera de los dos punteros de salida puede ser NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_device_info(ipod: *const Ipod, model: *mut *mut c_char, serial: *mut *mut c_char) -> c_int {
    guard(|| {
        let s = handle(ipod, "ipod")?.sysinfo()?;
        put(model, cstring(s.model_name()).into_raw());
        put(serial, s.serial_number.as_deref().map_or(ptr::null_mut(), |v| cstring(v).into_raw()));
        Ok(())
    })
}

/// Comprueba las firmas (Locations.itdb.cbk e iTunesCDB). Cada salida puede ser NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_verify(ipod: *const Ipod, cbk_ok: *mut bool, itunesdb_ok: *mut bool) -> c_int {
    guard(|| {
        let v = handle(ipod, "ipod")?.verify_hashab()?;
        put(cbk_ok, v.cbk_ok);
        put(itunesdb_ok, v.itunesdb_ok);
        Ok(())
    })
}

// ---------------------------------------------------------------- lotes

/// Abre un lote: copia la base a una carpeta temporal para hacer muchas operaciones y
/// escribirlas en el iPod de una vez. Ver `ipodkit_batch_ipod`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_batch_begin(ipod: *const Ipod, out: *mut *mut Batch) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        let b = handle(ipod, "ipod")?.batch()?;
        out.write(Box::into_raw(Box::new(b)));
        Ok(())
    })
}

/// El iPod de trabajo del lote: se usa con las funciones normales. Vale hasta cerrar el lote
/// y no se cierra con `ipodkit_close`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_batch_ipod(batch: *const Batch) -> *const Ipod {
    batch.as_ref().map_or(ptr::null(), |b| &**b as *const Ipod)
}

/// Escribe en el iPod los cambios del lote y lo cierra (también si falla).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_batch_commit(batch: *mut Batch) -> c_int {
    guard(|| {
        if batch.is_null() {
            return Err(Fail::Arg("batch es NULL".into()));
        }
        Box::from_raw(batch).commit()?;
        Ok(())
    })
}

/// Descarta el lote (el iPod queda como estaba y se borra el audio copiado) y lo cierra.
/// Admite NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_batch_abort(batch: *mut Batch) -> c_int {
    guard(|| {
        if !batch.is_null() {
            Box::from_raw(batch).abort()?;
        }
        Ok(())
    })
}

// ---------------------------------------------------------------- canciones

/// Datos de una canción. Los textos son NULL si el campo está vacío y valen mientras viva la
/// lista de la que salen.
#[repr(C)]
pub struct IpodkitTrack {
    pub id: u32,
    pub dbid: u64,
    pub title: *const c_char,
    pub artist: *const c_char,
    pub album: *const c_char,
    pub album_artist: *const c_char,
    pub genre: *const c_char,
    pub composer: *const c_char,
    pub comment: *const c_char,
    /// "MP3" o "M4A".
    pub filetype: *const c_char,
    /// Ruta en el iPod, p. ej. ":iPod_Control:Music:F01:ABCD.mp3".
    pub ipod_path: *const c_char,
    /// Ruta completa del archivo en este equipo, p. ej. "F:\\iPod_Control\\Music\\F01\\ABCD.mp3".
    pub file_path: *const c_char,
    pub year: u32,
    pub track_number: u32,
    pub track_count: u32,
    pub disc_number: u32,
    pub disc_count: u32,
    pub length_ms: u32,
    pub bitrate_kbps: u32,
    pub sample_rate: u32,
    pub size_bytes: u32,
    /// Reproducciones (las que lleva el iPod, Dynamic.itdb).
    pub play_count: u32,
    /// 0-100 (20 por estrella).
    pub rating: u32,
    /// Fechas en segundos Unix (UTC); 0 si no hay.
    pub time_added: i64,
    pub last_played: i64,
    /// Id de la imagen de portada (0 = sin portada). Ver `ipodkit_track_artwork`.
    pub artwork_id: u32,
    pub skip_count: u32,
    /// Reproducciones y saltos hechos en el iPod desde el último `ipodkit_mark_stats_synced`.
    pub new_plays: u32,
    pub new_skips: u32,
    pub last_skipped: i64,
    /// IPODKIT_MEDIA_MUSIC, _PODCAST o _AUDIOBOOK (otros valores: vídeo, etc.).
    pub media_kind: u32,
}

struct OwnedTrack {
    t: Track,
    st: crate::stats::TrackStats,
    s: [Option<CString>; 10],
}

/// Lista de canciones (opaca).
pub struct IpodkitTracks {
    items: Vec<OwnedTrack>,
}

fn owned_tracks(ipod: &Ipod, tracks: Vec<Track>) -> R<Box<IpodkitTracks>> {
    let root = &ipod.root;
    let stats = ipod.stats()?;
    let items = tracks
        .into_iter()
        .map(|t| {
            let st = |k: u32| opt_cstring(t.strings.get(&k).map(String::as_str).filter(|s| !s.is_empty()));
            let file = t.ipod_path().map(|p| {
                let mut f: PathBuf = root.to_path_buf();
                f.extend(p.split(':').filter(|c| !c.is_empty()));
                f.to_string_lossy().into_owned()
            });
            let s = [
                st(1),
                st(4),
                st(3),
                st(22),
                st(5),
                st(12),
                st(8),
                opt_cstring(Some(t.filetype.trim()).filter(|s| !s.is_empty())),
                st(2),
                opt_cstring(file.as_deref()),
            ];
            let st = stats.get(&t.dbid).copied().unwrap_or_default();
            OwnedTrack { t, st, s }
        })
        .collect();
    Ok(Box::new(IpodkitTracks { items }))
}

/// Todas las canciones del iPod, en el orden de la base de datos.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_list_tracks(ipod: *const Ipod, out: *mut *mut IpodkitTracks) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        let ipod = handle(ipod, "ipod")?;
        out.write(Box::into_raw(owned_tracks(ipod, ipod.database()?.tracks)?));
        Ok(())
    })
}

/// Canciones cuyo id es `query` o cuyo título contiene `query` (sin distinguir mayúsculas).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_find_tracks(ipod: *const Ipod, query: *const c_char, out: *mut *mut IpodkitTracks) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        let ipod = handle(ipod, "ipod")?;
        let found = ipod.find_tracks(text(query, "query")?)?;
        out.write(Box::into_raw(owned_tracks(ipod, found)?));
        Ok(())
    })
}

/// Número de canciones de la lista (0 si es NULL).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_tracks_count(list: *const IpodkitTracks) -> usize {
    list.as_ref().map_or(0, |l| l.items.len())
}

/// Copia en `out` los datos de la canción `index` de la lista.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_tracks_get(list: *const IpodkitTracks, index: usize, out: *mut IpodkitTrack) -> c_int {
    guard(|| {
        let l = handle(list, "list")?;
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        let o = l
            .items
            .get(index)
            .ok_or_else(|| Fail::Arg(format!("índice {index} fuera de la lista ({} canciones)", l.items.len())))?;
        let (t, s, st) = (&o.t, &o.s, &o.st);
        out.write(IpodkitTrack {
            id: t.id,
            dbid: t.dbid,
            title: cptr(&s[0]),
            artist: cptr(&s[1]),
            album: cptr(&s[2]),
            album_artist: cptr(&s[3]),
            genre: cptr(&s[4]),
            composer: cptr(&s[5]),
            comment: cptr(&s[6]),
            filetype: cptr(&s[7]),
            ipod_path: cptr(&s[8]),
            file_path: cptr(&s[9]),
            year: t.year,
            track_number: t.track_nr,
            track_count: t.total_tracks,
            disc_number: t.disc_nr,
            disc_count: t.total_discs,
            length_ms: t.length_ms,
            bitrate_kbps: t.bitrate,
            sample_rate: t.samplerate,
            size_bytes: t.size,
            play_count: st.play_count,
            rating: st.rating as u32,
            time_added: mac_to_unix(t.time_added).unwrap_or(0),
            last_played: st.last_played.unwrap_or(0),
            artwork_id: t.artwork_id,
            skip_count: st.skip_count,
            new_plays: st.new_plays,
            new_skips: st.new_skips,
            last_skipped: st.last_skipped.unwrap_or(0),
            media_kind: t.media_type,
        });
        Ok(())
    })
}

/// Libera una lista de canciones. Admite NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_tracks_free(list: *mut IpodkitTracks) {
    if !list.is_null() {
        drop(Box::from_raw(list));
    }
}

/// Resultado de `ipodkit_add_track`.
#[repr(C)]
pub struct IpodkitAdded {
    pub id: u32,
    pub dbid: u64,
    /// Id de la imagen de portada (0 si no tiene).
    pub artwork_id: u32,
    /// La portada ya estaba en el iPod y se ha reutilizado.
    pub artwork_reused: bool,
}

/// Copia al iPod un MP3, AAC o Apple Lossless (.m4a/.m4b) y lo añade a la biblioteca con los
/// datos de sus etiquetas. `title` y `artwork_path` (JPEG/PNG) son opcionales (NULL) y
/// sustituyen al título y a la portada del archivo. `out` puede ser NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_add_track(
    ipod: *const Ipod,
    audio_path: *const c_char,
    title: *const c_char,
    artwork_path: *const c_char,
    out: *mut IpodkitAdded,
) -> c_int {
    ipodkit_add_track_as(ipod, audio_path, title, artwork_path, IPODKIT_KEEP, out)
}

/// Como `ipodkit_add_track`, indicando el tipo de contenido (IPODKIT_MEDIA_*); con
/// IPODKIT_KEEP se deduce del archivo (.m4b = audiolibro; si no, música).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_add_track_as(
    ipod: *const Ipod,
    audio_path: *const c_char,
    title: *const c_char,
    artwork_path: *const c_char,
    media_kind_: i32,
    out: *mut IpodkitAdded,
) -> c_int {
    guard(|| {
        let ipod = handle(ipod, "ipod")?;
        let audio = Path::new(text(audio_path, "audio_path")?);
        let mut info = TrackInfo::from_file(audio)?;
        if let Some(t) = opt_text(title, "title")? {
            info.title = t.to_owned();
        }
        if let Some(a) = opt_text(artwork_path, "artwork_path")? {
            info.artwork = Some(std::fs::read(a)?);
        }
        if let Some(k) = media_kind(media_kind_)? {
            info.media_kind = k;
        }
        let r = ipod.add_track(audio, &info, &LIBGPOD_RND)?;
        put(
            out,
            IpodkitAdded {
                id: r.id,
                dbid: r.pid as u64,
                artwork_id: r.artwork.map_or(0, |a| a.0),
                artwork_reused: r.artwork.is_some_and(|a| a.1),
            },
        );
        Ok(())
    })
}

/// Cambios para `ipodkit_edit_track`. Inicializar con `ipodkit_track_edit_init`.
/// Textos: NULL = no cambiar, "" = borrar. Números: IPODKIT_KEEP (-1) = no cambiar.
/// `artwork_path`: NULL = no cambiar, "" = quitar la portada, ruta = nueva portada (JPEG/PNG).
#[repr(C)]
pub struct IpodkitTrackEdit {
    pub title: *const c_char,
    pub artist: *const c_char,
    pub album: *const c_char,
    pub album_artist: *const c_char,
    pub genre: *const c_char,
    pub composer: *const c_char,
    pub comment: *const c_char,
    pub year: i32,
    pub track_number: i32,
    pub track_count: i32,
    pub disc_number: i32,
    pub disc_count: i32,
    pub artwork_path: *const c_char,
    /// IPODKIT_MEDIA_* o IPODKIT_KEEP.
    pub media_kind: i32,
}

/// Deja `edit` sin cambios (textos a NULL, números a IPODKIT_KEEP).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_track_edit_init(edit: *mut IpodkitTrackEdit) {
    put(
        edit,
        IpodkitTrackEdit {
            title: ptr::null(),
            artist: ptr::null(),
            album: ptr::null(),
            album_artist: ptr::null(),
            genre: ptr::null(),
            composer: ptr::null(),
            comment: ptr::null(),
            year: IPODKIT_KEEP,
            track_number: IPODKIT_KEEP,
            track_count: IPODKIT_KEEP,
            disc_number: IPODKIT_KEEP,
            disc_count: IPODKIT_KEEP,
            artwork_path: ptr::null(),
            media_kind: IPODKIT_KEEP,
        },
    );
}

unsafe fn to_edit(e: &IpodkitTrackEdit) -> R<TrackEdit> {
    let tx = |p: *const c_char, what: &str| -> R<Option<Option<String>>> {
        Ok(opt_text(p, what)?.map(|s| Some(s.to_owned()).filter(|s| !s.is_empty())))
    };
    let num = |v: i32, what: &str| -> R<Option<u32>> {
        match v {
            IPODKIT_KEEP => Ok(None),
            v if v >= 0 => Ok(Some(v as u32)),
            v => Err(Fail::Arg(format!("{what} = {v}: usa un valor >= 0 o IPODKIT_KEEP"))),
        }
    };
    let artwork = match opt_text(e.artwork_path, "artwork_path")? {
        None => None,
        Some("") => Some(None),
        Some(p) => Some(Some(std::fs::read(p)?)),
    };
    Ok(TrackEdit {
        title: opt_text(e.title, "title")?.map(str::to_owned),
        artist: tx(e.artist, "artist")?,
        album: tx(e.album, "album")?,
        album_artist: tx(e.album_artist, "album_artist")?,
        genre: tx(e.genre, "genre")?,
        composer: tx(e.composer, "composer")?,
        comment: tx(e.comment, "comment")?,
        year: num(e.year, "year")?,
        track_number: num(e.track_number, "track_number")?,
        track_count: num(e.track_count, "track_count")?,
        disc_number: num(e.disc_number, "disc_number")?,
        disc_count: num(e.disc_count, "disc_count")?,
        artwork,
        media_kind: media_kind(e.media_kind)?,
    })
}

/// Cambia los datos de la canción `dbid`. Lo no indicado se conserva.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_edit_track(ipod: *const Ipod, dbid: u64, edit: *const IpodkitTrackEdit) -> c_int {
    guard(|| {
        let ipod = handle(ipod, "ipod")?;
        let e = to_edit(handle(edit, "edit")?)?;
        ipod.edit_track(dbid, &e, &LIBGPOD_RND)?;
        Ok(())
    })
}

/// Quita la canción `dbid` del iPod (base de datos, listas y archivo).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_remove_track(ipod: *const Ipod, dbid: u64) -> c_int {
    guard(|| {
        handle(ipod, "ipod")?.remove_track(dbid, &LIBGPOD_RND)?;
        Ok(())
    })
}

// ---------------------------------------------------------------- valoraciones y reproducciones

/// Pone la valoración: 0 (sin valorar), 20, 40, 60, 80 o 100 (cinco estrellas).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_set_rating(ipod: *const Ipod, dbid: u64, rating: u32) -> c_int {
    guard(|| {
        let r = u8::try_from(rating).map_err(|_| Fail::Arg(format!("valoración {rating} fuera de 0-100")))?;
        handle(ipod, "ipod")?.set_rating(dbid, r, &LIBGPOD_RND)?;
        Ok(())
    })
}

/// Fija reproducciones y saltos (p. ej. 0 para reiniciarlos); quedan como referencia, con
/// `new_plays` y `new_skips` a 0.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_set_play_counts(ipod: *const Ipod, dbid: u64, plays: u32, skips: u32) -> c_int {
    guard(|| {
        handle(ipod, "ipod")?.set_play_counts(dbid, plays, skips, &LIBGPOD_RND)?;
        Ok(())
    })
}

/// Da por recogidas las reproducciones y saltos nuevos de todas las canciones (como iTunes
/// al sincronizar). `out_count` (puede ser NULL) recibe cuántas canciones tenían alguno.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_mark_stats_synced(ipod: *const Ipod, out_count: *mut usize) -> c_int {
    guard(|| {
        let n = handle(ipod, "ipod")?.mark_stats_synced()?;
        put(out_count, n);
        Ok(())
    })
}

// ---------------------------------------------------------------- portadas

/// Portada de una canción (opaca).
pub struct IpodkitImage {
    cover: crate::artwork::Cover,
}

/// Portada de la canción `dbid`. Si no tiene, devuelve IPODKIT_OK y deja `*out` a NULL.
/// Se elige el tamaño menor que mida al menos `min_size` píxeles de ancho (0 = el mayor).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_track_artwork(ipod: *const Ipod, dbid: u64, min_size: u32, out: *mut *mut IpodkitImage) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        out.write(ptr::null_mut());
        if let Some(cover) = handle(ipod, "ipod")?.track_artwork(dbid, min_size)? {
            out.write(Box::into_raw(Box::new(IpodkitImage { cover })));
        }
        Ok(())
    })
}

/// Tamaño de la imagen. Las salidas pueden ser NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_image_size(img: *const IpodkitImage, width: *mut u32, height: *mut u32) {
    if let Some(i) = img.as_ref() {
        put(width, i.cover.width);
        put(height, i.cover.height);
    }
}

/// Píxeles RGB (3 bytes por píxel, fila a fila, sin relleno). Valen mientras viva la imagen.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_image_rgb(img: *const IpodkitImage, len: *mut usize) -> *const u8 {
    match img.as_ref() {
        Some(i) => {
            put(len, i.cover.rgb.len());
            i.cover.rgb.as_ptr()
        }
        None => {
            put(len, 0);
            ptr::null()
        }
    }
}

/// Codifica la imagen en PNG. Liberar `*data` con `ipodkit_bytes_free(*data, *len)`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_image_png(img: *const IpodkitImage, data: *mut *mut u8, len: *mut usize) -> c_int {
    guard(|| {
        if data.is_null() || len.is_null() {
            return Err(Fail::Arg("data o len es NULL".into()));
        }
        let png = handle(img, "img")?.cover.to_png()?.into_boxed_slice();
        len.write(png.len());
        data.write(Box::into_raw(png).cast());
        Ok(())
    })
}

/// Libera unos bytes devueltos por ipodkit (admite NULL).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_bytes_free(data: *mut u8, len: usize) {
    if !data.is_null() {
        drop(Box::from_raw(ptr::slice_from_raw_parts_mut(data, len)));
    }
}

/// Libera una imagen (admite NULL).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_image_free(img: *mut IpodkitImage) {
    if !img.is_null() {
        drop(Box::from_raw(img));
    }
}

// ---------------------------------------------------------------- listas

/// Datos de una lista de reproducción. `name` y `tracks` valen mientras viva la colección.
#[repr(C)]
pub struct IpodkitPlaylist {
    pub id: u64,
    pub name: *const c_char,
    /// La lista principal (toda la biblioteca); no se puede modificar.
    pub is_master: bool,
    /// Lista inteligente; no se puede modificar.
    pub is_smart: bool,
    pub track_count: usize,
    /// `track_count` dbid de canciones, en orden.
    pub tracks: *const u64,
}

/// Colección de listas de reproducción (opaca).
pub struct IpodkitPlaylists {
    items: Vec<(PlaylistSummary, CString)>,
}

/// Todas las listas: la principal, las normales y las inteligentes.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_list_playlists(ipod: *const Ipod, out: *mut *mut IpodkitPlaylists) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        let items = handle(ipod, "ipod")?.playlists()?.into_iter().map(|p| {
            let n = cstring(&p.name);
            (p, n)
        });
        out.write(Box::into_raw(Box::new(IpodkitPlaylists { items: items.collect() })));
        Ok(())
    })
}

/// Número de listas de la colección (0 si es NULL).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlists_count(list: *const IpodkitPlaylists) -> usize {
    list.as_ref().map_or(0, |l| l.items.len())
}

/// Copia en `out` los datos de la lista `index`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlists_get(list: *const IpodkitPlaylists, index: usize, out: *mut IpodkitPlaylist) -> c_int {
    guard(|| {
        let l = handle(list, "list")?;
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        let (p, name) = l
            .items
            .get(index)
            .ok_or_else(|| Fail::Arg(format!("índice {index} fuera de la colección ({} listas)", l.items.len())))?;
        out.write(IpodkitPlaylist {
            id: p.id,
            name: name.as_ptr(),
            is_master: p.is_master,
            is_smart: p.is_smart,
            track_count: p.tracks.len(),
            tracks: if p.tracks.is_empty() { ptr::null() } else { p.tracks.as_ptr() },
        });
        Ok(())
    })
}

/// Libera una colección de listas. Admite NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlists_free(list: *mut IpodkitPlaylists) {
    if !list.is_null() {
        drop(Box::from_raw(list));
    }
}

/// Crea una lista vacía. `out_id` (puede ser NULL) recibe su id.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlist_create(ipod: *const Ipod, name: *const c_char, out_id: *mut u64) -> c_int {
    guard(|| {
        let id = handle(ipod, "ipod")?.create_playlist(text(name, "name")?, &LIBGPOD_RND)?;
        put(out_id, id);
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlist_rename(ipod: *const Ipod, id: u64, name: *const c_char) -> c_int {
    guard(|| {
        handle(ipod, "ipod")?.rename_playlist(id, text(name, "name")?, &LIBGPOD_RND)?;
        Ok(())
    })
}

/// Borra la lista (las canciones siguen en el iPod).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlist_delete(ipod: *const Ipod, id: u64) -> c_int {
    guard(|| {
        handle(ipod, "ipod")?.delete_playlist(id, &LIBGPOD_RND)?;
        Ok(())
    })
}

// ---------------------------------------------------------------- listas inteligentes

/// Reglas escritas como texto (sintaxis en `ipodkit::smarttext`).
unsafe fn smart_rules(
    ipod: &Ipod,
    rules: *const *const c_char,
    count: usize,
    match_any: bool,
    limit: *const c_char,
) -> R<crate::smart::SmartRules> {
    use crate::smart::{Limit, Match, Rule, SmartRules};
    if count > 0 && rules.is_null() {
        return Err(Fail::Arg("rules es NULL".into()));
    }
    let resolve = |q: &str| -> crate::Result<u64> { Ok(ipod.find_playlist(q)?.id) };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let t = text(*rules.add(i), "regla")?;
        out.push(Rule::parse(t, &resolve)?);
    }
    Ok(SmartRules {
        matching: if match_any { Match::Any } else { Match::All },
        rules: out,
        limit: opt_text(limit, "limit")?.map(Limit::parse).transpose()?,
    })
}

/// Crea una lista inteligente. `rules`: `count` reglas como texto (p. ej. "artista contiene
/// Uematsu", "estrellas >= 4", "anadida en-los-ultimos 30 dias"); `match_any`: basta con
/// una; `limit` (NULL = sin límite), p. ej. "25 canciones mas-escuchadas". `out_id` puede
/// ser NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_smart_create(
    ipod: *const Ipod,
    name: *const c_char,
    rules: *const *const c_char,
    count: usize,
    match_any: bool,
    limit: *const c_char,
    out_id: *mut u64,
) -> c_int {
    guard(|| {
        let ipod = handle(ipod, "ipod")?;
        let r = smart_rules(ipod, rules, count, match_any, limit)?;
        let id = ipod.create_smart_playlist(text(name, "name")?, &r, &LIBGPOD_RND)?;
        put(out_id, id);
        Ok(())
    })
}

/// Cambia las reglas de una lista inteligente (mismos argumentos que `ipodkit_smart_create`).
/// `out_count` (puede ser NULL) recibe cuántas canciones tiene ahora.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_smart_set_rules(
    ipod: *const Ipod,
    id: u64,
    rules: *const *const c_char,
    count: usize,
    match_any: bool,
    limit: *const c_char,
    out_count: *mut usize,
) -> c_int {
    guard(|| {
        let ipod = handle(ipod, "ipod")?;
        let r = smart_rules(ipod, rules, count, match_any, limit)?;
        put(out_count, ipod.set_smart_rules(id, &r, &LIBGPOD_RND)?);
        Ok(())
    })
}

/// Las reglas de una lista inteligente como texto (una por línea). Liberar con
/// `ipodkit_string_free`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_smart_describe(ipod: *const Ipod, id: u64, out: *mut *mut c_char) -> c_int {
    guard(|| {
        let ipod = handle(ipod, "ipod")?;
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        let names: std::collections::HashMap<u64, String> = ipod.playlists()?.into_iter().map(|p| (p.id, p.name)).collect();
        let s = ipod.smart_rules(id)?.describe(&|i| names.get(&i).cloned().unwrap_or_else(|| format!("{i:#x}")));
        out.write(cstring(&s).into_raw());
        Ok(())
    })
}

/// Vuelve a calcular las canciones de todas las listas inteligentes (después de añadir o
/// quitar canciones, o de escucharlas). `out_lists` (puede ser NULL) recibe cuántas había.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_smart_refresh(ipod: *const Ipod, out_lists: *mut usize) -> c_int {
    guard(|| {
        put(out_lists, handle(ipod, "ipod")?.refresh_smart_playlists(&LIBGPOD_RND)?.len());
        Ok(())
    })
}

unsafe fn ids<'a>(dbids: *const u64, count: usize) -> R<&'a [u64]> {
    if count == 0 {
        Ok(&[])
    } else if dbids.is_null() {
        Err(Fail::Arg("dbids es NULL".into()))
    } else {
        Ok(std::slice::from_raw_parts(dbids, count))
    }
}

/// Añade canciones al final de la lista (las que ya estaban se saltan). `out_added` (puede
/// ser NULL) recibe cuántas se han añadido.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlist_add_tracks(
    ipod: *const Ipod,
    id: u64,
    dbids: *const u64,
    count: usize,
    out_added: *mut usize,
) -> c_int {
    guard(|| {
        let n = handle(ipod, "ipod")?.add_to_playlist(id, ids(dbids, count)?, &LIBGPOD_RND)?;
        put(out_added, n);
        Ok(())
    })
}

/// Quita canciones de la lista. `out_removed` (puede ser NULL) recibe cuántas se han quitado.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlist_remove_tracks(
    ipod: *const Ipod,
    id: u64,
    dbids: *const u64,
    count: usize,
    out_removed: *mut usize,
) -> c_int {
    guard(|| {
        let n = handle(ipod, "ipod")?.remove_from_playlist(id, ids(dbids, count)?, &LIBGPOD_RND)?;
        put(out_removed, n);
        Ok(())
    })
}

// ---------------------------------------------------------------- revisar y reparar

pub const IPODKIT_PROBLEM_BAD_SIGNATURE: c_int = 1;
pub const IPODKIT_PROBLEM_ORPHAN_AUDIO: c_int = 2;
pub const IPODKIT_PROBLEM_MISSING_AUDIO: c_int = 3;
pub const IPODKIT_PROBLEM_UNUSED_ARTWORK: c_int = 4;
pub const IPODKIT_PROBLEM_BROKEN_ARTWORK: c_int = 5;
pub const IPODKIT_PROBLEM_PLAYLIST_DANGLING: c_int = 6;
pub const IPODKIT_PROBLEM_PLAYLIST_HIDDEN: c_int = 7;
pub const IPODKIT_PROBLEM_ALBUM_COUNT: c_int = 8;
pub const IPODKIT_PROBLEM_TRACK_MISMATCH: c_int = 9;
pub const IPODKIT_PROBLEM_BROKEN_REFERENCE: c_int = 10;
pub const IPODKIT_PROBLEM_SQLITE_CORRUPT: c_int = 11;

pub const IPODKIT_ORPHANS_KEEP: c_int = 0;
pub const IPODKIT_ORPHANS_DELETE: c_int = 1;
pub const IPODKIT_ORPHANS_ADOPT: c_int = 2;

/// Un problema de `ipodkit_check`. Los textos valen mientras viva la lista.
#[repr(C)]
pub struct IpodkitProblem {
    /// IPODKIT_PROBLEM_*.
    pub kind: c_int,
    pub description: *const c_char,
    /// Lo arregla `ipodkit_repair` sin opciones extra.
    pub fixable: bool,
    /// Lo arregla `ipodkit_repair` con la opción de huérfanos o de quitar canciones sin audio.
    pub fixable_with_option: bool,
    /// Canción afectada (0 si no aplica).
    pub dbid: u64,
    /// Archivo afectado (NULL si no aplica).
    pub path: *const c_char,
}

/// Lista de problemas (opaca).
pub struct IpodkitProblems {
    items: Vec<(crate::check::Problem, CString, Option<CString>)>,
}

fn problems(v: Vec<crate::check::Problem>) -> *mut IpodkitProblems {
    use crate::check::Problem as P;
    let items = v
        .into_iter()
        .map(|p| {
            let d = cstring(&p.describe());
            let path = match &p {
                P::OrphanAudio { path, .. } | P::MissingAudio { path, .. } => Some(cstring(&path.to_string_lossy())),
                _ => None,
            };
            (p, d, path)
        })
        .collect();
    Box::into_raw(Box::new(IpodkitProblems { items }))
}

/// Revisa la biblioteca (solo lee). `*out` recibe la lista de problemas (vacía si no hay).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_check(ipod: *const Ipod, out: *mut *mut IpodkitProblems) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        out.write(problems(handle(ipod, "ipod")?.check()?));
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn ipodkit_problems_count(list: *const IpodkitProblems) -> usize {
    list.as_ref().map_or(0, |l| l.items.len())
}

#[no_mangle]
pub unsafe extern "C" fn ipodkit_problems_get(list: *const IpodkitProblems, index: usize, out: *mut IpodkitProblem) -> c_int {
    use crate::check::{OrphanAction, Problem as P, RepairOptions};
    guard(|| {
        let l = handle(list, "list")?;
        if out.is_null() {
            return Err(Fail::Arg("out es NULL".into()));
        }
        let (p, d, path) = l
            .items
            .get(index)
            .ok_or_else(|| Fail::Arg(format!("índice {index} fuera de la lista ({} problemas)", l.items.len())))?;
        let kind = match p {
            P::BadSignature { .. } => IPODKIT_PROBLEM_BAD_SIGNATURE,
            P::OrphanAudio { .. } => IPODKIT_PROBLEM_ORPHAN_AUDIO,
            P::MissingAudio { .. } => IPODKIT_PROBLEM_MISSING_AUDIO,
            P::UnusedArtwork { .. } => IPODKIT_PROBLEM_UNUSED_ARTWORK,
            P::BrokenArtwork { .. } => IPODKIT_PROBLEM_BROKEN_ARTWORK,
            P::PlaylistDanglingTracks { .. } => IPODKIT_PROBLEM_PLAYLIST_DANGLING,
            P::PlaylistHidden { .. } => IPODKIT_PROBLEM_PLAYLIST_HIDDEN,
            P::AlbumCountWrong { .. } => IPODKIT_PROBLEM_ALBUM_COUNT,
            P::TrackMismatch { .. } => IPODKIT_PROBLEM_TRACK_MISMATCH,
            P::BrokenReference { .. } => IPODKIT_PROBLEM_BROKEN_REFERENCE,
            P::SqliteCorrupt { .. } => IPODKIT_PROBLEM_SQLITE_CORRUPT,
        };
        let dbid = match p {
            P::MissingAudio { dbid, .. } | P::BrokenArtwork { dbid, .. } | P::TrackMismatch { dbid, .. } => *dbid,
            _ => 0,
        };
        let fixable = p.fixable(&RepairOptions::default());
        out.write(IpodkitProblem {
            kind,
            description: d.as_ptr(),
            fixable,
            fixable_with_option: !fixable && p.fixable(&RepairOptions { orphans: OrphanAction::Delete, remove_missing: true }),
            dbid,
            path: path.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
        });
        Ok(())
    })
}

#[no_mangle]
pub unsafe extern "C" fn ipodkit_problems_free(list: *mut IpodkitProblems) {
    if !list.is_null() {
        drop(Box::from_raw(list));
    }
}

/// Repara lo que se pueda (en un lote: si algo falla, el iPod queda como estaba).
/// `orphans`: IPODKIT_ORPHANS_KEEP / _DELETE / _ADOPT. `remove_missing`: quitar canciones sin
/// audio. `fixed` (puede ser NULL) recibe cuántos problemas se han arreglado y `remaining`
/// (puede ser NULL) los que quedan.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_repair(
    ipod: *const Ipod,
    orphans: c_int,
    remove_missing: bool,
    fixed: *mut usize,
    remaining: *mut *mut IpodkitProblems,
) -> c_int {
    use crate::check::{OrphanAction, RepairOptions};
    guard(|| {
        let orphans = match orphans {
            IPODKIT_ORPHANS_KEEP => OrphanAction::Keep,
            IPODKIT_ORPHANS_DELETE => OrphanAction::Delete,
            IPODKIT_ORPHANS_ADOPT => OrphanAction::Adopt,
            v => return Err(Fail::Arg(format!("orphans = {v}: usa IPODKIT_ORPHANS_*"))),
        };
        let r = handle(ipod, "ipod")?.repair(&RepairOptions { orphans, remove_missing }, &LIBGPOD_RND)?;
        put(fixed, r.fixed.len());
        if !remaining.is_null() {
            remaining.write(problems(r.remaining));
        }
        Ok(())
    })
}

// ---------------------------------------------------------------- unidad

/// Expulsa la unidad de `root` (p. ej. "F:\\") y espera hasta `timeout_ms` a que desaparezca.
/// Falla si algún programa tiene archivos abiertos en ella. Solo en Windows.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_eject(root: *const c_char, timeout_ms: u32) -> c_int {
    guard(|| {
        crate::volume::eject(Path::new(text(root, "root")?), Duration::from_millis(timeout_ms.into()))?;
        Ok(())
    })
}

/// Vuelve a montar una unidad expulsada sin desconectarla y espera hasta `timeout_ms` a que
/// aparezca `iPod_Control`. Solo en Windows.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_mount(root: *const c_char, timeout_ms: u32) -> c_int {
    guard(|| {
        crate::volume::mount(Path::new(text(root, "root")?), Duration::from_millis(timeout_ms.into()))?;
        Ok(())
    })
}
