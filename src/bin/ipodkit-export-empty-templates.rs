//! Research helper: exports numeric mhit/mhip templates from a known-good nano 6G
//! database so the first track can be added after the library has been emptied.
//! Usage: ipodkit-export-empty-templates <known-good-root> <mhit> <mhip> <mhia> <mhii>

use ipodkit::writer::DbFile;
use std::path::Path;

fn find_mhip(chunk: &ipodkit::tree::Chunk) -> Option<Vec<u8>> {
    if &chunk.tag == b"mhip" {
        return Some(chunk.to_bytes());
    }
    for child in chunk.children() {
        if let Some(found) = find_mhip(child) {
            return Some(found);
        }
    }
    None
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 5 {
        eprintln!("usage: ipodkit-export-empty-templates <root> <mhit> <mhip> <mhia> <mhii>");
        std::process::exit(2);
    }
    let ipod = ipodkit::Ipod::open(Path::new(&args[0])).unwrap();
    let db = DbFile::parse(&std::fs::read(ipod.itunesdb_path().unwrap()).unwrap()).unwrap();

    let mp3_marker = u32::from_be_bytes(*b"MP3 ");
    let mut mhit_header = None;
    let mut master_mhip = None;
    let mut mhia_header = None;
    let mut mhii_header = None;

    for dataset in &db.datasets {
        for list in dataset.children() {
            for item in list.children() {
                if &item.tag == b"mhit" && item.header_u32(0x18) == Some(mp3_marker) {
                    mhit_header.get_or_insert_with(|| item.header.clone());
                }
                if &item.tag == b"mhyp" && master_mhip.is_none() {
                    master_mhip = find_mhip(item);
                }
                if &item.tag == b"mhia" {
                    mhia_header.get_or_insert_with(|| item.header.clone());
                }
                if &item.tag == b"mhii" {
                    mhii_header.get_or_insert_with(|| item.header.clone());
                }
            }
        }
    }

    std::fs::write(&args[1], mhit_header.expect("no MP3 mhit template found")).unwrap();
    std::fs::write(&args[2], master_mhip.expect("no master mhip template found")).unwrap();
    std::fs::write(&args[3], mhia_header.expect("no mhia header found")).unwrap();
    std::fs::write(&args[4], mhii_header.expect("no mhii header found")).unwrap();
    println!("templates exported");
}
