/*
 * ipodkit: manage the music on an iPod (nano 6G and similar) without iTunes.
 *
 * Conventions
 * - All strings are NUL-terminated UTF-8 (paths too).
 * - Functions that can fail return an IPODKIT_* code (0 = IPODKIT_OK).
 *   ipodkit_last_error() returns the message of the thread's last error.
 * - Everything the library creates is released with its *_free function / ipodkit_close.
 *   Strings inside a list (ipodkit_track, ipodkit_playlist) stay valid while the list lives.
 * - Tracks are identified by their dbid (64 bits). The id (32 bits) is the number the tools
 *   show and may change when the database is rewritten.
 * - Every function that writes leaves the database signed and consistent. Eject the iPod
 *   (ipodkit_eject or from the OS) before unplugging it.
 * - An ipodkit_ipod must not be used from two threads at the same time.
 *
 * Linking (Windows/MSVC)
 * - Dynamic: ipodkit.dll + ipodkit.dll.lib.
 * - Static: ipodkit.lib, defining IPODKIT_STATIC and adding
 *   bcrypt.lib advapi32.lib kernel32.lib ntdll.lib userenv.lib ws2_32.lib dbghelp.lib
 *   synchronization.lib (list from `cargo rustc --lib --crate-type staticlib -- --print native-static-libs`).
 */
#ifndef IPODKIT_H
#define IPODKIT_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32) && !defined(IPODKIT_STATIC)
#define IPODKIT_API __declspec(dllimport)
#else
#define IPODKIT_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* ------------------------------------------------------------------ errors */

#define IPODKIT_OK 0
#define IPODKIT_ERR_ARGUMENT 1  /* NULL pointer, non-UTF-8 string, invalid index or number */
#define IPODKIT_ERR_IO 2        /* read or write error */
#define IPODKIT_ERR_FORMAT 3    /* invalid or unsupported data */
#define IPODKIT_ERR_NOT_FOUND 4 /* does not exist (iPod, track, playlist...) */
#define IPODKIT_ERR_DATABASE 5  /* SQLite or plist error */
#define IPODKIT_ERR_DEVICE 6    /* the drive could not be ejected or mounted */
#define IPODKIT_ERR_INTERNAL 7  /* internal library failure */

/* Message of the last error on this thread ("" if the last call succeeded).
 * Valid until the next ipodkit call on the same thread. Do not free it. */
IPODKIT_API const char *ipodkit_last_error(void);

/* Library version, e.g. "0.1.0". Do not free it. */
IPODKIT_API const char *ipodkit_version(void);

/* Frees a string returned by ipodkit (NULL is allowed). */
IPODKIT_API void ipodkit_string_free(char *s);

/* ------------------------------------------------------------------ iPod */

typedef struct ipodkit_ipod ipodkit_ipod;

/* Opens the iPod mounted at root: the folder that contains iPod_Control, e.g. "F:\\". */
IPODKIT_API int ipodkit_open(const char *root, ipodkit_ipod **out);

/* Closes the iPod (NULL is allowed). Does not eject the drive. */
IPODKIT_API void ipodkit_close(ipodkit_ipod *ipod);

/* Model and serial number (the serial may come back NULL). Free with ipodkit_string_free.
 * Either output pointer may be NULL. */
IPODKIT_API int ipodkit_device_info(const ipodkit_ipod *ipod, char **model, char **serial);

/* Checks the database signatures (Locations.itdb.cbk and iTunesCDB). */
IPODKIT_API int ipodkit_verify(const ipodkit_ipod *ipod, bool *cbk_ok, bool *itunesdb_ok);

/* ------------------------------------------------------------------ batches */

/* A batch groups many operations and writes the database to the iPod only once, at the end.
 * It is much faster for adding or changing many tracks, and if it is aborted (or something
 * fails before the commit) the iPod is left as it was.
 *
 *   ipodkit_batch *b;
 *   ipodkit_batch_begin(ipod, &b);
 *   const ipodkit_ipod *w = ipodkit_batch_ipod(b);
 *   ipodkit_add_track(w, ...);  ipodkit_edit_track(w, ...);  ...
 *   ipodkit_batch_commit(b);    // or ipodkit_batch_abort(b)
 *
 * Audio for new tracks is copied to the iPod right away; audio for removed tracks is deleted
 * on commit. While the batch is open, do not write through the original iPod. Both commit
 * and abort close the batch. */
typedef struct ipodkit_batch ipodkit_batch;

IPODKIT_API int ipodkit_batch_begin(const ipodkit_ipod *ipod, ipodkit_batch **out);
/* The batch's working iPod; valid until the batch is closed. Do not close it with ipodkit_close. */
IPODKIT_API const ipodkit_ipod *ipodkit_batch_ipod(const ipodkit_batch *batch);
IPODKIT_API int ipodkit_batch_commit(ipodkit_batch *batch);
IPODKIT_API int ipodkit_batch_abort(ipodkit_batch *batch);

/* ------------------------------------------------------------------ tracks */

typedef struct ipodkit_track {
    uint32_t id;
    uint64_t dbid;
    /* NULL if the field is empty */
    const char *title;
    const char *artist;
    const char *album;
    const char *album_artist;
    const char *genre;
    const char *composer;
    const char *comment;
    const char *filetype;  /* "MP3" or "M4A" */
    const char *ipod_path; /* ":iPod_Control:Music:F01:ABCD.mp3" */
    const char *file_path; /* "F:\\iPod_Control\\Music\\F01\\ABCD.mp3" */
    uint32_t year;
    uint32_t track_number;
    uint32_t track_count;
    uint32_t disc_number;
    uint32_t disc_count;
    uint32_t length_ms;
    uint32_t bitrate_kbps;
    uint32_t sample_rate;
    uint32_t size_bytes;
    uint32_t play_count; /* as recorded on the iPod */
    uint32_t rating;     /* 0-100, 20 per star */
    int64_t time_added;  /* Unix seconds (UTC); 0 if unknown */
    int64_t last_played; /* Unix seconds (UTC); 0 if never */
    uint32_t artwork_id; /* 0 = no artwork */
    uint32_t skip_count;
    uint32_t new_plays;   /* plays on the iPod since ipodkit_mark_stats_synced */
    uint32_t new_skips;   /* skips on the iPod since ipodkit_mark_stats_synced */
    int64_t last_skipped; /* Unix seconds (UTC); 0 if never */
    uint32_t media_kind;  /* IPODKIT_MEDIA_* (other values: video, etc.) */
} ipodkit_track;

typedef struct ipodkit_tracks ipodkit_tracks;

/* All tracks on the iPod. */
IPODKIT_API int ipodkit_list_tracks(const ipodkit_ipod *ipod, ipodkit_tracks **out);

/* Tracks whose id is query or whose title contains query (case-insensitive). */
IPODKIT_API int ipodkit_find_tracks(const ipodkit_ipod *ipod, const char *query, ipodkit_tracks **out);

IPODKIT_API size_t ipodkit_tracks_count(const ipodkit_tracks *list);
IPODKIT_API int ipodkit_tracks_get(const ipodkit_tracks *list, size_t index, ipodkit_track *out);
IPODKIT_API void ipodkit_tracks_free(ipodkit_tracks *list);

typedef struct ipodkit_added {
    uint32_t id;
    uint64_t dbid;
    uint32_t artwork_id; /* 0 if the track has no artwork */
    bool artwork_reused; /* the artwork was already on the iPod */
} ipodkit_added;

#define IPODKIT_KEEP (-1)

/* Media kinds (media_kind). */
#define IPODKIT_MEDIA_MUSIC 1
#define IPODKIT_MEDIA_PODCAST 4   /* Podcasts menu; grouped by album (= show) */
#define IPODKIT_MEDIA_AUDIOBOOK 8 /* Audiobooks menu */

/* Copies an MP3, AAC or Apple Lossless file (.m4a/.m4b) to the iPod and adds it using its
 * tags. title and artwork_path (JPEG/PNG) are optional (NULL); they replace the file's title
 * and artwork. out may be NULL. */
IPODKIT_API int ipodkit_add_track(const ipodkit_ipod *ipod, const char *audio_path, const char *title,
                                  const char *artwork_path, ipodkit_added *out);
/* Same, with an explicit media kind (IPODKIT_MEDIA_*); with IPODKIT_KEEP it is inferred from
 * the file (.m4b = audiobook; otherwise music). */
IPODKIT_API int ipodkit_add_track_as(const ipodkit_ipod *ipod, const char *audio_path, const char *title,
                                     const char *artwork_path, int32_t media_kind, ipodkit_added *out);

/* Changes for ipodkit_edit_track; initialise with ipodkit_track_edit_init.
 * Strings: NULL = keep, "" = clear (the title cannot be cleared).
 * Numbers: IPODKIT_KEEP = keep.
 * artwork_path: NULL = keep, "" = remove the artwork, path = new artwork (JPEG/PNG). */
typedef struct ipodkit_track_edit {
    const char *title;
    const char *artist;
    const char *album;
    const char *album_artist;
    const char *genre;
    const char *composer;
    const char *comment;
    int32_t year;
    int32_t track_number;
    int32_t track_count;
    int32_t disc_number;
    int32_t disc_count;
    const char *artwork_path;
    int32_t media_kind; /* IPODKIT_MEDIA_* or IPODKIT_KEEP */
} ipodkit_track_edit;

IPODKIT_API void ipodkit_track_edit_init(ipodkit_track_edit *edit);

/* Changes a track's metadata; anything not set is kept (file, play counts, rating,
 * playlists). Albums, artists or artwork left unused are deleted. */
IPODKIT_API int ipodkit_edit_track(const ipodkit_ipod *ipod, uint64_t dbid, const ipodkit_track_edit *edit);

/* Removes the track from the iPod: database, playlists and audio file. */
IPODKIT_API int ipodkit_remove_track(const ipodkit_ipod *ipod, uint64_t dbid);

/* ------------------------------------------------------------------ ratings and play counts */

/* Rating: 0 (unrated), 20, 40, 60, 80 or 100 (five stars). */
IPODKIT_API int ipodkit_set_rating(const ipodkit_ipod *ipod, uint64_t dbid, uint32_t rating);
/* Sets the play and skip counts (e.g. the PC's, or 0 to reset them); new_plays and
 * new_skips become 0. */
IPODKIT_API int ipodkit_set_play_counts(const ipodkit_ipod *ipod, uint64_t dbid, uint32_t plays, uint32_t skips);
/* Marks the new plays and skips (new_plays/new_skips) of every track as collected, like
 * iTunes does when syncing. out_count may be NULL. */
IPODKIT_API int ipodkit_mark_stats_synced(const ipodkit_ipod *ipod, size_t *out_count);

/* ------------------------------------------------------------------ artwork */

typedef struct ipodkit_image ipodkit_image;

/* A track's artwork. If it has none, returns IPODKIT_OK with *out = NULL.
 * The iPod stores several sizes: the smallest one at least min_size pixels wide is chosen
 * (0 = the largest; 240x240 on the nano 6G). */
IPODKIT_API int ipodkit_track_artwork(const ipodkit_ipod *ipod, uint64_t dbid, uint32_t min_size, ipodkit_image **out);
IPODKIT_API void ipodkit_image_size(const ipodkit_image *img, uint32_t *width, uint32_t *height);
/* RGB pixels, 3 bytes per pixel, row by row with no padding. Valid while the image lives. */
IPODKIT_API const uint8_t *ipodkit_image_rgb(const ipodkit_image *img, size_t *len);
/* The image as PNG; free with ipodkit_bytes_free(*data, *len). */
IPODKIT_API int ipodkit_image_png(const ipodkit_image *img, uint8_t **data, size_t *len);
IPODKIT_API void ipodkit_image_free(ipodkit_image *img);
IPODKIT_API void ipodkit_bytes_free(uint8_t *data, size_t len);

/* ------------------------------------------------------------------ playlists */

typedef struct ipodkit_playlist {
    uint64_t id;
    const char *name;
    bool is_master; /* the master playlist (the whole library): cannot be modified */
    bool is_smart;  /* smart playlist: its rules decide its tracks */
    size_t track_count;
    const uint64_t *tracks; /* track_count dbids, in order (NULL if empty) */
} ipodkit_playlist;

typedef struct ipodkit_playlists ipodkit_playlists;

IPODKIT_API int ipodkit_list_playlists(const ipodkit_ipod *ipod, ipodkit_playlists **out);
IPODKIT_API size_t ipodkit_playlists_count(const ipodkit_playlists *list);
IPODKIT_API int ipodkit_playlists_get(const ipodkit_playlists *list, size_t index, ipodkit_playlist *out);
IPODKIT_API void ipodkit_playlists_free(ipodkit_playlists *list);

/* Creates an empty playlist; out_id (may be NULL) receives its id. */
IPODKIT_API int ipodkit_playlist_create(const ipodkit_ipod *ipod, const char *name, uint64_t *out_id);
IPODKIT_API int ipodkit_playlist_rename(const ipodkit_ipod *ipod, uint64_t id, const char *name);
/* Deletes the playlist; its tracks stay on the iPod. */
IPODKIT_API int ipodkit_playlist_delete(const ipodkit_ipod *ipod, uint64_t id);
/* Appends tracks (tracks already in the playlist are skipped). */
IPODKIT_API int ipodkit_playlist_add_tracks(const ipodkit_ipod *ipod, uint64_t id, const uint64_t *dbids,
                                            size_t count, size_t *out_added);
IPODKIT_API int ipodkit_playlist_remove_tracks(const ipodkit_ipod *ipod, uint64_t id, const uint64_t *dbids,
                                               size_t count, size_t *out_removed);

/* ------------------------------------------------------------------ smart playlists
 * Rules are written as text ("<field> <operator> <value>", keywords are case-insensitive):
 *   text:    title album artist album-artist genre composer comment file-kind
 *            is | is-not | contains | does-not-contain | starts-with |
 *            does-not-start-with | ends-with | does-not-end-with
 *   numbers: year track disc bitrate sample-rate size(MB) bytes duration(s) duration-ms
 *            plays skips stars(0-5) rating(0-100)
 *            = | != | > | >= | < | <= | between A and B | not-between A and B
 *   dates:   added modified last-played last-skipped
 *            in-the-last N days|weeks|months | not-in-the-last ... |
 *            before YYYY-MM-DD | after YYYY-MM-DD | between D and D | not-between D and D
 *   other:   compilation | not-compilation | kind is|is-not music,audiobook,podcast |
 *            in-playlist <playlist> | not-in-playlist <playlist>
 * Examples: "artist contains Uematsu", "stars >= 4", "added in-the-last 30 days".
 * Limit: "N songs|minutes|hours|mb|gb [order]", order: random title album artist genre
 *   most-recently-added least-recently-added most-played least-played most-recently-played
 *   least-recently-played highest-rated lowest-rated; e.g. "25 songs most-played".
 * Tracks are computed when the playlist is created or changed; ipodkit_smart_refresh
 * recomputes them. */

IPODKIT_API int ipodkit_smart_create(const ipodkit_ipod *ipod, const char *name, const char *const *rules, size_t count,
                                     bool match_any, const char *limit, uint64_t *out_id);
IPODKIT_API int ipodkit_smart_set_rules(const ipodkit_ipod *ipod, uint64_t id, const char *const *rules, size_t count,
                                        bool match_any, const char *limit, size_t *out_count);
/* The rules as text, one per line. Free with ipodkit_string_free. */
IPODKIT_API int ipodkit_smart_describe(const ipodkit_ipod *ipod, uint64_t id, char **out);
IPODKIT_API int ipodkit_smart_refresh(const ipodkit_ipod *ipod, size_t *out_lists);

/* ------------------------------------------------------------------ check and repair */

#define IPODKIT_PROBLEM_BAD_SIGNATURE 1     /* invalid signatures */
#define IPODKIT_PROBLEM_ORPHAN_AUDIO 2      /* audio file that belongs to no track (path) */
#define IPODKIT_PROBLEM_MISSING_AUDIO 3     /* track without its audio file (dbid, path) */
#define IPODKIT_PROBLEM_UNUSED_ARTWORK 4    /* artwork no track uses */
#define IPODKIT_PROBLEM_BROKEN_ARTWORK 5    /* track pointing to artwork that does not exist (dbid) */
#define IPODKIT_PROBLEM_PLAYLIST_DANGLING 6 /* playlist with tracks that no longer exist */
#define IPODKIT_PROBLEM_PLAYLIST_HIDDEN 7   /* playlist the iPod does not show */
#define IPODKIT_PROBLEM_ALBUM_COUNT 8       /* wrong track count for an album */
#define IPODKIT_PROBLEM_TRACK_MISMATCH 9    /* track in one database but not the other (dbid) */
#define IPODKIT_PROBLEM_BROKEN_REFERENCE 10 /* broken references inside the database */
#define IPODKIT_PROBLEM_SQLITE_CORRUPT 11   /* damaged SQLite database */

typedef struct ipodkit_problem {
    int kind;                 /* IPODKIT_PROBLEM_* */
    const char *description;  /* human-readable, for display */
    bool fixable;             /* ipodkit_repair fixes it with no options */
    bool fixable_with_option; /* fixed with orphans or remove_missing */
    uint64_t dbid;            /* 0 if not applicable */
    const char *path;         /* NULL if not applicable */
} ipodkit_problem;

typedef struct ipodkit_problems ipodkit_problems;

/* Checks the library (read-only). */
IPODKIT_API int ipodkit_check(const ipodkit_ipod *ipod, ipodkit_problems **out);
IPODKIT_API size_t ipodkit_problems_count(const ipodkit_problems *list);
IPODKIT_API int ipodkit_problems_get(const ipodkit_problems *list, size_t index, ipodkit_problem *out);
IPODKIT_API void ipodkit_problems_free(ipodkit_problems *list);

#define IPODKIT_ORPHANS_KEEP 0   /* leave orphan audio alone */
#define IPODKIT_ORPHANS_DELETE 1 /* delete it */
#define IPODKIT_ORPHANS_ADOPT 2  /* add it to the library (MP3/AAC) */

/* Repairs whatever it can, all at once (if something fails, the iPod is left as it was).
 * Always: signatures, unused or broken artwork, playlists with missing tracks or that the
 * iPod does not show, album track counts. Depending on the options: orphan audio and tracks
 * without audio. fixed and remaining may be NULL. */
IPODKIT_API int ipodkit_repair(const ipodkit_ipod *ipod, int orphans, bool remove_missing, size_t *fixed,
                               ipodkit_problems **remaining);

/* ------------------------------------------------------------------ drive (Windows) */

/* Ejects the drive (e.g. "F:\\") and waits up to timeout_ms for it to disappear.
 * Fails if any program has files open on it. */
IPODKIT_API int ipodkit_eject(const char *root, uint32_t timeout_ms);

/* Remounts an ejected drive without unplugging it and waits up to timeout_ms. */
IPODKIT_API int ipodkit_mount(const char *root, uint32_t timeout_ms);

#ifdef __cplusplus
}
#endif

#endif /* IPODKIT_H */
