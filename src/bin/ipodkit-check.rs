//! Checks the iPod library and, if asked, repairs what can be repaired.
//!
//! Usage: ipodkit-check [--device] <iPod root> [--repair] [--orphans delete|adopt]
//!                      [--remove-missing]
//!   Without --repair it only reads and lists the problems.
//!   --repair fixes what is safe: signatures, unused or broken covers, playlists with tracks
//!     that no longer exist or that the iPod does not show, and album counts. Also:
//!   --orphans delete    deletes audio that belongs to no track
//!   --orphans adopt     adds it to the library using its tags (MP3/AAC)
//!   --remove-missing    removes from the library the tracks whose file is missing
//! For safety, if the root is a drive (e.g. `F:\`) and you repair, `--device` is required.

use ipodkit::check::{OrphanAction, RepairOptions};
use ipodkit::{hashab, Ipod};
use std::path::Path;

const USAGE: &str = "usage: ipodkit-check [--device] <iPod root> [--repair] [--orphans delete|adopt] [--remove-missing]";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut flag = |name: &str| match args.iter().position(|a| a == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    };
    let device = flag("--device");
    let repair = flag("--repair");
    let remove_missing = flag("--remove-missing");
    let mut orphans = OrphanAction::Keep;
    if let Some(i) = args.iter().position(|a| a == "--orphans") {
        orphans = match args.get(i + 1).map(String::as_str) {
            Some("delete") => OrphanAction::Delete,
            Some("adopt") => OrphanAction::Adopt,
            _ => {
                eprintln!("--orphans needs 'delete' or 'adopt'\n{USAGE}");
                std::process::exit(2);
            }
        };
        args.drain(i..i + 2);
    }
    if args.len() != 1 || args[0].starts_with("--") {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    let root = Path::new(&args[0]);
    let opts = RepairOptions { orphans, remove_missing };
    if (repair || remove_missing || orphans != OrphanAction::Keep) && !repair {
        eprintln!("--orphans and --remove-missing only make sense with --repair");
        std::process::exit(2);
    }
    if repair && root.parent().is_none() && !device {
        eprintln!("{} is a drive root: add --device if you really want to repair the iPod", root.display());
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<bool> {
        let ipod = Ipod::open(root)?;
        if !repair {
            let problems = ipod.check()?;
            if problems.is_empty() {
                println!("No problems");
                return Ok(true);
            }
            println!("{} problems:", problems.len());
            for p in &problems {
                let how = if p.fixable(&RepairOptions::default()) {
                    " [--repair]"
                } else if p.fixable(&RepairOptions { orphans: OrphanAction::Delete, remove_missing: true }) {
                    " [--repair with option]"
                } else {
                    ""
                };
                println!("  - {}{how}", p.describe());
            }
            return Ok(false);
        }
        let r = ipod.repair(&opts, &hashab::LIBGPOD_RND)?;
        println!("Repaired: {}", r.fixed.len());
        for p in &r.fixed {
            println!("  + {}", p.describe());
        }
        for (path, id) in &r.adopted {
            println!("  + added to the library: {} → [{id}]", path.display());
        }
        if r.remaining.is_empty() {
            println!("No problems left");
        } else {
            println!("{} left:", r.remaining.len());
            for p in &r.remaining {
                println!("  - {}", p.describe());
            }
        }
        let v = ipod.verify_hashab()?;
        println!(
            "Signatures: .cbk {} / iTunesCDB {}",
            if v.cbk_ok { "valid" } else { "NOT valid" },
            if v.itunesdb_ok { "valid" } else { "NOT valid" }
        );
        Ok(r.remaining.is_empty())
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
