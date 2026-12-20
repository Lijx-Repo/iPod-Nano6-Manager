//! Removes every track from an iPod in one atomic database batch.
//! Usage: ipodkit-clear [--device] <iPod root>

use ipodkit::check::{OrphanAction, RepairOptions};
use ipodkit::{hashab, Ipod};
use std::path::Path;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let device = args.iter().any(|a| a == "--device");
    args.retain(|a| a != "--device");
    if args.len() != 1 {
        eprintln!("usage: ipodkit-clear [--device] <iPod root>");
        std::process::exit(2);
    }

    let root = Path::new(&args[0]);
    if root.parent().is_none() && !device {
        eprintln!(
            "{} is the root of a drive: add --device if you really want to clear the iPod",
            root.display()
        );
        std::process::exit(2);
    }

    let run = || -> ipodkit::Result<()> {
        let ipod = Ipod::open(root)?;
        let ids: Vec<u64> = ipod
            .database()?
            .tracks
            .iter()
            .map(|track| track.dbid)
            .collect();
        println!("Tracks before: {}", ids.len());

        if !ids.is_empty() {
            let batch = ipod.batch()?;
            for dbid in &ids {
                batch.remove_track(*dbid, &hashab::LIBGPOD_RND)?;
            }
            // A full clear leaves no track to use as the smart-playlist
            // template. Removal already drops playlist memberships; the
            // empty smart playlists/rules remain intact without a refresh.
            batch.commit()?;
        }

        // Removing the final track can leave a dangling membership in a
        // non-master playlist. Repair that structural residue without deleting
        // any unknown audio files.
        let repair = ipod.repair(
            &RepairOptions {
                orphans: OrphanAction::Keep,
                remove_missing: true,
            },
            &hashab::LIBGPOD_RND,
        )?;
        if !repair.fixed.is_empty() {
            println!("Repaired structural entries: {}", repair.fixed.len());
        }
        if !repair.remaining.is_empty() {
            return Err(ipodkit::Error::Format(format!(
                "clear left {} repairable/unrepairable problems",
                repair.remaining.len()
            )));
        }

        let after = ipod.database()?;
        let verification = ipod.verify_hashab()?;
        println!("Tracks after: {}", after.tracks.len());
        println!(
            "Signatures: .cbk {} / iTunesCDB {}",
            if verification.cbk_ok { "valid" } else { "NOT valid" },
            if verification.itunesdb_ok { "valid" } else { "NOT valid" }
        );
        if !after.tracks.is_empty() || !verification.cbk_ok || !verification.itunesdb_ok {
            return Err(ipodkit::Error::Format(
                "clear verification did not reach an empty, valid library".into(),
            ));
        }
        Ok(())
    };

    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}
