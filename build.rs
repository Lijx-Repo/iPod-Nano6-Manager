// Compila la implementación en C de hashAB (vendor/hashab, dominio público).

fn main() {
    let src = "vendor/hashab/src";
    let mut b = cc::Build::new();
    b.include(src)
        .file(format!("{src}/calcHashAB.c"))
        .file(format!("{src}/generate_key_material.c"))
        .file(format!("{src}/generate_initial_buffer.c"))
        .file(format!("{src}/generate_buffer_from_state_mixing.c"))
        // data.c incluye todas las tablas (data/*.c): no se compilan por separado.
        .file(format!("{src}/data/data.c"))
        .warnings(false);

    // Ruta absoluta sin `canonicalize`, que en Windows añade el prefijo \\?\ que cl.exe no acepta.
    let compat = std::path::Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("vendor/hashab/compat.h");
    if b.get_compiler().is_like_msvc() {
        b.flag(format!("/FI{}", compat.display()));
    } else {
        b.flag("-include").flag(compat.to_str().unwrap());
    }
    b.compile("hashab");

    println!("cargo:rerun-if-changed=vendor/hashab");
}
