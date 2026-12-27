#include "storage.h"
#include <stdlib.h>
#include <sys/syscall.h>

void lw_free_string(char *text) { free(text); }

int lw_is_main_thread(void) { return getpid() == (pid_t)syscall(SYS_gettid); }

typedef struct { char *sort, *folded, *plain; } Key;

static char *fold(const unsigned char *data, size_t len, gboolean strip) {
    g_autofree char *text = g_utf8_casefold((const char *)data, len);
    char *result = g_utf8_normalize(text, -1, strip ? G_NORMALIZE_NFD : G_NORMALIZE_NFC);
    if (strip) {
        char *out = result;
        for (char *p = result, *next; *p; p = next) {
            // Compaction can overwrite the leading byte before the next iteration.
            next = g_utf8_next_char(p);
            gunichar c = g_utf8_get_char(p);
            if (!g_unichar_ismark(c)) out += g_unichar_to_utf8(c, out);
        }
        *out = 0;
    }
    return result;
}

void *lw_collation_create(const unsigned char *bytes, size_t len) {
    Key *key = g_new(Key, 1);
    key->folded = fold(bytes, len, FALSE);
    key->plain = fold(bytes, len, TRUE);
    key->sort = g_utf8_collate_key_for_filename(key->folded, -1);
    return key;
}
int32_t lw_collation_compare(void *a, void *b) {
    return strcmp(((Key *)a)->sort, ((Key *)b)->sort);
}
int32_t lw_collation_contains(void *raw, const unsigned char *data, size_t len) {
    g_autofree char *value = fold(data, len, TRUE);
    return strstr(value, ((Key *)raw)->plain) != NULL;
}
int32_t lw_collation_contains_case_insensitive(void *raw, const unsigned char *data, size_t len) {
    g_autofree char *value = fold(data, len, FALSE);
    return strstr(value, ((Key *)raw)->folded) != NULL;
}
void lw_collation_release(void *raw) {
    Key *key = raw;
    g_free(key->sort);
    g_free(key->plain);
    g_free(key->folded);
    g_free(key);
}

char *lw_normalized_file_url(const char *path) {
    if (!path || *path != '/') return NULL;
    g_autofree char *absolute = g_canonicalize_filename(path, NULL);
    return g_filename_to_uri(absolute, NULL, NULL);
}

char *lw_file_path(const char *value) {
    g_autofree char *text = g_strdup(value);
    g_strstrip(text);
    if (*text == '/') return g_canonicalize_filename(text, NULL);
    if (*text == '~' && (!text[1] || text[1] == '/'))
        return g_canonicalize_filename(text[1] ? text + 2 : ".", g_get_home_dir());
    if (strpbrk(text, "?#")) return NULL;
    g_autofree char *host = NULL;
    g_autofree char *path = g_filename_from_uri(text, &host, NULL);
    if (!path || (host && *host && strcmp(host, "localhost"))) return NULL;
    return g_canonicalize_filename(path, NULL);
}

char *lw_app_path(unsigned int slot) {
    if (slot == 0) return g_build_filename(g_get_user_data_dir(), "localwave", NULL);
    if (slot == 1) return g_build_filename(g_get_user_cache_dir(), "localwave", NULL);
    if (slot == 2) {
        g_autofree char *path = g_strdup_printf("%s/localwave-%u", g_get_tmp_dir(), getuid());
        struct stat st;
        if ((mkdir(path, 0700) && errno != EEXIST) || lstat(path, &st) ||
            !S_ISDIR(st.st_mode) || st.st_uid != getuid() || (st.st_mode & 077)) return NULL;
        return g_steal_pointer(&path);
    }
    if (slot == 3) {
        const char *id = g_getenv("LOCALWAVE_UI_TEST_ID");
        if (!id || !g_uuid_string_is_valid(id)) return NULL;
        g_autofree char *documents = lw_app_path(0);
        return g_strdup_printf("%s/uitest-%s.sqlite", documents, id);
    }
    if (slot == 5) {
        g_autofree char *exe = g_file_read_link("/proc/self/exe", NULL);
        if (!exe) return NULL;
        g_autofree char *dir = g_path_get_dirname(exe);
        g_autofree char *local = g_build_filename(dir, "resources", NULL);
        if (g_file_test(local, G_FILE_TEST_IS_DIR)) return g_steal_pointer(&local);
        return g_canonicalize_filename("../share/localwave", dir);
    }
    return NULL;
}

int lw_cloud_identity(char **encoded, char **error) {
    (void)error;
    *encoded = NULL;
    return 1;
}
