//! C API of ipodkit. The documentation for users is in `include/ipodkit.h`.
//!
//! Conventions:
//! - Strings are NUL-terminated UTF-8.
//! - Functions return an `IPODKIT_*` code (0 = success). The message of the thread's last
//!   error is read with `ipodkit_last_error()`.
//! - Whatever the library returns is released with its `*_free` function. Strings inside a
//!   list stay valid until the list is freed.
//! - No Rust panic crosses the boundary: it becomes `IPODKIT_ERR_INTERNAL`.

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

/// Value for the numbers of `ipodkit_track_edit` that means "keep unchanged".
pub const IPODKIT_KEEP: i32 = -1;
/// Media kinds (`media_kind`).
pub const IPODKIT_MEDIA_MUSIC: i32 = 1;
pub const IPODKIT_MEDIA_PODCAST: i32 = 4;
pub const IPODKIT_MEDIA_AUDIOBOOK: i32 = 8;

fn media_kind(v: i32) -> R<Option<crate::audio::MediaKind>> {
    match v {
        IPODKIT_KEEP => Ok(None),
        v => crate::audio::MediaKind::from_code(v.max(0) as u32)
            .filter(|_| v > 0)
            .map(Some)
            .ok_or_else(|| Fail::Arg(format!("media_kind = {v}: use IPODKIT_MEDIA_* or IPODKIT_KEEP"))),
    }
}

// ---------------------------------------------------------------- errors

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

/// Runs `f` without letting panics escape and turns the result into a code.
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
            set_error(&format!("ipodkit internal error: {m}"));
            IPODKIT_ERR_INTERNAL
        }
    }
}

unsafe fn text<'a>(p: *const c_char, what: &str) -> R<&'a str> {
    if p.is_null() {
        return Err(Fail::Arg(format!("{what} is NULL")));
    }
    CStr::from_ptr(p).to_str().map_err(|_| Fail::Arg(format!("{what} is not valid UTF-8")))
}

unsafe fn opt_text<'a>(p: *const c_char, what: &str) -> R<Option<&'a str>> {
    if p.is_null() {
        Ok(None)
    } else {
        text(p, what).map(Some)
    }
}

unsafe fn handle<'a, T>(p: *const T, what: &str) -> R<&'a T> {
    p.as_ref().ok_or_else(|| Fail::Arg(format!("{what} is NULL")))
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

/// Message of the last error on this thread ("" if the last call succeeded). Valid until the
/// next ipodkit call on the same thread; do not free it.
#[no_mangle]
pub extern "C" fn ipodkit_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Library version ("0.1.0"). Do not free it.
#[no_mangle]
pub extern "C" fn ipodkit_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

/// Frees a string returned by ipodkit.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_string_free(s: *mut c_char) {
    if !s.is_null() {
        drop(CString::from_raw(s));
    }
}

// ---------------------------------------------------------------- iPod

/// Opens the iPod mounted at `root` (the folder that contains `iPod_Control`, e.g. "F:\\").
#[no_mangle]
pub unsafe extern "C" fn ipodkit_open(root: *const c_char, out: *mut *mut Ipod) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
        }
        let ipod = Ipod::open(text(root, "root")?)?;
        out.write(Box::into_raw(Box::new(ipod)));
        Ok(())
    })
}

/// Closes an iPod opened with `ipodkit_open`. NULL is allowed.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_close(ipod: *mut Ipod) {
    if !ipod.is_null() {
        drop(Box::from_raw(ipod));
    }
}

/// Model (e.g. "iPod nano (6th generation)") and serial number (may be NULL). Free with
/// `ipodkit_string_free`. Either output pointer may be NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_device_info(ipod: *const Ipod, model: *mut *mut c_char, serial: *mut *mut c_char) -> c_int {
    guard(|| {
        let s = handle(ipod, "ipod")?.sysinfo()?;
        put(model, cstring(s.model_name()).into_raw());
        put(serial, s.serial_number.as_deref().map_or(ptr::null_mut(), |v| cstring(v).into_raw()));
        Ok(())
    })
}

/// Checks the signatures (Locations.itdb.cbk and iTunesCDB). Each output may be NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_verify(ipod: *const Ipod, cbk_ok: *mut bool, itunesdb_ok: *mut bool) -> c_int {
    guard(|| {
        let v = handle(ipod, "ipod")?.verify_hashab()?;
        put(cbk_ok, v.cbk_ok);
        put(itunesdb_ok, v.itunesdb_ok);
        Ok(())
    })
}

// ---------------------------------------------------------------- batches

/// Begins a batch: copies the database to a temporary folder so many operations can be made
/// and written to the iPod at once. See `ipodkit_batch_ipod`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_batch_begin(ipod: *const Ipod, out: *mut *mut Batch) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
        }
        let b = handle(ipod, "ipod")?.batch()?;
        out.write(Box::into_raw(Box::new(b)));
        Ok(())
    })
}

/// The batch's working iPod, used with the regular functions. Valid until the batch is closed;
/// do not close it with `ipodkit_close`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_batch_ipod(batch: *const Batch) -> *const Ipod {
    batch.as_ref().map_or(ptr::null(), |b| &**b as *const Ipod)
}

/// Writes the batch's changes to the iPod and closes the batch (even if it fails).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_batch_commit(batch: *mut Batch) -> c_int {
    guard(|| {
        if batch.is_null() {
            return Err(Fail::Arg("batch is NULL".into()));
        }
        Box::from_raw(batch).commit()?;
        Ok(())
    })
}

/// Discards the batch (the iPod is left as it was and the copied audio is deleted) and closes
/// it. NULL is allowed.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_batch_abort(batch: *mut Batch) -> c_int {
    guard(|| {
        if !batch.is_null() {
            Box::from_raw(batch).abort()?;
        }
        Ok(())
    })
}

// ---------------------------------------------------------------- tracks

/// A track's metadata. Strings are NULL if the field is empty and stay valid while the list
/// they come from lives.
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
    /// "MP3" or "M4A".
    pub filetype: *const c_char,
    /// Path on the iPod, e.g. ":iPod_Control:Music:F01:ABCD.mp3".
    pub ipod_path: *const c_char,
    /// Full path of the file on this computer, e.g. "F:\\iPod_Control\\Music\\F01\\ABCD.mp3".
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
    /// Play count (as recorded on the iPod, Dynamic.itdb).
    pub play_count: u32,
    /// 0-100 (20 per star).
    pub rating: u32,
    /// Dates in Unix seconds (UTC); 0 if none.
    pub time_added: i64,
    pub last_played: i64,
    /// Artwork image id (0 = no artwork). See `ipodkit_track_artwork`.
    pub artwork_id: u32,
    pub skip_count: u32,
    /// Plays and skips made on the iPod since the last `ipodkit_mark_stats_synced`.
    pub new_plays: u32,
    pub new_skips: u32,
    pub last_skipped: i64,
    /// IPODKIT_MEDIA_MUSIC, _PODCAST or _AUDIOBOOK (other values: video, etc.).
    pub media_kind: u32,
}

struct OwnedTrack {
    t: Track,
    st: crate::stats::TrackStats,
    s: [Option<CString>; 10],
}

/// List of tracks (opaque).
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

/// All tracks on the iPod, in database order.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_list_tracks(ipod: *const Ipod, out: *mut *mut IpodkitTracks) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
        }
        let ipod = handle(ipod, "ipod")?;
        out.write(Box::into_raw(owned_tracks(ipod, ipod.database()?.tracks)?));
        Ok(())
    })
}

/// Tracks whose id is `query` or whose title contains `query` (case-insensitive).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_find_tracks(ipod: *const Ipod, query: *const c_char, out: *mut *mut IpodkitTracks) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
        }
        let ipod = handle(ipod, "ipod")?;
        let found = ipod.find_tracks(text(query, "query")?)?;
        out.write(Box::into_raw(owned_tracks(ipod, found)?));
        Ok(())
    })
}

/// Number of tracks in the list (0 if NULL).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_tracks_count(list: *const IpodkitTracks) -> usize {
    list.as_ref().map_or(0, |l| l.items.len())
}

/// Copies the metadata of track `index` of the list into `out`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_tracks_get(list: *const IpodkitTracks, index: usize, out: *mut IpodkitTrack) -> c_int {
    guard(|| {
        let l = handle(list, "list")?;
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
        }
        let o = l
            .items
            .get(index)
            .ok_or_else(|| Fail::Arg(format!("index {index} out of range ({} tracks)", l.items.len())))?;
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

/// Frees a track list. NULL is allowed.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_tracks_free(list: *mut IpodkitTracks) {
    if !list.is_null() {
        drop(Box::from_raw(list));
    }
}

/// Result of `ipodkit_add_track`.
#[repr(C)]
pub struct IpodkitAdded {
    pub id: u32,
    pub dbid: u64,
    /// Artwork image id (0 if none).
    pub artwork_id: u32,
    /// The artwork was already on the iPod and has been reused.
    pub artwork_reused: bool,
}

/// Copies an MP3, AAC or Apple Lossless file (.m4a/.m4b) to the iPod and adds it to the
/// library using its tags. `title` and `artwork_path` (JPEG/PNG) are optional (NULL) and
/// replace the file's title and artwork. `out` may be NULL.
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

/// Like `ipodkit_add_track`, with an explicit media kind (IPODKIT_MEDIA_*); with
/// IPODKIT_KEEP it is inferred from the file (.m4b = audiobook; otherwise music).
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

/// Changes for `ipodkit_edit_track`. Initialise with `ipodkit_track_edit_init`.
/// Strings: NULL = keep, "" = clear. Numbers: IPODKIT_KEEP (-1) = keep.
/// `artwork_path`: NULL = keep, "" = remove the artwork, path = new artwork (JPEG/PNG).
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
    /// IPODKIT_MEDIA_* or IPODKIT_KEEP.
    pub media_kind: i32,
}

/// Resets `edit` to "no changes" (strings to NULL, numbers to IPODKIT_KEEP).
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
            v => Err(Fail::Arg(format!("{what} = {v}: use a value >= 0 or IPODKIT_KEEP"))),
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

/// Changes the metadata of track `dbid`. Anything not set is kept.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_edit_track(ipod: *const Ipod, dbid: u64, edit: *const IpodkitTrackEdit) -> c_int {
    guard(|| {
        let ipod = handle(ipod, "ipod")?;
        let e = to_edit(handle(edit, "edit")?)?;
        ipod.edit_track(dbid, &e, &LIBGPOD_RND)?;
        Ok(())
    })
}

/// Removes track `dbid` from the iPod (database, playlists and file).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_remove_track(ipod: *const Ipod, dbid: u64) -> c_int {
    guard(|| {
        handle(ipod, "ipod")?.remove_track(dbid, &LIBGPOD_RND)?;
        Ok(())
    })
}

// ---------------------------------------------------------------- ratings and play counts

/// Sets the rating: 0 (unrated), 20, 40, 60, 80 or 100 (five stars).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_set_rating(ipod: *const Ipod, dbid: u64, rating: u32) -> c_int {
    guard(|| {
        let r = u8::try_from(rating).map_err(|_| Fail::Arg(format!("rating {rating} outside 0-100")))?;
        handle(ipod, "ipod")?.set_rating(dbid, r, &LIBGPOD_RND)?;
        Ok(())
    })
}

/// Sets the play and skip counts (e.g. 0 to reset them); they become the baseline, with
/// `new_plays` and `new_skips` at 0.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_set_play_counts(ipod: *const Ipod, dbid: u64, plays: u32, skips: u32) -> c_int {
    guard(|| {
        handle(ipod, "ipod")?.set_play_counts(dbid, plays, skips, &LIBGPOD_RND)?;
        Ok(())
    })
}

/// Marks the new plays and skips of every track as collected (as iTunes does when syncing).
/// `out_count` (may be NULL) receives how many tracks had any.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_mark_stats_synced(ipod: *const Ipod, out_count: *mut usize) -> c_int {
    guard(|| {
        let n = handle(ipod, "ipod")?.mark_stats_synced()?;
        put(out_count, n);
        Ok(())
    })
}

// ---------------------------------------------------------------- artwork

/// A track's artwork (opaque).
pub struct IpodkitImage {
    cover: crate::artwork::Cover,
}

/// Artwork of track `dbid`. If it has none, returns IPODKIT_OK and sets `*out` to NULL.
/// The smallest size at least `min_size` pixels wide is chosen (0 = the largest).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_track_artwork(ipod: *const Ipod, dbid: u64, min_size: u32, out: *mut *mut IpodkitImage) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
        }
        out.write(ptr::null_mut());
        if let Some(cover) = handle(ipod, "ipod")?.track_artwork(dbid, min_size)? {
            out.write(Box::into_raw(Box::new(IpodkitImage { cover })));
        }
        Ok(())
    })
}

/// Image size. The outputs may be NULL.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_image_size(img: *const IpodkitImage, width: *mut u32, height: *mut u32) {
    if let Some(i) = img.as_ref() {
        put(width, i.cover.width);
        put(height, i.cover.height);
    }
}

/// RGB pixels (3 bytes per pixel, row by row, no padding). Valid while the image lives.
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

/// Encodes the image as PNG. Free `*data` with `ipodkit_bytes_free(*data, *len)`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_image_png(img: *const IpodkitImage, data: *mut *mut u8, len: *mut usize) -> c_int {
    guard(|| {
        if data.is_null() || len.is_null() {
            return Err(Fail::Arg("data or len is NULL".into()));
        }
        let png = handle(img, "img")?.cover.to_png()?.into_boxed_slice();
        len.write(png.len());
        data.write(Box::into_raw(png).cast());
        Ok(())
    })
}

/// Frees bytes returned by ipodkit (NULL is allowed).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_bytes_free(data: *mut u8, len: usize) {
    if !data.is_null() {
        drop(Box::from_raw(ptr::slice_from_raw_parts_mut(data, len)));
    }
}

/// Frees an image (NULL is allowed).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_image_free(img: *mut IpodkitImage) {
    if !img.is_null() {
        drop(Box::from_raw(img));
    }
}

// ---------------------------------------------------------------- playlists

/// A playlist's data. `name` and `tracks` stay valid while the collection lives.
#[repr(C)]
pub struct IpodkitPlaylist {
    pub id: u64,
    pub name: *const c_char,
    /// The master playlist (the whole library); cannot be modified.
    pub is_master: bool,
    /// Smart playlist; cannot be modified.
    pub is_smart: bool,
    pub track_count: usize,
    /// `track_count` track dbids, in order.
    pub tracks: *const u64,
}

/// Collection of playlists (opaque).
pub struct IpodkitPlaylists {
    items: Vec<(PlaylistSummary, CString)>,
}

/// All playlists: the master one, regular ones and smart ones.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_list_playlists(ipod: *const Ipod, out: *mut *mut IpodkitPlaylists) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
        }
        let items = handle(ipod, "ipod")?.playlists()?.into_iter().map(|p| {
            let n = cstring(&p.name);
            (p, n)
        });
        out.write(Box::into_raw(Box::new(IpodkitPlaylists { items: items.collect() })));
        Ok(())
    })
}

/// Number of playlists in the collection (0 if NULL).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlists_count(list: *const IpodkitPlaylists) -> usize {
    list.as_ref().map_or(0, |l| l.items.len())
}

/// Copies the data of playlist `index` into `out`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlists_get(list: *const IpodkitPlaylists, index: usize, out: *mut IpodkitPlaylist) -> c_int {
    guard(|| {
        let l = handle(list, "list")?;
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
        }
        let (p, name) = l
            .items
            .get(index)
            .ok_or_else(|| Fail::Arg(format!("index {index} out of range ({} playlists)", l.items.len())))?;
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

/// Frees a playlist collection. NULL is allowed.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlists_free(list: *mut IpodkitPlaylists) {
    if !list.is_null() {
        drop(Box::from_raw(list));
    }
}

/// Creates an empty playlist. `out_id` (may be NULL) receives its id.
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

/// Deletes the playlist (its tracks stay on the iPod).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_playlist_delete(ipod: *const Ipod, id: u64) -> c_int {
    guard(|| {
        handle(ipod, "ipod")?.delete_playlist(id, &LIBGPOD_RND)?;
        Ok(())
    })
}

// ---------------------------------------------------------------- smart playlists

/// Rules written as text (syntax in `ipodkit::smarttext`).
unsafe fn smart_rules(
    ipod: &Ipod,
    rules: *const *const c_char,
    count: usize,
    match_any: bool,
    limit: *const c_char,
) -> R<crate::smart::SmartRules> {
    use crate::smart::{Limit, Match, Rule, SmartRules};
    if count > 0 && rules.is_null() {
        return Err(Fail::Arg("rules is NULL".into()));
    }
    let resolve = |q: &str| -> crate::Result<u64> { Ok(ipod.find_playlist(q)?.id) };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let t = text(*rules.add(i), "rule")?;
        out.push(Rule::parse(t, &resolve)?);
    }
    Ok(SmartRules {
        matching: if match_any { Match::Any } else { Match::All },
        rules: out,
        limit: opt_text(limit, "limit")?.map(Limit::parse).transpose()?,
    })
}

/// Creates a smart playlist. `rules`: `count` rules as text (e.g. "artist contains Uematsu",
/// "stars >= 4", "added in-the-last 30 days"); `match_any`: one matching rule is enough;
/// `limit` (NULL = no limit), e.g. "25 songs most-played". `out_id` may be NULL.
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

/// Changes a smart playlist's rules (same arguments as `ipodkit_smart_create`).
/// `out_count` (may be NULL) receives how many tracks it now has.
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

/// A smart playlist's rules as text (one per line). Free with `ipodkit_string_free`.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_smart_describe(ipod: *const Ipod, id: u64, out: *mut *mut c_char) -> c_int {
    guard(|| {
        let ipod = handle(ipod, "ipod")?;
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
        }
        let names: std::collections::HashMap<u64, String> = ipod.playlists()?.into_iter().map(|p| (p.id, p.name)).collect();
        let s = ipod.smart_rules(id)?.describe(&|i| names.get(&i).cloned().unwrap_or_else(|| format!("{i:#x}")));
        out.write(cstring(&s).into_raw());
        Ok(())
    })
}

/// Recomputes the tracks of every smart playlist (after adding or removing tracks, or
/// playing them). `out_lists` (may be NULL) receives how many smart playlists there were.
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
        Err(Fail::Arg("dbids is NULL".into()))
    } else {
        Ok(std::slice::from_raw_parts(dbids, count))
    }
}

/// Appends tracks to the playlist (tracks already in it are skipped). `out_added` (may be
/// NULL) receives how many were added.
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

/// Removes tracks from the playlist. `out_removed` (may be NULL) receives how many were removed.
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

// ---------------------------------------------------------------- check and repair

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

/// A problem found by `ipodkit_check`. Strings stay valid while the list lives.
#[repr(C)]
pub struct IpodkitProblem {
    /// IPODKIT_PROBLEM_*.
    pub kind: c_int,
    pub description: *const c_char,
    /// `ipodkit_repair` fixes it without extra options.
    pub fixable: bool,
    /// `ipodkit_repair` fixes it with the orphans option or by removing tracks without audio.
    pub fixable_with_option: bool,
    /// Affected track (0 if not applicable).
    pub dbid: u64,
    /// Affected file (NULL if not applicable).
    pub path: *const c_char,
}

/// List of problems (opaque).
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

/// Checks the library (read-only). `*out` receives the list of problems (empty if none).
#[no_mangle]
pub unsafe extern "C" fn ipodkit_check(ipod: *const Ipod, out: *mut *mut IpodkitProblems) -> c_int {
    guard(|| {
        if out.is_null() {
            return Err(Fail::Arg("out is NULL".into()));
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
            return Err(Fail::Arg("out is NULL".into()));
        }
        let (p, d, path) = l
            .items
            .get(index)
            .ok_or_else(|| Fail::Arg(format!("index {index} out of range ({} problems)", l.items.len())))?;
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

/// Repairs whatever it can (in a batch: if something fails, the iPod is left as it was).
/// `orphans`: IPODKIT_ORPHANS_KEEP / _DELETE / _ADOPT. `remove_missing`: remove tracks without
/// audio. `fixed` (may be NULL) receives how many problems were fixed and `remaining` (may be
/// NULL) the ones left.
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
            v => return Err(Fail::Arg(format!("orphans = {v}: use IPODKIT_ORPHANS_*"))),
        };
        let r = handle(ipod, "ipod")?.repair(&RepairOptions { orphans, remove_missing }, &LIBGPOD_RND)?;
        put(fixed, r.fixed.len());
        if !remaining.is_null() {
            remaining.write(problems(r.remaining));
        }
        Ok(())
    })
}

// ---------------------------------------------------------------- drive

/// Ejects the drive of `root` (e.g. "F:\\") and waits up to `timeout_ms` for it to disappear.
/// Fails if any program has files open on it. Windows only.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_eject(root: *const c_char, timeout_ms: u32) -> c_int {
    guard(|| {
        crate::volume::eject(Path::new(text(root, "root")?), Duration::from_millis(timeout_ms.into()))?;
        Ok(())
    })
}

/// Remounts an ejected drive without unplugging it and waits up to `timeout_ms` for
/// `iPod_Control` to appear. Windows only.
#[no_mangle]
pub unsafe extern "C" fn ipodkit_mount(root: *const c_char, timeout_ms: u32) -> c_int {
    guard(|| {
        crate::volume::mount(Path::new(text(root, "root")?), Duration::from_millis(timeout_ms.into()))?;
        Ok(())
    })
}
