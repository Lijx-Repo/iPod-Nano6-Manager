/* Compatibilidad para compilar hashab con MSVC, que no tiene los __builtin_* de GCC/Clang.
 * Se incluye a la fuerza desde build.rs; no modifica el código original. */
#pragma once
#include <string.h>
#ifndef __GNUC__
#define __builtin_memcpy memcpy
#define __builtin_memset memset
#endif
