//! Ejects or remounts an iPod without unplugging it (Windows).
//! Usage: ipodkit-volume eject|mount <drive>     (e.g. `ipodkit-volume eject F:`)

use ipodkit::{volume, Ipod};
use std::path::Path;
use std::time::Duration;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("usage: ipodkit-volume eject|mount <drive>");
        std::process::exit(2);
    }
    let root = Path::new(&args[1]);
    let run = || -> ipodkit::Result<()> {
        let letter = volume::drive_letter(root)?;
        let root = std::path::PathBuf::from(format!("{letter}:\\"));
        match args[0].as_str() {
            "eject" => {
                // Only eject a drive that is an iPod.
                let ipod = Ipod::open(&root)?;
                let name = ipod.sysinfo().map(|s| s.model_name().to_owned()).unwrap_or_else(|_| "iPod".into());
                volume::eject(&root, Duration::from_secs(15))?;
                println!("{name} ejected from {letter}: (safe to disconnect)");
            }
            "mount" => {
                volume::mount(&root, Duration::from_secs(20))?;
                let ipod = Ipod::open(&root)?;
                println!("iPod mounted at {letter}: ({} tracks)", ipod.database()?.tracks.len());
            }
            other => return Err(ipodkit::Error::Format(format!("unknown command '{other}': use eject or mount"))),
        }
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
