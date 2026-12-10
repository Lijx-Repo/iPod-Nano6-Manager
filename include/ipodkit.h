/*
 * ipodkit: gestionar la música de un iPod (nano 6G y similares) sin iTunes.
 *
 * Convenciones
 * - Todos los textos van en UTF-8 terminados en NUL (también las rutas).
 * - Las funciones que pueden fallar devuelven un código IPODKIT_* (0 = IPODKIT_OK).
 *   ipodkit_last_error() da el mensaje del último error del hilo.
 * - Lo que crea la biblioteca se libera con su función *_free / ipodkit_close.
 *   Los textos de una lista (ipodkit_track, ipodkit_playlist) valen mientras la lista viva.
 * - Las canciones se identifican por su dbid (64 bits). El id (32 bits) es el número que
 *   muestran las herramientas y puede cambiar al reescribir la base de datos.
 * - Las funciones que escriben dejan la base firmada y coherente en cada llamada. Antes de
 *   desconectar el iPod hay que expulsarlo (ipodkit_eject o desde el sistema).
 * - Un ipodkit_ipod no debe usarse desde dos hilos a la vez.
 *
 * Enlazado (Windows/MSVC)
 * - Dinámico: ipodkit.dll + ipodkit.dll.lib.
 * - Estático: ipodkit.lib, definiendo IPODKIT_STATIC y añadiendo
 *   bcrypt.lib advapi32.lib kernel32.lib ntdll.lib userenv.lib ws2_32.lib dbghelp.lib
 *   synchronization.lib (lista de `cargo rustc --lib --crate-type staticlib -- --print native-static-libs`).
 */
#ifndef IPODKIT_H
#define IPODKIT_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32) && !defined(IPODKIT_STATIC)
#define IPODKIT_API __declspec(dllimport)
#else
#define IPODKIT_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* ------------------------------------------------------------------ errores */

#define IPODKIT_OK 0
#define IPODKIT_ERR_ARGUMENT 1  /* puntero NULL, texto no UTF-8, índice o número no válido */
#define IPODKIT_ERR_IO 2        /* error de lectura o escritura */
#define IPODKIT_ERR_FORMAT 3    /* datos no válidos o no soportados */
#define IPODKIT_ERR_NOT_FOUND 4 /* no existe (iPod, canción, lista…) */
#define IPODKIT_ERR_DATABASE 5  /* error de SQLite o de plist */
#define IPODKIT_ERR_DEVICE 6    /* no se ha podido expulsar o montar la unidad */
#define IPODKIT_ERR_INTERNAL 7  /* fallo interno de la biblioteca */

/* Mensaje del último error en este hilo ("" si la última llamada fue bien).
 * Vale hasta la siguiente llamada a ipodkit en el mismo hilo. No se libera. */
IPODKIT_API const char *ipodkit_last_error(void);

/* Versión de la biblioteca, p. ej. "0.1.0". No se libera. */
IPODKIT_API const char *ipodkit_version(void);

/* Libera un texto devuelto por ipodkit (admite NULL). */
IPODKIT_API void ipodkit_string_free(char *s);

/* ------------------------------------------------------------------ iPod */

typedef struct ipodkit_ipod ipodkit_ipod;

/* Abre el iPod montado en root: la carpeta que contiene iPod_Control, p. ej. "F:\\". */
IPODKIT_API int ipodkit_open(const char *root, ipodkit_ipod **out);

/* Cierra el iPod (admite NULL). No expulsa la unidad. */
IPODKIT_API void ipodkit_close(ipodkit_ipod *ipod);

/* Modelo y número de serie (este puede salir NULL). Liberar con ipodkit_string_free.
 * Cualquier puntero de salida puede ser NULL. */
IPODKIT_API int ipodkit_device_info(const ipodkit_ipod *ipod, char **model, char **serial);

/* Comprueba las firmas de la base de datos (Locations.itdb.cbk e iTunesCDB). */
IPODKIT_API int ipodkit_verify(const ipodkit_ipod *ipod, bool *cbk_ok, bool *itunesdb_ok);

/* ------------------------------------------------------------------ lotes */

/* Un lote agrupa muchas operaciones y escribe la base en el iPod una sola vez, al final.
 * Es mucho más rápido para añadir o cambiar muchas canciones, y si se cancela (o falla
 * algo antes de confirmar) el iPod queda como estaba.
 *
 *   ipodkit_batch *b;
 *   ipodkit_batch_begin(ipod, &b);
 *   const ipodkit_ipod *w = ipodkit_batch_ipod(b);
 *   ipodkit_add_track(w, ...);  ipodkit_edit_track(w, ...);  ...
 *   ipodkit_batch_commit(b);    // o ipodkit_batch_abort(b)
 *
 * El audio de las canciones nuevas se copia al iPod en el momento; el de las borradas se
 * quita al confirmar. Mientras el lote esté abierto no hay que escribir con el iPod
 * original. Tanto commit como abort cierran el lote. */
typedef struct ipodkit_batch ipodkit_batch;

IPODKIT_API int ipodkit_batch_begin(const ipodkit_ipod *ipod, ipodkit_batch **out);
/* El iPod de trabajo del lote; vale hasta cerrarlo. No se cierra con ipodkit_close. */
IPODKIT_API const ipodkit_ipod *ipodkit_batch_ipod(const ipodkit_batch *batch);
IPODKIT_API int ipodkit_batch_commit(ipodkit_batch *batch);
IPODKIT_API int ipodkit_batch_abort(ipodkit_batch *batch);

/* ------------------------------------------------------------------ canciones */

typedef struct ipodkit_track {
    uint32_t id;
    uint64_t dbid;
    /* NULL si el campo está vacío */
    const char *title;
    const char *artist;
    const char *album;
    const char *album_artist;
    const char *genre;
    const char *composer;
    const char *comment;
    const char *filetype;  /* "MP3" o "M4A" */
    const char *ipod_path; /* ":iPod_Control:Music:F01:ABCD.mp3" */
    const char *file_path; /* "F:\\iPod_Control\\Music\\F01\\ABCD.mp3" */
    uint32_t year;
    uint32_t track_number;
    uint32_t track_count;
    uint32_t disc_number;
    uint32_t disc_count;
    uint32_t length_ms;
    uint32_t bitrate_kbps;
    uint32_t sample_rate;
    uint32_t size_bytes;
    uint32_t play_count; /* las que lleva el iPod */
    uint32_t rating;     /* 0-100, 20 por estrella */
    int64_t time_added;  /* segundos Unix (UTC); 0 si no hay */
    int64_t last_played; /* segundos Unix (UTC); 0 si no hay */
    uint32_t artwork_id; /* 0 = sin portada */
    uint32_t skip_count;
    uint32_t new_plays;   /* reproducciones en el iPod desde ipodkit_mark_stats_synced */
    uint32_t new_skips;   /* saltos en el iPod desde ipodkit_mark_stats_synced */
    int64_t last_skipped; /* segundos Unix (UTC); 0 si no hay */
    uint32_t media_kind;  /* IPODKIT_MEDIA_* (otros valores: vídeo, etc.) */
} ipodkit_track;

typedef struct ipodkit_tracks ipodkit_tracks;

/* Todas las canciones del iPod. */
IPODKIT_API int ipodkit_list_tracks(const ipodkit_ipod *ipod, ipodkit_tracks **out);

/* Canciones con ese id o cuyo título contiene query (sin distinguir mayúsculas). */
IPODKIT_API int ipodkit_find_tracks(const ipodkit_ipod *ipod, const char *query, ipodkit_tracks **out);

IPODKIT_API size_t ipodkit_tracks_count(const ipodkit_tracks *list);
IPODKIT_API int ipodkit_tracks_get(const ipodkit_tracks *list, size_t index, ipodkit_track *out);
IPODKIT_API void ipodkit_tracks_free(ipodkit_tracks *list);

typedef struct ipodkit_added {
    uint32_t id;
    uint64_t dbid;
    uint32_t artwork_id; /* 0 si no tiene portada */
    bool artwork_reused; /* la portada ya estaba en el iPod */
} ipodkit_added;

#define IPODKIT_KEEP (-1)

/* Tipos de contenido (media_kind). */
#define IPODKIT_MEDIA_MUSIC 1
#define IPODKIT_MEDIA_PODCAST 4   /* menú Podcasts; agrupados por álbum (= programa) */
#define IPODKIT_MEDIA_AUDIOBOOK 8 /* menú Audiolibros */

/* Copia al iPod un MP3, AAC o Apple Lossless (.m4a/.m4b) y lo añade con los datos de sus
 * etiquetas. title y artwork_path (JPEG/PNG) son opcionales (NULL): sustituyen al título y
 * a la portada del archivo. out puede ser NULL. */
IPODKIT_API int ipodkit_add_track(const ipodkit_ipod *ipod, const char *audio_path, const char *title,
                                  const char *artwork_path, ipodkit_added *out);
/* Igual, indicando el tipo de contenido (IPODKIT_MEDIA_*); con IPODKIT_KEEP se deduce del
 * archivo (.m4b = audiolibro; si no, música). */
IPODKIT_API int ipodkit_add_track_as(const ipodkit_ipod *ipod, const char *audio_path, const char *title,
                                     const char *artwork_path, int32_t media_kind, ipodkit_added *out);

/* Cambios para ipodkit_edit_track; inicializar con ipodkit_track_edit_init.
 * Textos: NULL = no cambiar, "" = borrar (el título no se puede borrar).
 * Números: IPODKIT_KEEP = no cambiar.
 * artwork_path: NULL = no cambiar, "" = quitar la portada, ruta = nueva portada (JPEG/PNG). */
typedef struct ipodkit_track_edit {
    const char *title;
    const char *artist;
    const char *album;
    const char *album_artist;
    const char *genre;
    const char *composer;
    const char *comment;
    int32_t year;
    int32_t track_number;
    int32_t track_count;
    int32_t disc_number;
    int32_t disc_count;
    const char *artwork_path;
    int32_t media_kind; /* IPODKIT_MEDIA_* o IPODKIT_KEEP */
} ipodkit_track_edit;

IPODKIT_API void ipodkit_track_edit_init(ipodkit_track_edit *edit);

/* Cambia los datos de una canción; lo no indicado se conserva (archivo, reproducciones,
 * valoración, listas). Álbumes, artistas o portadas que se queden sin uso se borran. */
IPODKIT_API int ipodkit_edit_track(const ipodkit_ipod *ipod, uint64_t dbid, const ipodkit_track_edit *edit);

/* Quita la canción del iPod: base de datos, listas y archivo de audio. */
IPODKIT_API int ipodkit_remove_track(const ipodkit_ipod *ipod, uint64_t dbid);

/* ------------------------------------------------------------------ valoraciones y reproducciones */

/* Valoración: 0 (sin valorar), 20, 40, 60, 80 o 100 (cinco estrellas). */
IPODKIT_API int ipodkit_set_rating(const ipodkit_ipod *ipod, uint64_t dbid, uint32_t rating);
/* Fija reproducciones y saltos (p. ej. los del PC, o 0 para reiniciar); new_plays y
 * new_skips quedan a 0. */
IPODKIT_API int ipodkit_set_play_counts(const ipodkit_ipod *ipod, uint64_t dbid, uint32_t plays, uint32_t skips);
/* Da por recogidas las reproducciones y saltos nuevos (new_plays/new_skips) de todas las
 * canciones, como iTunes al sincronizar. out_count puede ser NULL. */
IPODKIT_API int ipodkit_mark_stats_synced(const ipodkit_ipod *ipod, size_t *out_count);

/* ------------------------------------------------------------------ portadas */

typedef struct ipodkit_image ipodkit_image;

/* Portada de una canción. Si no tiene, devuelve IPODKIT_OK con *out = NULL.
 * El iPod guarda varios tamaños: se elige el menor que mida al menos min_size píxeles de
 * ancho (0 = el mayor; en el nano 6G, 240x240). */
IPODKIT_API int ipodkit_track_artwork(const ipodkit_ipod *ipod, uint64_t dbid, uint32_t min_size, ipodkit_image **out);
IPODKIT_API void ipodkit_image_size(const ipodkit_image *img, uint32_t *width, uint32_t *height);
/* Píxeles RGB, 3 bytes por píxel, fila a fila sin relleno. Valen mientras viva la imagen. */
IPODKIT_API const uint8_t *ipodkit_image_rgb(const ipodkit_image *img, size_t *len);
/* La imagen en PNG; liberar con ipodkit_bytes_free(*data, *len). */
IPODKIT_API int ipodkit_image_png(const ipodkit_image *img, uint8_t **data, size_t *len);
IPODKIT_API void ipodkit_image_free(ipodkit_image *img);
IPODKIT_API void ipodkit_bytes_free(uint8_t *data, size_t len);

/* ------------------------------------------------------------------ listas */

typedef struct ipodkit_playlist {
    uint64_t id;
    const char *name;
    bool is_master; /* la lista principal (toda la biblioteca): no se puede modificar */
    bool is_smart;  /* lista inteligente: sus canciones las deciden sus reglas */
    size_t track_count;
    const uint64_t *tracks; /* track_count dbid, en orden (NULL si está vacía) */
} ipodkit_playlist;

typedef struct ipodkit_playlists ipodkit_playlists;

IPODKIT_API int ipodkit_list_playlists(const ipodkit_ipod *ipod, ipodkit_playlists **out);
IPODKIT_API size_t ipodkit_playlists_count(const ipodkit_playlists *list);
IPODKIT_API int ipodkit_playlists_get(const ipodkit_playlists *list, size_t index, ipodkit_playlist *out);
IPODKIT_API void ipodkit_playlists_free(ipodkit_playlists *list);

/* Crea una lista vacía; out_id (puede ser NULL) recibe su id. */
IPODKIT_API int ipodkit_playlist_create(const ipodkit_ipod *ipod, const char *name, uint64_t *out_id);
IPODKIT_API int ipodkit_playlist_rename(const ipodkit_ipod *ipod, uint64_t id, const char *name);
/* Borra la lista; las canciones siguen en el iPod. */
IPODKIT_API int ipodkit_playlist_delete(const ipodkit_ipod *ipod, uint64_t id);
/* Añade canciones al final (se saltan las que ya estaban). */
IPODKIT_API int ipodkit_playlist_add_tracks(const ipodkit_ipod *ipod, uint64_t id, const uint64_t *dbids,
                                            size_t count, size_t *out_added);
IPODKIT_API int ipodkit_playlist_remove_tracks(const ipodkit_ipod *ipod, uint64_t id, const uint64_t *dbids,
                                               size_t count, size_t *out_removed);

/* ------------------------------------------------------------------ listas inteligentes
 * Reglas escritas como texto ("<campo> <operación> <valor>", sin importar mayúsculas ni tildes):
 *   texto:   titulo album artista artista-album genero compositor comentario clase
 *            es | no-es | contiene | no-contiene | empieza | no-empieza | termina | no-termina
 *   números: anio pista disco bitrate frecuencia tamano(MB) bytes duracion(s) duracion-ms
 *            reproducciones saltos estrellas(0-5) valoracion(0-100)
 *            = | != | > | >= | < | <= | entre A y B | fuera-de A y B
 *   fechas:  anadida modificada escuchada saltada
 *            en-los-ultimos N dias|semanas|meses | no-en-los-ultimos ... |
 *            antes AAAA-MM-DD | despues AAAA-MM-DD | entre F y F | fuera-de F y F
 *   otras:   recopilatorio | no-recopilatorio | tipo es|no-es musica,audiolibro,podcast |
 *            en-lista <lista> | no-en-lista <lista>
 * Límite: "N canciones|minutos|horas|mb|gb [orden]", orden: azar titulo album artista genero
 *   recientes antiguas mas-escuchadas menos-escuchadas escuchadas-hace-poco
 *   escuchadas-hace-mucho mejor-valoradas peor-valoradas.
 * Las canciones se calculan al crear o cambiar la lista; ipodkit_smart_refresh las recalcula. */

IPODKIT_API int ipodkit_smart_create(const ipodkit_ipod *ipod, const char *name, const char *const *rules, size_t count,
                                     bool match_any, const char *limit, uint64_t *out_id);
IPODKIT_API int ipodkit_smart_set_rules(const ipodkit_ipod *ipod, uint64_t id, const char *const *rules, size_t count,
                                        bool match_any, const char *limit, size_t *out_count);
/* Reglas como texto, una por línea. Liberar con ipodkit_string_free. */
IPODKIT_API int ipodkit_smart_describe(const ipodkit_ipod *ipod, uint64_t id, char **out);
IPODKIT_API int ipodkit_smart_refresh(const ipodkit_ipod *ipod, size_t *out_lists);

/* ------------------------------------------------------------------ revisar y reparar */

#define IPODKIT_PROBLEM_BAD_SIGNATURE 1     /* firmas no válidas */
#define IPODKIT_PROBLEM_ORPHAN_AUDIO 2      /* audio que no es de ninguna canción (path) */
#define IPODKIT_PROBLEM_MISSING_AUDIO 3     /* canción sin su archivo (dbid, path) */
#define IPODKIT_PROBLEM_UNUSED_ARTWORK 4    /* portada que no usa ninguna canción */
#define IPODKIT_PROBLEM_BROKEN_ARTWORK 5    /* canción con una portada que no existe (dbid) */
#define IPODKIT_PROBLEM_PLAYLIST_DANGLING 6 /* lista con canciones que ya no existen */
#define IPODKIT_PROBLEM_PLAYLIST_HIDDEN 7   /* lista que el iPod no muestra */
#define IPODKIT_PROBLEM_ALBUM_COUNT 8       /* recuento de canciones de un álbum mal */
#define IPODKIT_PROBLEM_TRACK_MISMATCH 9    /* canción en una base y no en la otra (dbid) */
#define IPODKIT_PROBLEM_BROKEN_REFERENCE 10 /* referencias rotas dentro de la base */
#define IPODKIT_PROBLEM_SQLITE_CORRUPT 11   /* base SQLite dañada */

typedef struct ipodkit_problem {
    int kind;                 /* IPODKIT_PROBLEM_* */
    const char *description;  /* en español, para mostrar */
    bool fixable;             /* lo arregla ipodkit_repair sin opciones */
    bool fixable_with_option; /* lo arregla con orphans o remove_missing */
    uint64_t dbid;            /* 0 si no aplica */
    const char *path;         /* NULL si no aplica */
} ipodkit_problem;

typedef struct ipodkit_problems ipodkit_problems;

/* Revisa la biblioteca (solo lee). */
IPODKIT_API int ipodkit_check(const ipodkit_ipod *ipod, ipodkit_problems **out);
IPODKIT_API size_t ipodkit_problems_count(const ipodkit_problems *list);
IPODKIT_API int ipodkit_problems_get(const ipodkit_problems *list, size_t index, ipodkit_problem *out);
IPODKIT_API void ipodkit_problems_free(ipodkit_problems *list);

#define IPODKIT_ORPHANS_KEEP 0   /* dejar el audio huérfano */
#define IPODKIT_ORPHANS_DELETE 1 /* borrarlo */
#define IPODKIT_ORPHANS_ADOPT 2  /* añadirlo a la biblioteca (MP3/AAC) */

/* Repara lo que se pueda, todo de una vez (si algo falla, el iPod queda como estaba).
 * Siempre: firmas, portadas sin usar o rotas, listas con canciones que no existen o que
 * el iPod no muestra, recuentos de álbumes. Según opciones: audio huérfano y canciones
 * sin audio. fixed y remaining pueden ser NULL. */
IPODKIT_API int ipodkit_repair(const ipodkit_ipod *ipod, int orphans, bool remove_missing, size_t *fixed,
                               ipodkit_problems **remaining);

/* ------------------------------------------------------------------ unidad (Windows) */

/* Expulsa la unidad (p. ej. "F:\\") y espera hasta timeout_ms a que desaparezca.
 * Falla si algún programa tiene archivos abiertos en ella. */
IPODKIT_API int ipodkit_eject(const char *root, uint32_t timeout_ms);

/* Vuelve a montar una unidad expulsada sin desconectarla y espera hasta timeout_ms. */
IPODKIT_API int ipodkit_mount(const char *root, uint32_t timeout_ms);

#ifdef __cplusplus
}
#endif

#endif /* IPODKIT_H */
