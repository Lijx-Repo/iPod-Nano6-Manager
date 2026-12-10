//! Copies an iPod's database to a new folder and rewrites it there with ipodkit
//! (compressed and signed iTunesCDB + Locations.itdb.cbk). Does not modify the source.
//! Usage: ipodkit-rewrite <iPod root> <new destination folder>

use ipodkit::{hashab, Ipod};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("usage: ipodkit-rewrite <iPod root> <new destination folder>");
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<()> {
        let src = Ipod::open(&args[0])?;
        let copy = src.rewrite_copy(std::path::Path::new(&args[1]), &hashab::LIBGPOD_RND)?;
        let v = copy.verify_hashab()?;
        let db = copy.database()?;
        println!("Rewritten copy in {}", copy.root.display());
        println!("Tracks: {}", db.tracks.len());
        println!(".cbk signature:      {}", if v.cbk_ok { "valid" } else { "NOT valid" });
        println!("iTunesCDB signature: {}", if v.itunesdb_ok { "valid" } else { "NOT valid" });
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
