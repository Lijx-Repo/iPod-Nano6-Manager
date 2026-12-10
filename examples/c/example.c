/*
 * Example of the ipodkit C API.
 *
 *   example info <iPod root>
 *       Shows the model, the first tracks and the playlists.
 *   example test <root of a COPY> <file.mp3>
 *       Adds the track, edits it, puts it in a new playlist and then undoes everything.
 *
 * Build (Visual Studio, "x64 Native Tools Command Prompt"):
 *   cl /utf-8 /W4 /I include examples\c\example.c target\release\ipodkit.dll.lib
 * and put ipodkit.dll next to the .exe or on the PATH.
 */
#include <stdio.h>
#include <string.h>
#include <windows.h>

#include "ipodkit.h"

#define CHECK(call)                                                                       \
    do {                                                                                  \
        int rc_ = (call);                                                                 \
        if (rc_ != IPODKIT_OK) {                                                          \
            fprintf(stderr, "%s failed (%d): %s\n", #call, rc_, ipodkit_last_error());    \
            return 1;                                                                     \
        }                                                                                 \
    } while (0)

static const char *or_dash(const char *s) { return s ? s : "—"; }

static int info(ipodkit_ipod *ipod) {
    char *model = NULL, *serial = NULL;
    CHECK(ipodkit_device_info(ipod, &model, &serial));
    printf("%s (serial %s), ipodkit %s\n", model, or_dash(serial), ipodkit_version());
    ipodkit_string_free(model);
    ipodkit_string_free(serial);

    bool cbk = false, db = false;
    CHECK(ipodkit_verify(ipod, &cbk, &db));
    printf("Signatures: .cbk %s, iTunesCDB %s\n", cbk ? "valid" : "NOT valid", db ? "valid" : "NOT valid");

    ipodkit_tracks *tracks = NULL;
    CHECK(ipodkit_list_tracks(ipod, &tracks));
    size_t n = ipodkit_tracks_count(tracks);
    printf("%zu tracks; the first 5:\n", n);
    for (size_t i = 0; i < n && i < 5; i++) {
        ipodkit_track t;
        CHECK(ipodkit_tracks_get(tracks, i, &t));
        printf("  [%u] %s — %s (%s, %u) %u:%02u %s\n", t.id, or_dash(t.artist), or_dash(t.title), or_dash(t.album),
               t.year, t.length_ms / 60000, t.length_ms / 1000 % 60, or_dash(t.file_path));
    }
    ipodkit_tracks_free(tracks);

    ipodkit_playlists *lists = NULL;
    CHECK(ipodkit_list_playlists(ipod, &lists));
    printf("Playlists:\n");
    for (size_t i = 0; i < ipodkit_playlists_count(lists); i++) {
        ipodkit_playlist p;
        CHECK(ipodkit_playlists_get(lists, i, &p));
        printf("  %s%s: %zu tracks%s\n", p.name, p.is_master ? " (master)" : "", p.track_count,
               p.is_smart ? " (smart)" : "");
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
    fprintf(stderr, "cannot find the added track\n");
    return 1;
}

static int test(ipodkit_ipod *ipod, const char *mp3) {
    ipodkit_tracks *list = NULL;
    CHECK(ipodkit_list_tracks(ipod, &list));
    size_t before = ipodkit_tracks_count(list);
    ipodkit_tracks_free(list);

    ipodkit_added added;
    CHECK(ipodkit_add_track(ipod, mp3, "Test from C", NULL, &added));
    printf("Added [%u] dbid %016llx, artwork %u%s\n", added.id, (unsigned long long)added.dbid, added.artwork_id,
           added.artwork_reused ? " (reused)" : "");

    ipodkit_track_edit e;
    ipodkit_track_edit_init(&e);
    e.album = "Album from C (ü)";
    e.genre = "";
    e.year = 1987;
    e.track_number = 4;
    e.track_count = 9;
    CHECK(ipodkit_edit_track(ipod, added.dbid, &e));

    ipodkit_track t;
    if (find_one(ipod, added.dbid, &list, &t)) return 1;
    printf("Edited: %s — %s (%s, %u) track %u of %u, genre %s\n", or_dash(t.artist), or_dash(t.title),
           or_dash(t.album), t.year, t.track_number, t.track_count, or_dash(t.genre));
    int ok = strcmp(t.title, "Test from C") == 0 && strcmp(t.album, "Album from C (ü)") == 0 && t.year == 1987 &&
             t.track_number == 4 && t.track_count == 9 && t.genre == NULL;
    ipodkit_tracks_free(list);
    if (!ok) {
        fprintf(stderr, "the edited metadata does not match\n");
        return 1;
    }

    uint64_t pl = 0;
    size_t n = 0;
    CHECK(ipodkit_playlist_create(ipod, "Playlist from C", &pl));
    CHECK(ipodkit_playlist_add_tracks(ipod, pl, &added.dbid, 1, &n));
    printf("Playlist %016llx created with %zu track(s)\n", (unsigned long long)pl, n);

    CHECK(ipodkit_remove_track(ipod, added.dbid));
    CHECK(ipodkit_playlist_delete(ipod, pl));
    CHECK(ipodkit_list_tracks(ipod, &list));
    size_t after = ipodkit_tracks_count(list);
    ipodkit_tracks_free(list);

    bool cbk = false, db = false;
    CHECK(ipodkit_verify(ipod, &cbk, &db));
    printf("Undone: %zu tracks before and %zu after; signatures %s\n", before, after, cbk && db ? "valid" : "NOT valid");
    return before == after && cbk && db ? 0 : 1;
}

int main(int argc, char **argv) {
    SetConsoleOutputCP(CP_UTF8);
    if (argc < 3 || (strcmp(argv[1], "test") == 0 && argc < 4)) {
        fprintf(stderr, "usage: example info <root> | example test <root of a copy> <file.mp3>\n");
        return 2;
    }
    ipodkit_ipod *ipod = NULL;
    if (ipodkit_open(argv[2], &ipod) != IPODKIT_OK) {
        fprintf(stderr, "cannot open %s: %s\n", argv[2], ipodkit_last_error());
        return 1;
    }
    int rc = strcmp(argv[1], "test") == 0 ? test(ipod, argv[3]) : info(ipod);
    ipodkit_close(ipod);
    return rc;
}
