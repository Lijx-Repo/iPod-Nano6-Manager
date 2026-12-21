//! Research helper: export one numeric mhii template from a known-good nano 6G
//! ArtworkDB so an emptied device can create its first cover image.
//! Usage: ipodkit-export-artwork-template <ArtworkDB> <destination>

use ipodkit::artwork::ArtworkDb;
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        eprintln!("usage: ipodkit-export-artwork-template <ArtworkDB> <destination>");
        std::process::exit(2);
    }
    let art = ArtworkDb::parse(&std::fs::read(Path::new(&args[0])).unwrap()).unwrap();
    let mut template = None;
    for dataset in &art.datasets {
        if dataset.header_u32(12) != Some(1) {
            continue;
        }
        for list in dataset.children() {
            for item in list.children() {
                if &item.tag == b"mhii" {
                    template.get_or_insert_with(|| item.to_bytes());
                    break;
                }
            }
        }
    }
    std::fs::write(&args[1], template.expect("no mhii template found")).unwrap();
    println!("artwork template exported");
}
