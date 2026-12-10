//! Changes the data of a track on an iPod (or on a copy of its database).
//!
//! Usage: ipodkit-edit [--device] <iPod root> <track> [changes]
//!   <track>: its id or part of the title (if it matches several, nothing is done).
//!   No changes: shows its current data.
//!   Changes (an empty text "" clears the field):
//!     --title <t>  --artist <t>  --album <t>  --album-artist <t>  --genre <t>
//!     --composer <t>  --comment <t>  --year <n>  --track <n>  --tracks <n>
//!     --disc <n>  --discs <n>  --cover <image>  --no-cover
//!     --stars <0-5>  --plays <n>  --skips <n>
//!     --kind music|audiobook|podcast
//! Everything is written at once (in a batch).
//! As a safety measure, if the root is a drive (e.g. `F:\`) you must pass `--device`.

use ipodkit::audio::MediaKind;
use ipodkit::edit::{TrackEdit, TrackTags};
use ipodkit::{hashab, Ipod};
use std::path::Path;

const USAGE: &str = "usage: ipodkit-edit [--device] <iPod root> <track> [--title <t>] [--artist <t>] [--album <t>] \
[--album-artist <t>] [--genre <t>] [--composer <t>] [--comment <t>] [--year <n>] [--track <n>] [--tracks <n>] \
[--disc <n>] [--discs <n>] [--cover <image>] [--no-cover] [--stars <0-5>] [--plays <n>] [--skips <n>] [--kind music|audiobook|podcast]";

/// Rating and play count changes.
#[derive(Default)]
struct Stats {
    stars: Option<u8>,
    plays: Option<u32>,
    skips: Option<u32>,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn parse() -> ipodkit::Result<(bool, String, String, TrackEdit, Stats)> {
    let mut device = false;
    let mut pos = Vec::new();
    let mut e = TrackEdit::default();
    let mut st = Stats::default();
    let mut args = std::env::args().skip(1);
    let bad = |m: String| ipodkit::Error::Format(format!("{m}\n{USAGE}"));
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or_else(|| bad(format!("{a} needs a value")));
        let num = |v: String| v.trim().parse::<u32>().map_err(|_| bad(format!("{a}: '{v}' is not a number")));
        match a.as_str() {
            "--device" => device = true,
            "--title" => e.title = Some(val()?),
            "--artist" => e.artist = Some(Some(val()?)),
            "--album" => e.album = Some(Some(val()?)),
            "--album-artist" => e.album_artist = Some(Some(val()?)),
            "--genre" => e.genre = Some(Some(val()?)),
            "--composer" => e.composer = Some(Some(val()?)),
            "--comment" => e.comment = Some(Some(val()?)),
            "--year" => e.year = Some(num(val()?)?),
            "--track" => e.track_number = Some(num(val()?)?),
            "--tracks" => e.track_count = Some(num(val()?)?),
            "--disc" => e.disc_number = Some(num(val()?)?),
            "--discs" => e.disc_count = Some(num(val()?)?),
            "--cover" => e.artwork = Some(Some(std::fs::read(val()?)?)),
            "--no-cover" => e.artwork = Some(None),
            "--stars" => {
                let n = num(val()?)?;
                if n > 5 {
                    return Err(bad(format!("--stars {n}: must be 0 to 5")));
                }
                st.stars = Some(n as u8);
            }
            "--kind" => {
                e.media_kind = Some(match val()?.as_str() {
                    "music" => MediaKind::Music,
                    "audiobook" => MediaKind::Audiobook,
                    "podcast" => MediaKind::Podcast,
                    v => return Err(bad(format!("--kind {v}: music, audiobook or podcast"))),
                })
            }
            "--plays" => st.plays = Some(num(val()?)?),
            "--skips" => st.skips = Some(num(val()?)?),
            s if s.starts_with("--") => return Err(bad(format!("unknown option {s}"))),
            _ => pos.push(a),
        }
    }
    if pos.len() != 2 {
        return Err(bad("missing the iPod root and the track".into()));
    }
    let song = pos.pop().unwrap();
    Ok((device, pos.pop().unwrap(), song, e, st))
}

/// Local date and time of some Unix seconds (UTC).
fn when(t: Option<i64>) -> String {
    let Some(t) = t else { return "never".into() };
    let l = ipodkit::localtime::utc_to_local(t);
    let (days, secs) = (l.div_euclid(86_400), l.rem_euclid(86_400));
    // Days since 1970 → civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y}-{m:02}-{d:02} {:02}:{:02}", secs / 3600, secs / 60 % 60)
}

fn show_stats(s: &ipodkit::stats::TrackStats) {
    let stars = (s.rating / 20) as usize;
    for (k, v) in [
        ("rating", format!("{}{}", "★".repeat(stars), "☆".repeat(5 - stars))),
        ("plays", format!("{} ({} new on the iPod)", s.play_count, s.new_plays)),
        ("skips", format!("{} ({} new)", s.skip_count, s.new_skips)),
        ("last played", when(s.last_played)),
    ] {
        println!("  {:<19}{v}", format!("{k}:"));
    }
}

fn show(t: &TrackTags) {
    let o = |v: &Option<String>| v.clone().unwrap_or_else(|| "—".into());
    for (k, v) in [
        ("title", t.title.clone()),
        ("artist", o(&t.artist)),
        ("album", o(&t.album)),
        ("album artist", o(&t.album_artist)),
        ("genre", o(&t.genre)),
        ("composer", o(&t.composer)),
        ("comment", o(&t.comment)),
        ("year", t.year.to_string()),
        ("track", format!("{} of {}", t.track_number, t.track_count)),
        ("disc", format!("{} of {}", t.disc_number, t.disc_count)),
        (
            "kind",
            match t.media_kind {
                MediaKind::Music => "music",
                MediaKind::Audiobook => "audiobook",
                MediaKind::Podcast => "podcast",
            }
            .into(),
        ),
    ] {
        println!("  {:<19}{v}", format!("{k}:"));
    }
}

fn run() -> ipodkit::Result<()> {
    let (device, root, song, edit, stats) = parse()?;
    let root = Path::new(&root);
    let ipod = Ipod::open(root)?;
    let found = ipod.find_tracks(&song)?;
    let t = match found.len() {
        0 => return Err(ipodkit::Error::NotFound(format!("track '{song}'"))),
        1 => &found[0],
        n => {
            let mut msg = format!("'{song}' matches {n} tracks; nothing done. Give the id:");
            for t in &found {
                msg += &format!("\n  [{}] {} — {} ({})", t.id, t.artist().unwrap_or("?"), t.title().unwrap_or("?"), t.album().unwrap_or("?"));
            }
            return Err(ipodkit::Error::Format(msg));
        }
    };
    let no_tags = edit.title.is_none()
        && edit.artist.is_none()
        && edit.album.is_none()
        && edit.album_artist.is_none()
        && edit.genre.is_none()
        && edit.composer.is_none()
        && edit.comment.is_none()
        && edit.year.is_none()
        && edit.track_number.is_none()
        && edit.track_count.is_none()
        && edit.disc_number.is_none()
        && edit.disc_count.is_none()
        && edit.artwork.is_none()
        && edit.media_kind.is_none();
    let no_stats = stats.stars.is_none() && stats.plays.is_none() && stats.skips.is_none();
    if no_tags && no_stats {
        println!("[{}]", t.id);
        show(&ipod.track_tags(t.dbid)?);
        show_stats(&ipod.track_stats(t.dbid)?);
        return Ok(());
    }
    if root.parent().is_none() && !device {
        return Err(ipodkit::Error::Format(format!(
            "{} is the root of a drive: add --device if you really want to modify the iPod",
            root.display()
        )));
    }
    let rnd = &hashab::LIBGPOD_RND;
    let b = ipod.batch()?;
    let r = b.edit_track(t.dbid, &edit, rnd)?;
    if let Some(s) = stats.stars {
        b.set_rating(t.dbid, s * 20, rnd)?;
    }
    if stats.plays.is_some() || stats.skips.is_some() {
        let cur = b.track_stats(t.dbid)?;
        b.set_play_counts(t.dbid, stats.plays.unwrap_or(cur.play_count), stats.skips.unwrap_or(cur.skip_count), rnd)?;
    }
    b.refresh_smart_playlists(rnd)?;
    b.commit()?;
    println!("Edited [{}]:", t.id);
    show(&r.after);
    show_stats(&ipod.track_stats(t.dbid)?);
    match (r.artwork, &edit.artwork) {
        (Some((id, true)), _) => println!("  cover: reused image {id}"),
        (Some((id, false)), _) => println!("  cover: new image {id}"),
        (None, Some(None)) => println!("  cover: removed"),
        _ => {}
    }
    if let Some(a) = r.artwork_removed {
        println!("  image {a} was no longer used by any track: deleted");
    }
    if r.album_removed {
        println!("  the previous album was left empty: deleted");
    }
    if r.artist_removed {
        println!("  the previous album artist has no tracks left: deleted");
    }
    let v = ipod.verify_hashab()?;
    println!(
        "Signatures: .cbk {} / iTunesCDB {}",
        if v.cbk_ok { "valid" } else { "NOT valid" },
        if v.itunesdb_ok { "valid" } else { "NOT valid" }
    );
    Ok(())
}
