//! Manages the playlists of an iPod (or of a copy of its database).
//!
//! Usage: ipodkit-playlist [--device] <iPod root> <command> [arguments]
//!   lists                           shows every playlist
//!   show <playlist>                 shows the songs in a playlist
//!   create <name>                   creates an empty playlist
//!   rename <playlist> <name>        renames a playlist
//!   delete <playlist>               deletes the playlist (not its songs)
//!   add <playlist> <song>...        appends songs
//!   remove <playlist> <song>...     removes songs from the playlist (they stay on the iPod)
//!   smart <name> [--any] [--limit <limit>] <rule>...
//!                                   creates a smart playlist
//!   rules <playlist> [--any] [--limit <limit>] [<rule>...]
//!                                   shows (or changes) the rules of a smart playlist
//!   refresh                         recomputes the smart playlists
//!
//! Each rule goes in quotes, e.g. "artist contains Uematsu", "stars >= 4",
//! "added in-the-last 30 days"; the limit, e.g. "25 songs most-played".
//! By default every rule must match; with --any, one is enough. The full syntax is in
//! the documentation of `ipodkit::smarttext`.
//!
//! <playlist> is its exact name or its id; <song> is its id or part of its title
//! (if a title matches several songs nothing is done and they are listed).
//! As a safety measure, if the root is a drive (e.g. `F:\`) the commands that modify
//! it need `--device`.

use ipodkit::smart::{Limit, Match, Rule, SmartRules};
use ipodkit::{hashab, Ipod};
use std::path::Path;

const USAGE: &str = "usage: ipodkit-playlist [--device] <iPod root> lists | show <playlist> | create <name> | \
rename <playlist> <name> | delete <playlist> | add <playlist> <song>... | remove <playlist> <song>... | smart <name> [--any] [--limit <limit>] <rule>... | rules <playlist> [--any] [--limit <limit>] [<rule>...] | refresh";

/// Options and rules of a smart playlist: (any, limit, rules).
fn smart_args(ipod: &Ipod, args: &[String]) -> ipodkit::Result<SmartRules> {
    let mut any = false;
    let mut limit = None;
    let mut rules = Vec::new();
    let resolve = |q: &str| -> ipodkit::Result<u64> { Ok(ipod.find_playlist(q)?.id) };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--any" => any = true,
            "--limit" => {
                let v = it.next().ok_or_else(|| ipodkit::Error::Format("--limit needs a value".into()))?;
                limit = Some(Limit::parse(v)?);
            }
            r => rules.push(Rule::parse(r, &resolve)?),
        }
    }
    Ok(SmartRules { matching: if any { Match::Any } else { Match::All }, rules, limit })
}

fn show_rules(ipod: &Ipod, id: u64) -> ipodkit::Result<()> {
    let names: std::collections::HashMap<u64, String> = ipod.playlists()?.into_iter().map(|p| (p.id, p.name)).collect();
    print!("{}", ipod.smart_rules(id)?.describe(&|i| names.get(&i).cloned().unwrap_or_else(|| format!("{i:#x}"))));
    Ok(())
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let device = args.iter().any(|a| a == "--device");
    args.retain(|a| a != "--device");
    if args.len() < 2 {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    let root = Path::new(&args[0]).to_path_buf();
    let cmd = args[1].to_lowercase();
    let rest = args[2..].to_vec();
    let writes = !(matches!(cmd.as_str(), "lists" | "show") || (cmd == "rules" && rest.len() <= 1));
    if writes && root.parent().is_none() && !device {
        eprintln!("{} is the root of a drive: add --device if you really want to modify the iPod", root.display());
        std::process::exit(2);
    }
    match run(&root, &cmd, &rest) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

fn need(rest: &[String], n: usize) -> ipodkit::Result<()> {
    if rest.len() < n {
        return Err(ipodkit::Error::Format(USAGE.into()));
    }
    Ok(())
}

/// Resolves each song (id or part of the title) to its dbid; fails if one does not exist or is ambiguous.
fn tracks(ipod: &Ipod, queries: &[String]) -> ipodkit::Result<Vec<u64>> {
    let mut out = Vec::new();
    for q in queries {
        let found = ipod.find_tracks(q)?;
        match found.len() {
            0 => return Err(ipodkit::Error::NotFound(format!("song '{q}'"))),
            1 => out.push(found[0].dbid),
            n => {
                let mut msg = format!("'{q}' matches {n} songs; nothing done. Give the id:");
                for t in &found {
                    msg += &format!("\n  [{}] {} — {} ({})", t.id, t.artist().unwrap_or("?"), t.title().unwrap_or("?"), t.album().unwrap_or("?"));
                }
                return Err(ipodkit::Error::Format(msg));
            }
        }
    }
    Ok(out)
}

fn run(root: &Path, cmd: &str, rest: &[String]) -> ipodkit::Result<()> {
    let ipod = Ipod::open(root)?;
    let rnd = &hashab::LIBGPOD_RND;
    match cmd {
        "lists" => {
            for p in ipod.playlists()? {
                let kind = if p.is_master {
                    " [master]"
                } else if p.is_smart {
                    " [smart]"
                } else {
                    ""
                };
                println!("{:#018x}  {}{}: {} songs", p.id, p.name, kind, p.tracks.len());
            }
            return Ok(());
        }
        "show" => {
            need(rest, 1)?;
            let p = ipod.find_playlist(&rest[0])?;
            let db = ipod.database()?;
            println!("{} ({} songs)", p.name, p.tracks.len());
            if p.is_smart && !p.is_master {
                if let Ok(()) = show_rules(&ipod, p.id) {
                    println!();
                }
            }
            for (i, d) in p.tracks.iter().enumerate() {
                if let Some(t) = db.tracks.iter().find(|t| t.dbid == *d) {
                    println!("{:4}. [{}] {} — {}", i + 1, t.id, t.artist().unwrap_or("?"), t.title().unwrap_or("?"));
                }
            }
            return Ok(());
        }
        "create" => {
            need(rest, 1)?;
            let id = ipod.create_playlist(&rest.join(" "), rnd)?;
            println!("Created playlist '{}' ({id:#018x})", rest.join(" ").trim());
        }
        "rename" => {
            need(rest, 2)?;
            let p = ipod.find_playlist(&rest[0])?;
            ipod.rename_playlist(p.id, &rest[1..].join(" "), rnd)?;
            println!("'{}' is now called '{}'", p.name, rest[1..].join(" ").trim());
        }
        "delete" => {
            need(rest, 1)?;
            let p = ipod.find_playlist(&rest[0])?;
            ipod.delete_playlist(p.id, rnd)?;
            println!("Deleted playlist '{}' (its {} songs are still on the iPod)", p.name, p.tracks.len());
        }
        "add" => {
            need(rest, 2)?;
            let p = ipod.find_playlist(&rest[0])?;
            let ids = tracks(&ipod, &rest[1..])?;
            let n = ipod.add_to_playlist(p.id, &ids, rnd)?;
            println!("Added {n} songs to '{}' ({} were already there)", p.name, ids.len() - n);
        }
        "remove" => {
            need(rest, 2)?;
            let p = ipod.find_playlist(&rest[0])?;
            let ids = tracks(&ipod, &rest[1..])?;
            let n = ipod.remove_from_playlist(p.id, &ids, rnd)?;
            println!("Removed {n} songs from '{}'", p.name);
        }
        "smart" => {
            need(rest, 2)?;
            let rules = smart_args(&ipod, &rest[1..])?;
            let id = ipod.create_smart_playlist(&rest[0], &rules, rnd)?;
            let p = ipod.find_playlist(&format!("{id}"))?;
            println!("Created smart playlist '{}' ({id:#018x}) with {} songs", p.name, p.tracks.len());
            show_rules(&ipod, id)?;
        }
        "rules" => {
            need(rest, 1)?;
            let p = ipod.find_playlist(&rest[0])?;
            if rest.len() == 1 {
                return show_rules(&ipod, p.id);
            }
            let rules = smart_args(&ipod, &rest[1..])?;
            let n = ipod.set_smart_rules(p.id, &rules, rnd)?;
            println!("'{}' now has {n} songs", p.name);
            show_rules(&ipod, p.id)?;
        }
        "refresh" => {
            let r = ipod.refresh_smart_playlists(rnd)?;
            let names: std::collections::HashMap<u64, String> = ipod.playlists()?.into_iter().map(|p| (p.id, p.name)).collect();
            for (id, n) in &r {
                println!("{}: {n} songs", names.get(id).map_or("?", |s| s.as_str()));
            }
            if r.is_empty() {
                println!("No smart playlists to recompute");
                return Ok(());
            }
        }
        _ => return Err(ipodkit::Error::Format(USAGE.into())),
    }
    let v = ipod.verify_hashab()?;
    println!("Signatures: .cbk {} / iTunesCDB {}", ok(v.cbk_ok), ok(v.itunesdb_ok));
    Ok(())
}

fn ok(b: bool) -> &'static str {
    if b {
        "valid"
    } else {
        "INVALID"
    }
}
