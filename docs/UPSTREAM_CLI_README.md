# ipodkit

Manage the music library of an **iPod nano 6th generation** without iTunes.

ipodkit is a Rust library with a C API and a set of command-line tools. It reads and writes
the iPod's own databases directly: add, edit and remove tracks, covers, playlists and smart
playlists, ratings and play counts. It also signs every change the way iTunes does, so the
iPod accepts it.

It is meant to be embedded: a music player, a sync tool or a script can link `ipodkit.dll` /
`ipodkit.lib` (or the Rust crate) and manage the iPod without iTunes installed.

> **Status:** young but working. Everything below has been tested on a real iPod nano 6G
> (firmware 1.2). Other models are not supported yet. Always keep a backup of
> `iPod_Control\iTunes` before writing to a device.

## Features

- **Read** the device info (model, serial number, firmware), tracks, albums, artists,
  playlists, covers, ratings and play counts.
- **Add tracks:** MP3, AAC (`.m4a`), Apple Lossless (`.m4a`) and audiobooks (`.m4b`). Tags,
  duration and embedded covers are read from the file. Tracks can be added as music,
  audiobooks or podcasts.
- **Edit tracks:** title, artist, album, album artist, genre, composer, comment, year,
  track/disc numbers, cover, media kind, rating, play and skip counts.
- **Remove tracks**, together with their audio file, unused covers and empty albums.
- **Covers:** generates the four sizes the nano 6G uses, reuses a cover already on the iPod
  (like iTunes does), and extracts covers as PNG.
- **Playlists:** create, rename, delete, add and remove tracks.
- **Smart playlists** with rules written as text, stored in the same format as iTunes. The
  library evaluates the rules and writes the matching tracks.
- **Batches:** group many changes into a single database write. If anything fails, the iPod
  is left as it was.
- **Check and repair:** signatures, unused or broken covers, audio files with no track,
  tracks with no audio, hidden playlists, broken references and more.
- **Eject and remount** the iPod without unplugging it (Windows).
- **hashAB signatures:** verifies and writes the signatures the nano 6G requires
  (`iTunesCDB` and `Locations.itdb.cbk`).

## Supported devices

| Device | Status |
|---|---|
| iPod nano 6G | Supported and tested on real hardware |
| Other iPods | Not supported yet |

The library reads and writes both the binary database (`iTunesCDB`) and the SQLite databases
in `iTunes Library.itlp`. Eject and mount only work on Windows; everything else is plain file
access.

## Building

You need a recent stable Rust toolchain and a C compiler (MSVC on Windows), because the
hashAB code is C.

```powershell
cargo build --release
```

This produces:

- the command-line tools in `target\release\ipodkit-*.exe`;
- the C library: `ipodkit.dll` + `ipodkit.dll.lib` (dynamic) and `ipodkit.lib` (static);
- the Rust crate itself (`rlib`).

## Command-line tools

Every tool takes the iPod root (for example `F:\`). Tools that write to a drive need
`--device` as a safety check; without it they only accept a folder (for example a copy made
with `ipodkit-rewrite`).

| Tool | What it does |
|---|---|
| `ipodkit-info <root>` | Device info, signatures and a summary of the library |
| `ipodkit-add [--device] [--title <t>] [--cover <image>] [--kind music\|audiobook\|podcast] <root> <file>...` | Add tracks |
| `ipodkit-edit [--device] <root> <track> [changes]` | Show or edit a track (see `ipodkit-edit` with no arguments for every option) |
| `ipodkit-remove [--device] <root> <id or title>...` | Remove tracks |
| `ipodkit-playlist [--device] <root> <command>` | `lists`, `show`, `create`, `rename`, `delete`, `add`, `remove`, `smart`, `rules`, `refresh` |
| `ipodkit-cover [--size <px>] <root> <track> <out.png>` | Save a track's cover as PNG |
| `ipodkit-check [--device] <root> [--repair] [--orphans delete\|adopt] [--remove-missing]` | Check the library, optionally repair it |
| `ipodkit-volume eject\|mount <drive>` | Eject or remount the iPod (Windows) |
| `ipodkit-rewrite <root> <folder>` | Copy the database to a folder and rewrite it there (for testing) |

A track can be given by id or by part of its title. If a title matches several tracks,
nothing is changed and the matches are listed.

Examples:

```powershell
ipodkit-add --device F:\ "C:\Music\song.mp3" "C:\Music\book.m4b"
ipodkit-edit --device F:\ "Gerudo Valley" --stars 5
ipodkit-playlist --device F:\ smart "Top rated" "stars >= 4" --limit "25 songs most-played"
ipodkit-check --device F:\ --repair
ipodkit-volume eject F:
```

## Smart playlist rules

Rules are written as `<field> <operator> <value>`. A playlist matches all rules by default, or
any of them with `--any`.

| Kind | Fields | Operators |
|---|---|---|
| Text | `title` `album` `artist` `album-artist` `genre` `composer` `comment` `file-kind` | `is` `is-not` `contains` `does-not-contain` `starts-with` `does-not-start-with` `ends-with` `does-not-end-with` |
| Number | `year` `track` `disc` `bitrate` `sample-rate` `size` (MB) `bytes` `duration` (s) `duration-ms` `plays` `skips` `stars` (0-5) `rating` (0-100) | `=` `!=` `>` `>=` `<` `<=` `between A and B` `not-between A and B` |
| Date | `added` `modified` `last-played` `last-skipped` | `in-the-last N days\|weeks\|months` `not-in-the-last ...` `before YYYY-MM-DD` `after YYYY-MM-DD` `between D and D` `not-between D and D` |
| Other | `compilation`, `not-compilation`, `kind is\|is-not music,audiobook,podcast`, `in-playlist <playlist>`, `not-in-playlist <playlist>` | |

Limit: `N songs|minutes|hours|mb|gb [order]`. The order is one of `random` (default),
`title`, `album`, `artist`, `genre`, `most-recently-added`, `least-recently-added`,
`most-played`, `least-played`, `most-recently-played`, `least-recently-played`,
`highest-rated`, `lowest-rated`.

```text
artist contains Uematsu
year between 1990 and 1999
last-played not-in-the-last 2 months
kind is audiobook,podcast
```

The iPod does not evaluate smart playlists by itself: ipodkit computes the tracks and refreshes
them whenever it writes (adding, editing or removing tracks, or `ipodkit-playlist refresh`).
Plays and ratings changed on the iPod are picked up the next time ipodkit writes.

## Using it from Rust

```rust
use ipodkit::audio::TrackInfo;
use ipodkit::hashab::LIBGPOD_RND;
use ipodkit::Ipod;
use std::path::Path;

fn main() -> ipodkit::Result<()> {
    let ipod = Ipod::open("F:\\")?;
    println!("{}", ipod.sysinfo()?.model_name());

    for t in ipod.database()?.tracks.iter().take(10) {
        println!("{} - {}", t.artist().unwrap_or("?"), t.title().unwrap_or("?"));
    }

    // Several changes, one write: nothing is written if any step fails.
    let batch = ipod.batch()?;
    let file = Path::new("C:\\Music\\song.mp3");
    let added = batch.add_track(file, &TrackInfo::from_file(file)?, &LIBGPOD_RND)?;
    batch.set_rating(added.pid as u64, 80, &LIBGPOD_RND)?; // 4 stars
    batch.commit()?;
    Ok(())
}
```

The `rnd` argument is the random part of the hashAB signature. `LIBGPOD_RND` is a fixed
value that the iPod accepts.

## Using it from C

Include [`include/ipodkit.h`](include/ipodkit.h) and link `ipodkit.dll.lib` (or define
`IPODKIT_STATIC` and link `ipodkit.lib`). Strings are UTF-8, every function returns an
`IPODKIT_*` code, and `ipodkit_last_error()` gives the message of the last error.

```c
#include <stdio.h>
#include "ipodkit.h"

int main(void) {
    ipodkit_ipod *ipod;
    if (ipodkit_open("F:\\", &ipod) != IPODKIT_OK) {
        fprintf(stderr, "%s\n", ipodkit_last_error());
        return 1;
    }
    ipodkit_tracks *list;
    if (ipodkit_list_tracks(ipod, &list) == IPODKIT_OK) {
        for (size_t i = 0; i < ipodkit_tracks_count(list); i++) {
            ipodkit_track t;
            ipodkit_tracks_get(list, i, &t);
            printf("%s - %s\n", t.artist ? t.artist : "?", t.title ? t.title : "?");
        }
        ipodkit_tracks_free(list);
    }
    ipodkit_close(ipod);
    return 0;
}
```

A fuller example is in [`examples/c/example.c`](examples/c/example.c).

## Tests

```powershell
cargo test
```

Most tests run against a copy of a real iPod database in `testdata/`. That folder holds
personal data, so it is not in the repository; without it, those tests are skipped and pass
trivially. To run them, copy `iPod_Control` (without `Music`) from a nano 6G into
`testdata/nano6g/` and test audio files into `testdata/audio/`.

## How it works

- The iPod keeps two databases that must agree: the binary `iTunesCDB` (zlib-compressed)
  and SQLite databases in `iTunes Library.itlp`. ipodkit changes both together.
- The nano 6G refuses a database without a valid **hashAB** signature, which depends on the
  device's FireWire GUID. ipodkit uses [DigiDNA/hashab](https://github.com/DigiDNA/hashab)
  (public domain, vendored in `vendor/hashab`).
- Unknown bytes are kept exactly as iTunes wrote them: new records are cloned from existing
  ones and only the known fields are changed.
- The formats were worked out from [libgpod](https://sourceforge.net/projects/gtkpod/),
  from databases written by iTunes and from tests on a real device.

## License

[MIT](../LICENSES/MIT-upstream.txt). The vendored hashab code in `vendor/hashab` is under
[The Unlicense](vendor/hashab/LICENSE).

ipodkit is not affiliated with or endorsed by Apple. iPod and iTunes are trademarks of
Apple Inc.
