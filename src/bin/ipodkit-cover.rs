//! Saves the cover of an iPod track as PNG. Read-only.
//!
//! Usage: ipodkit-cover [--size <pixels>] <iPod root> <track> <output.png>
//!   <track>: its id or part of its title (if several match, the first with a cover is used).
//!   --size: the smallest stored size at least this wide (default: the largest).

use ipodkit::Ipod;
use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut size = 0;
    if let Some(i) = args.iter().position(|a| a == "--size") {
        size = match args.get(i + 1).and_then(|v| v.parse().ok()) {
            Some(v) => v,
            None => {
                eprintln!("--size needs a number");
                std::process::exit(2);
            }
        };
        args.drain(i..i + 2);
    }
    if args.len() != 3 {
        eprintln!("usage: ipodkit-cover [--size <pixels>] <iPod root> <track> <output.png>");
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<()> {
        let ipod = Ipod::open(Path::new(&args[0]))?;
        let found = ipod.find_tracks(&args[1])?;
        if found.is_empty() {
            return Err(ipodkit::Error::NotFound(format!("track '{}'", args[1])));
        }
        let Some(t) = found.iter().find(|t| t.artwork_id != 0) else {
            println!("'{}' has no cover", found[0].title().unwrap_or("?"));
            return Ok(());
        };
        let c = ipod.track_artwork(t.dbid, size)?.expect("has a cover");
        std::fs::write(&args[2], c.to_png()?)?;
        println!(
            "[{}] {} — {}x{} image {} saved to {}",
            t.id,
            t.title().unwrap_or("?"),
            c.width,
            c.height,
            c.image_id,
            args[2]
        );
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
