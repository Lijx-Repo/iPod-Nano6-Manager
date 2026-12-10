//! Removes tracks from an iPod (or from a copy of its database).
//! Usage: ipodkit-remove [--device] <iPod root> <id or title>...
//!
//! A number is taken as an exact id; text searches the titles. If a text matches
//! several tracks none is removed: they are listed so you can pick one by id.
//! As a safety measure, if the root is a drive (e.g. `F:\`) you must pass `--device`.

use ipodkit::{hashab, Ipod};
use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let device = args.iter().any(|a| a == "--device");
    args.retain(|a| a != "--device");
    if args.len() < 2 {
        eprintln!("usage: ipodkit-remove [--device] <iPod root> <id or title>...");
        std::process::exit(2);
    }
    let root = Path::new(&args[0]);
    if root.parent().is_none() && !device {
        eprintln!("{} is the root of a drive: add --device if you really want to remove from the iPod", root.display());
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<bool> {
        let ipod = Ipod::open(root)?;
        // A batch: the database is written once at the end and, if anything fails, the iPod stays as it was.
        let batch = ipod.batch()?;
        let mut all_ok = true;
        for q in &args[1..] {
            let found = batch.find_tracks(q)?;
            match found.len() {
                0 => {
                    eprintln!("'{q}': no matching track");
                    all_ok = false;
                }
                1 => {
                    let r = batch.remove_track(found[0].dbid, &hashab::LIBGPOD_RND)?;
                    println!("Removed [{}] {} ({})", r.id, r.title.as_deref().unwrap_or("?"), r.location.as_deref().unwrap_or("no file"));
                    if r.album_removed {
                        println!("  also its album, which is now empty");
                    }
                    if r.artist_removed {
                        println!("  also its album artist, which has no tracks left");
                    }
                    if let Some(a) = r.artwork_removed {
                        println!("  also its cover (image {a}), which no other track used");
                    }
                }
                n => {
                    eprintln!("'{q}' matches {n} tracks; none removed. Give the id:");
                    for t in &found {
                        eprintln!("  [{}] {} — {} ({})", t.id, t.artist().unwrap_or("?"), t.title().unwrap_or("?"), t.album().unwrap_or("?"));
                    }
                    all_ok = false;
                }
            }
        }
        batch.refresh_smart_playlists(&hashab::LIBGPOD_RND)?;
        batch.commit()?;
        let v = ipod.verify_hashab()?;
        println!("Tracks: {}", ipod.database()?.tracks.len());
        println!("Signatures: .cbk {} / iTunesCDB {}", ok(v.cbk_ok), ok(v.itunesdb_ok));
        Ok(all_ok)
    };
    match run() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

fn ok(b: bool) -> &'static str {
    if b {
        "valid"
    } else {
        "NOT valid"
    }
}
