#include "storage.h"
#include <libsecret/secret.h>

static const SecretSchema schema = {
    .name = "com.olegpustovit.localwave.Password",
    .flags = SECRET_SCHEMA_NONE,
    .attributes = {{"service", SECRET_SCHEMA_ATTRIBUTE_STRING}, {"account", SECRET_SCHEMA_ATTRIBUTE_STRING}, {NULL, 0}}
};

static int unavailable(char **error) {
    return fail(error, "Secret Service unavailable or locked. Unlock your desktop wallet and retry.");
}

int lw_keychain_store(const char *service, const char *account, const char *secret, char **error) {
    return secret_password_store_sync(&schema, SECRET_COLLECTION_DEFAULT, "LocalWave", secret,
        NULL, NULL, "service", service, "account", account, NULL) || unavailable(error);
}

int lw_keychain_load(const char *service, const char *account, int allow_prompt, char **secret, char **error) {
    g_autoptr(GError) issue = NULL;
    g_autoptr(GHashTable) attrs = secret_attributes_build(&schema, "service", service, "account", account, NULL);
    SecretSearchFlags flags = SECRET_SEARCH_LOAD_SECRETS;
    if (allow_prompt) flags |= SECRET_SEARCH_UNLOCK;
    GList *items = secret_service_search_sync(NULL, &schema, attrs, flags, NULL, &issue);
    if (issue) return unavailable(error);
    if (!items) return 1;
    SecretValue *value = secret_item_get_secret(items->data);
    g_list_free_full(items, g_object_unref);
    if (!value) return allow_prompt ? unavailable(error) : fail(error, "Keychain access required. Rescan to authorize access.");
    size_t size;
    const char *bytes = secret_value_get(value, &size);
    if (!size) *secret = g_strdup("");
    else if (bytes && g_utf8_validate(bytes, size, NULL)) *secret = g_strndup(bytes, size);
    secret_value_unref(value);
    return *secret != NULL || fail(error, "Invalid Keychain secret data");
}

int lw_keychain_delete(const char *service, const char *account, char **error) {
    g_autoptr(GError) issue = NULL;
    secret_password_clear_sync(&schema, NULL, &issue, "service", service, "account", account, NULL);
    return !issue || unavailable(error);
}
