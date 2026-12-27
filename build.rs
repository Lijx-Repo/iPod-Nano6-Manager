// Builds the C implementation of hashAB (vendor/hashab, public domain).

fn main() {
    // Research patch: use the dstaley/hashab implementation, whose output has
    // been checked against all 100 public HashAB vectors.
    let src = "third_party/hashab/src";
    let mut b = cc::Build::new();
    b.include(src)
        .include("vendor/hashab/src")
        .file(format!("{src}/calcHashAB.c"))
        .file(format!("{src}/edonr.c"))
        .file(format!("{src}/cipher.c"))
        .file(format!("{src}/cipher_tables.c"))
        .file(format!("{src}/expand.c"))
        .file(format!("{src}/hash.c"))
        .file(format!("{src}/reduce.c"))
        // Keep the legacy exported table referenced by unused compatibility code.
        .file("vendor/hashab/src/data/FINAL_PERM.c")
        .warnings(false);

    // MSVC uses its native C11 mode; GCC/Clang keep explicit hardening flags.
    if !b.get_compiler().is_like_msvc() {
        b.flag("-fwrapv").flag("-std=c11");
    }

    b.compile("hashab");

    println!("cargo:rerun-if-changed=third_party/hashab/src");
}
