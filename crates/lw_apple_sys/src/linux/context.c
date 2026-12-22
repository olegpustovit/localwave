#include "preferences.h"
#include <math.h>
#include <sqlite3.h>

// Use the application's system SQLite JSON functions, including length-aware text for U+0000.
static const char *names[] = {"library", "album", "artist", "playlist", "folder", "automatic", "selection"};

static gboolean integer(sqlite3_stmt *s, int column, int64_t *result) {
    const char *type = (const char *)sqlite3_column_text(s, column + 1);
    if (!g_strcmp0(type, "integer") && sqlite3_column_type(s, column) == SQLITE_INTEGER) {
        *result = sqlite3_column_int64(s, column);
        return TRUE;
    }
    if (!g_strcmp0(type, "real")) {
        double v = sqlite3_column_double(s, column);
        if (v >= -0x1p63 && v < 0x1p63 && v == trunc(v)) { *result = v; return TRUE; }
    }
    return FALSE;
}

static gboolean text(sqlite3_stmt *s, int column, LWBytes *out, GVariant **owner) {
    if (sqlite3_column_type(s, column) != SQLITE_TEXT ||
        g_strcmp0((const char *)sqlite3_column_text(s, column + 1), "text")) return FALSE;
    const unsigned char *data = sqlite3_column_text(s, column);
    out->len = sqlite3_column_bytes(s, column);
    *owner = g_variant_ref_sink(g_variant_new_fixed_array(G_VARIANT_TYPE_BYTE, data, out->len, 1));
    out->data = (unsigned char *)g_variant_get_data(*owner);
    return TRUE;
}

void *lw_context_decode(const unsigned char *data, size_t len, LWContext *f, char **error) {
    if (len > 64 * 1024 * 1024) { fail(error, "Playback context exceeds its memory limit"); return NULL; }
    const char *sql = "SELECT key,type,"
        "json_extract(value,'$.name'),json_type(value,'$.name'),"
        "json_extract(value,'$.artist'),json_type(value,'$.artist'),"
        "json_extract(value,'$._0'),json_type(value,'$._0'),"
        "json_extract(value,'$.id'),json_type(value,'$.id'),"
        "json_extract(value,'$.sourceID'),json_type(value,'$.sourceID'),"
        "json_extract(value,'$.pathID'),json_type(value,'$.pathID') "
        "FROM json_each(?1) WHERE json_valid(?1) AND key IN "
        "('library','album','artist','playlist','folder','automatic','selection')";
    sqlite3 *db = NULL;
    sqlite3_stmt *s = NULL;
    Preferences *strings = g_new0(Preferences, 1);
    strings->lock = -1;
    *f = (LWContext){0};
    if (!g_utf8_validate((const char *)data, len, NULL) || sqlite3_open(":memory:", &db) ||
        sqlite3_prepare_v2(db, sql, -1, &s, NULL) || sqlite3_bind_text(s, 1, (const char *)data, len, SQLITE_STATIC) ||
        sqlite3_step(s) != SQLITE_ROW || strcmp((const char *)sqlite3_column_text(s, 1), "object")) goto invalid;
    const char *key = (const char *)sqlite3_column_text(s, 0);
    while (strcmp(key, names[f->kind])) ++f->kind;
    if (f->kind) {
        int column = f->kind == 1 || f->kind == 3 || f->kind == 4 ? 2 : 6;
        if (!text(s, column, &f->name, &strings->queue)) goto invalid;
    }
    if (f->kind == 1 && !text(s, 4, &f->artist, &strings->context)) goto invalid;
    if (f->kind == 3 && !integer(s, 8, &f->id)) goto invalid;
    if (f->kind == 4) {
        if (!integer(s, 10, &f->id)) goto invalid;
        f->has_path = sqlite3_column_type(s, 12) != SQLITE_NULL;
        if (f->has_path && !integer(s, 12, &f->path)) goto invalid;
    }
    if (sqlite3_step(s) == SQLITE_DONE) {
        sqlite3_finalize(s);
        sqlite3_close(db);
        return strings;
    }
invalid:
    sqlite3_finalize(s);
    sqlite3_close(db);
    lw_preferences_release(strings);
    fail(error, "Invalid Swift playback context");
    return NULL;
}

int lw_context_encode(const LWContext *f, LWBytes *out, char **error) {
    const size_t max = (64 * 1024 * 1024 - 1024) / 6;
    if (f->kind < 0 || f->kind > 6 || f->name.len > max || f->artist.len > max - f->name.len)
        return fail(error, "Playback context exceeds its memory limit");
    const char *sql = "SELECT json_object(?1, json(CASE ?2 WHEN 0 THEN json_object() "
        "WHEN 1 THEN json_object('name',?3,'artist',?4) WHEN 3 THEN json_object('id',?5,'name',?3) "
        "WHEN 4 THEN CASE WHEN ?6 IS NULL THEN json_object('sourceID',?5,'name',?3) "
        "ELSE json_object('sourceID',?5,'pathID',?6,'name',?3) END ELSE json_object('_0',?3) END))";
    sqlite3 *db = NULL;
    sqlite3_stmt *s = NULL;
    int ok = !sqlite3_open(":memory:", &db) && !sqlite3_prepare_v2(db, sql, -1, &s, NULL) &&
        !sqlite3_bind_text(s, 1, names[f->kind], -1, SQLITE_STATIC) && !sqlite3_bind_int(s, 2, f->kind) &&
        !sqlite3_bind_text(s, 3, (char *)f->name.data, f->name.len, SQLITE_STATIC) &&
        !sqlite3_bind_text(s, 4, (char *)f->artist.data, f->artist.len, SQLITE_STATIC) &&
        !sqlite3_bind_int64(s, 5, f->id) && (!f->has_path || !sqlite3_bind_int64(s, 6, f->path)) &&
        sqlite3_step(s) == SQLITE_ROW;
    if (ok) {
        out->len = sqlite3_column_bytes(s, 0);
        out->data = g_memdup2(sqlite3_column_text(s, 0), out->len);
    }
    sqlite3_finalize(s);
    sqlite3_close(db);
    return ok || fail(error, "Could not encode playback context");
}
