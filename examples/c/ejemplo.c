/*
 * Ejemplo de la API en C de ipodkit.
 *
 *   ejemplo info <raíz del iPod>
 *       Muestra el modelo, las primeras canciones y las listas.
 *   ejemplo prueba <raíz de una COPIA> <archivo.mp3>
 *       Añade la canción, la edita, la mete en una lista nueva y lo deshace todo.
 *
 * Compilar (Visual Studio, "x64 Native Tools Command Prompt"):
 *   cl /utf-8 /W4 /I include examples\c\ejemplo.c target\release\ipodkit.dll.lib
 * y tener ipodkit.dll junto al .exe o en el PATH.
 */
#include <stdio.h>
#include <string.h>
#include <windows.h>

#include "ipodkit.h"

#define CHECK(call)                                                                       \
    do {                                                                                  \
        int rc_ = (call);                                                                 \
        if (rc_ != IPODKIT_OK) {                                                          \
            fprintf(stderr, "%s falló (%d): %s\n", #call, rc_, ipodkit_last_error());     \
            return 1;                                                                     \
        }                                                                                 \
    } while (0)

static const char *or_dash(const char *s) { return s ? s : "—"; }

static int info(ipodkit_ipod *ipod) {
    char *model = NULL, *serial = NULL;
    CHECK(ipodkit_device_info(ipod, &model, &serial));
    printf("%s (serie %s), ipodkit %s\n", model, or_dash(serial), ipodkit_version());
    ipodkit_string_free(model);
    ipodkit_string_free(serial);

    bool cbk = false, db = false;
    CHECK(ipodkit_verify(ipod, &cbk, &db));
    printf("Firmas: .cbk %s, iTunesCDB %s\n", cbk ? "válida" : "NO válida", db ? "válida" : "NO válida");

    ipodkit_tracks *tracks = NULL;
    CHECK(ipodkit_list_tracks(ipod, &tracks));
    size_t n = ipodkit_tracks_count(tracks);
    printf("%zu canciones; las 5 primeras:\n", n);
    for (size_t i = 0; i < n && i < 5; i++) {
        ipodkit_track t;
        CHECK(ipodkit_tracks_get(tracks, i, &t));
        printf("  [%u] %s — %s (%s, %u) %u:%02u %s\n", t.id, or_dash(t.artist), or_dash(t.title), or_dash(t.album),
               t.year, t.length_ms / 60000, t.length_ms / 1000 % 60, or_dash(t.file_path));
    }
    ipodkit_tracks_free(tracks);

    ipodkit_playlists *lists = NULL;
    CHECK(ipodkit_list_playlists(ipod, &lists));
    printf("Listas:\n");
    for (size_t i = 0; i < ipodkit_playlists_count(lists); i++) {
        ipodkit_playlist p;
        CHECK(ipodkit_playlists_get(lists, i, &p));
        printf("  %s%s: %zu canciones%s\n", p.name, p.is_master ? " (principal)" : "", p.track_count,
               p.is_smart ? " (inteligente)" : "");
    }
    ipodkit_playlists_free(lists);
    return 0;
}

static int find_one(ipodkit_ipod *ipod, uint64_t dbid, ipodkit_tracks **list, ipodkit_track *out) {
    CHECK(ipodkit_list_tracks(ipod, list));
    for (size_t i = 0; i < ipodkit_tracks_count(*list); i++) {
        CHECK(ipodkit_tracks_get(*list, i, out));
        if (out->dbid == dbid) return 0;
    }
    fprintf(stderr, "no encuentro la canción añadida\n");
    return 1;
}

static int prueba(ipodkit_ipod *ipod, const char *mp3) {
    ipodkit_tracks *list = NULL;
    CHECK(ipodkit_list_tracks(ipod, &list));
    size_t before = ipodkit_tracks_count(list);
    ipodkit_tracks_free(list);

    ipodkit_added added;
    CHECK(ipodkit_add_track(ipod, mp3, "Prueba desde C", NULL, &added));
    printf("Añadida [%u] dbid %016llx, portada %u%s\n", added.id, (unsigned long long)added.dbid, added.artwork_id,
           added.artwork_reused ? " (reutilizada)" : "");

    ipodkit_track_edit e;
    ipodkit_track_edit_init(&e);
    e.album = "Álbum desde C";
    e.genre = "";
    e.year = 1987;
    e.track_number = 4;
    e.track_count = 9;
    CHECK(ipodkit_edit_track(ipod, added.dbid, &e));

    ipodkit_track t;
    if (find_one(ipod, added.dbid, &list, &t)) return 1;
    printf("Editada: %s — %s (%s, %u) pista %u de %u, género %s\n", or_dash(t.artist), or_dash(t.title),
           or_dash(t.album), t.year, t.track_number, t.track_count, or_dash(t.genre));
    int ok = strcmp(t.title, "Prueba desde C") == 0 && strcmp(t.album, "Álbum desde C") == 0 && t.year == 1987 &&
             t.track_number == 4 && t.track_count == 9 && t.genre == NULL;
    ipodkit_tracks_free(list);
    if (!ok) {
        fprintf(stderr, "los datos editados no coinciden\n");
        return 1;
    }

    uint64_t pl = 0;
    size_t n = 0;
    CHECK(ipodkit_playlist_create(ipod, "Lista desde C", &pl));
    CHECK(ipodkit_playlist_add_tracks(ipod, pl, &added.dbid, 1, &n));
    printf("Lista %016llx creada con %zu canción\n", (unsigned long long)pl, n);

    CHECK(ipodkit_remove_track(ipod, added.dbid));
    CHECK(ipodkit_playlist_delete(ipod, pl));
    CHECK(ipodkit_list_tracks(ipod, &list));
    size_t after = ipodkit_tracks_count(list);
    ipodkit_tracks_free(list);

    bool cbk = false, db = false;
    CHECK(ipodkit_verify(ipod, &cbk, &db));
    printf("Deshecho: %zu canciones antes y %zu después; firmas %s\n", before, after, cbk && db ? "válidas" : "NO válidas");
    return before == after && cbk && db ? 0 : 1;
}

int main(int argc, char **argv) {
    SetConsoleOutputCP(CP_UTF8);
    if (argc < 3 || (strcmp(argv[1], "prueba") == 0 && argc < 4)) {
        fprintf(stderr, "uso: ejemplo info <raíz> | ejemplo prueba <raíz de una copia> <archivo.mp3>\n");
        return 2;
    }
    ipodkit_ipod *ipod = NULL;
    if (ipodkit_open(argv[2], &ipod) != IPODKIT_OK) {
        fprintf(stderr, "no se puede abrir %s: %s\n", argv[2], ipodkit_last_error());
        return 1;
    }
    int rc = strcmp(argv[1], "prueba") == 0 ? prueba(ipod, argv[3]) : info(ipod);
    ipodkit_close(ipod);
    return rc;
}
