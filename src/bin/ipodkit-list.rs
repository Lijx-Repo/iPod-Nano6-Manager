//! Lists all tracks as tab-separated UTF-8 records for GUI consumption.
//! Usage: ipodkit-list <iPod root>

use ipodkit::Ipod;
use std::path::Path;

fn clean(value: Option<&str>) -> String {
    value
        .unwrap_or("")
        .replace(['\t', '\r', '\n'], " ")
        .trim()
        .to_owned()
}

fn main() {
    let root = std::env::args().nth(1).unwrap_or_else(|| {
        eprintln!("usage: ipodkit-list <iPod root>");
        std::process::exit(2);
    });
    let run = || -> ipodkit::Result<()> {
        let ipod = Ipod::open(Path::new(&root))?;
        let db = ipod.database()?;
        for track in &db.tracks {
            println!(
                "TRACK\t{}\t{}\t{}\t{}\t{}",
                track.id,
                clean(track.title()),
                clean(track.artist()),
                clean(track.album()),
                track.length_ms
            );
        }
        Ok(())
    };
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}
