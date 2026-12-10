//! Adds MP3, AAC or Apple Lossless (.m4a, .m4b) tracks to an iPod (or to a copy of its database).
//! Usage: ipodkit-add [--device] [--title <text>] [--cover <image>] [--kind music|audiobook|podcast]
//!                    <iPod root> <file>...
//! Without --kind, .m4b files are audiobooks and everything else is music.
//!
//! As a safety measure, if the root is a drive (e.g. `F:\`) you must pass `--device`.

use ipodkit::audio::{MediaKind, TrackInfo};
use ipodkit::{hashab, Ipod};
use std::path::Path;

fn parse_kind(v: &str) -> Option<MediaKind> {
    match v {
        "music" => Some(MediaKind::Music),
        "audiobook" => Some(MediaKind::Audiobook),
        "podcast" => Some(MediaKind::Podcast),
        _ => None,
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let device = args.iter().any(|a| a == "--device");
    args.retain(|a| a != "--device");
    // --title <text>: overrides the title from the tags (handy for testing).
    let mut title = None;
    if let Some(i) = args.iter().position(|a| a == "--title") {
        if i + 1 >= args.len() {
            eprintln!("--title needs a value");
            std::process::exit(2);
        }
        title = Some(args.remove(i + 1));
        args.remove(i);
    }
    // --cover <image>: use this image (JPEG/PNG) instead of the one embedded in the file.
    let mut cover = None;
    if let Some(i) = args.iter().position(|a| a == "--cover") {
        if i + 1 >= args.len() {
            eprintln!("--cover needs an image");
            std::process::exit(2);
        }
        cover = Some(args.remove(i + 1));
        args.remove(i);
    }
    let mut kind = None;
    if let Some(i) = args.iter().position(|a| a == "--kind") {
        let k = args.get(i + 1).and_then(|v| parse_kind(v)).unwrap_or_else(|| {
            eprintln!("--kind needs music, audiobook or podcast");
            std::process::exit(2);
        });
        kind = Some(k);
        args.drain(i..i + 2);
    }
    if args.len() < 2 {
        eprintln!(
            "usage: ipodkit-add [--device] [--title <text>] [--cover <image>] [--kind music|audiobook|podcast] <iPod root> <file>..."
        );
        std::process::exit(2);
    }
    let root = Path::new(&args[0]);
    if root.parent().is_none() && !device {
        eprintln!("{} is the root of a drive: add --device if you really want to write to the iPod", root.display());
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<()> {
        let ipod = Ipod::open(root)?;
        // A batch: the database is written once at the end and, if anything fails, the iPod stays as it was.
        let batch = ipod.batch()?;
        for f in &args[1..] {
            let mut info = TrackInfo::from_file(Path::new(f))?;
            if let Some(t) = &title {
                info.title = t.clone();
            }
            if let Some(c) = &cover {
                info.artwork = Some(std::fs::read(c)?);
            }
            if let Some(k) = kind {
                info.media_kind = k;
            }
            if info.artwork.is_none() {
                println!("(no cover: the file has no embedded image)");
            }
            let added = batch.add_track(Path::new(f), &info, &hashab::LIBGPOD_RND)?;
            println!(
                "Added: {} — {} ({}) → {}",
                info.artist.as_deref().unwrap_or("?"),
                info.title,
                info.album.as_deref().unwrap_or("?"),
                added.location
            );
            match info.media_kind {
                MediaKind::Music => {}
                MediaKind::Audiobook => println!("  as an audiobook"),
                MediaKind::Podcast => println!("  as a podcast"),
            }
            match added.artwork {
                Some((id, true)) => println!("  cover: reused image {id}"),
                Some((id, false)) => println!("  cover: new image {id}"),
                None => {}
            }
        }
        let smart = batch.refresh_smart_playlists(&hashab::LIBGPOD_RND)?;
        batch.commit()?;
        if !smart.is_empty() {
            println!("Smart playlists refreshed: {}", smart.len());
        }
        let v = ipod.verify_hashab()?;
        println!("Tracks: {}", ipod.database()?.tracks.len());
        println!("Signatures: .cbk {} / iTunesCDB {}", ok(v.cbk_ok), ok(v.itunesdb_ok));
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn ok(b: bool) -> &'static str {
    if b {
        "valid"
    } else {
        "NOT valid"
    }
}
