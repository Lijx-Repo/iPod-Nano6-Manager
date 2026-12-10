//! Copia la base de datos de un iPod a una carpeta nueva y la reescribe allí con ipodkit
//! (iTunesCDB comprimida y firmada + Locations.itdb.cbk). No modifica el origen.
//! Uso: ipodkit-rewrite <raíz del iPod> <carpeta destino nueva>

use ipodkit::{hashab, Ipod};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("uso: ipodkit-rewrite <raíz del iPod> <carpeta destino nueva>");
        std::process::exit(2);
    }
    let run = || -> ipodkit::Result<()> {
        let src = Ipod::open(&args[0])?;
        let copy = src.rewrite_copy(std::path::Path::new(&args[1]), &hashab::LIBGPOD_RND)?;
        let v = copy.verify_hashab()?;
        let db = copy.database()?;
        println!("Copia reescrita en {}", copy.root.display());
        println!("Canciones: {}", db.tracks.len());
        println!("Firma .cbk:          {}", if v.cbk_ok { "válida" } else { "NO válida" });
        println!("Firma iTunesCDB:     {}", if v.itunesdb_ok { "válida" } else { "NO válida" });
        Ok(())
    };
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
