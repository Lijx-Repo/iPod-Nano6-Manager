//! Cambia los datos de una canción del iPod (o de una copia de su base de datos).
//!
//! Uso: ipodkit-edit [--dispositivo] <raíz del iPod> <canción> [cambios]
//!   <canción>: su id o parte del título (si coincide con varias, no se hace nada).
//!   Sin cambios: muestra sus datos actuales.
//!   Cambios (un texto vacío "" borra el campo):
//!     --titulo <t>  --artista <t>  --album <t>  --artista-album <t>  --genero <t>
//!     --compositor <t>  --comentario <t>  --anio <n>  --pista <n>  --pistas <n>
//!     --disco <n>  --discos <n>  --portada <imagen>  --sin-portada
//! Por seguridad, si la raíz es una unidad (p. ej. `F:\`) hay que indicar `--dispositivo`.

use ipodkit::edit::{TrackEdit, TrackTags};
use ipodkit::{hashab, Ipod};
use std::path::Path;

const USO: &str = "uso: ipodkit-edit [--dispositivo] <raíz del iPod> <canción> [--titulo <t>] [--artista <t>] [--album <t>] \
[--artista-album <t>] [--genero <t>] [--compositor <t>] [--comentario <t>] [--anio <n>] [--pista <n>] [--pistas <n>] \
[--disco <n>] [--discos <n>] [--portada <imagen>] [--sin-portada]";

fn main() {
    if let Err(e) = run() {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn parse() -> ipodkit::Result<(bool, String, String, TrackEdit)> {
    let mut device = false;
    let mut pos = Vec::new();
    let mut e = TrackEdit::default();
    let mut args = std::env::args().skip(1);
    let bad = |m: String| ipodkit::Error::Format(format!("{m}\n{USO}"));
    while let Some(a) = args.next() {
        let mut val = || args.next().ok_or_else(|| bad(format!("{a} necesita un valor")));
        let num = |v: String| v.trim().parse::<u32>().map_err(|_| bad(format!("{a}: '{v}' no es un número")));
        match a.as_str() {
            "--dispositivo" => device = true,
            "--titulo" => e.title = Some(val()?),
            "--artista" => e.artist = Some(Some(val()?)),
            "--album" => e.album = Some(Some(val()?)),
            "--artista-album" => e.album_artist = Some(Some(val()?)),
            "--genero" => e.genre = Some(Some(val()?)),
            "--compositor" => e.composer = Some(Some(val()?)),
            "--comentario" => e.comment = Some(Some(val()?)),
            "--anio" => e.year = Some(num(val()?)?),
            "--pista" => e.track_number = Some(num(val()?)?),
            "--pistas" => e.track_count = Some(num(val()?)?),
            "--disco" => e.disc_number = Some(num(val()?)?),
            "--discos" => e.disc_count = Some(num(val()?)?),
            "--portada" => e.artwork = Some(Some(std::fs::read(val()?)?)),
            "--sin-portada" => e.artwork = Some(None),
            s if s.starts_with("--") => return Err(bad(format!("opción desconocida {s}"))),
            _ => pos.push(a),
        }
    }
    if pos.len() != 2 {
        return Err(bad("faltan la raíz del iPod y la canción".into()));
    }
    let song = pos.pop().unwrap();
    Ok((device, pos.pop().unwrap(), song, e))
}

fn show(t: &TrackTags) {
    let o = |v: &Option<String>| v.clone().unwrap_or_else(|| "—".into());
    for (k, v) in [
        ("título", t.title.clone()),
        ("artista", o(&t.artist)),
        ("álbum", o(&t.album)),
        ("artista del álbum", o(&t.album_artist)),
        ("género", o(&t.genre)),
        ("compositor", o(&t.composer)),
        ("comentario", o(&t.comment)),
        ("año", t.year.to_string()),
        ("pista", format!("{} de {}", t.track_number, t.track_count)),
        ("disco", format!("{} de {}", t.disc_number, t.disc_count)),
    ] {
        println!("  {:<19}{v}", format!("{k}:"));
    }
}

fn run() -> ipodkit::Result<()> {
    let (device, root, song, edit) = parse()?;
    let root = Path::new(&root);
    let ipod = Ipod::open(root)?;
    let found = ipod.find_tracks(&song)?;
    let t = match found.len() {
        0 => return Err(ipodkit::Error::NotFound(format!("canción '{song}'"))),
        1 => &found[0],
        n => {
            let mut msg = format!("'{song}' coincide con {n} canciones; no se hace nada. Indica el id:");
            for t in &found {
                msg += &format!("\n  [{}] {} — {} ({})", t.id, t.artist().unwrap_or("?"), t.title().unwrap_or("?"), t.album().unwrap_or("?"));
            }
            return Err(ipodkit::Error::Format(msg));
        }
    };
    let nothing = edit.title.is_none()
        && edit.artist.is_none()
        && edit.album.is_none()
        && edit.album_artist.is_none()
        && edit.genre.is_none()
        && edit.composer.is_none()
        && edit.comment.is_none()
        && edit.year.is_none()
        && edit.track_number.is_none()
        && edit.track_count.is_none()
        && edit.disc_number.is_none()
        && edit.disc_count.is_none()
        && edit.artwork.is_none();
    if nothing {
        println!("[{}]", t.id);
        show(&ipod.track_tags(t.dbid)?);
        return Ok(());
    }
    if root.parent().is_none() && !device {
        return Err(ipodkit::Error::Format(format!(
            "{} es la raíz de una unidad: añade --dispositivo si de verdad quieres modificar el iPod",
            root.display()
        )));
    }
    let r = ipod.edit_track(t.dbid, &edit, &hashab::LIBGPOD_RND)?;
    if r.before == r.after && edit.artwork.is_none() {
        println!("Sin cambios");
        return Ok(());
    }
    println!("Editada [{}]:", t.id);
    show(&r.after);
    match (r.artwork, &edit.artwork) {
        (Some((id, true)), _) => println!("  portada: reutilizada la imagen {id}"),
        (Some((id, false)), _) => println!("  portada: imagen nueva {id}"),
        (None, Some(None)) => println!("  portada: quitada"),
        _ => {}
    }
    if let Some(a) = r.artwork_removed {
        println!("  la imagen {a} ya no la usaba ninguna canción: borrada");
    }
    if r.album_removed {
        println!("  el álbum anterior se ha quedado vacío: borrado");
    }
    if r.artist_removed {
        println!("  el artista de álbum anterior se ha quedado sin canciones: borrado");
    }
    let v = ipod.verify_hashab()?;
    println!(
        "Firmas: .cbk {} / iTunesCDB {}",
        if v.cbk_ok { "válida" } else { "NO válida" },
        if v.itunesdb_ok { "válida" } else { "NO válida" }
    );
    Ok(())
}
