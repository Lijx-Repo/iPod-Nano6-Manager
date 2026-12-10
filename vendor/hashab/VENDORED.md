# hashab (código de terceros incluido)

- Origen: https://github.com/DigiDNA/hashab
- Commit: `a7d1509d25a47a99b8a42947c25b364aad4cbf7f` (2026-01-29, "fix(calcHashAB): remove static array parameters")
- Licencia: The Unlicense (dominio público), ver `LICENSE`.
- Incluido: `src/` (sin `wasm.zig`), `LICENSE`, `README.md`, `test-data.json`.
- No incluido: el binario `libhashab32.so` ni los archivos de compilación de Zig/WASM.

Cambios locales: ninguno en el código original. `compat.h` (nuestro) define
`__builtin_memcpy`/`__builtin_memset` para MSVC y se inyecta desde `build.rs`.
