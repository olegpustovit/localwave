#pragma once
#include "storage.h"

// Rust releases all native snapshots (including decoded contexts) through one entry point.
typedef struct {
    char *path;
    GVariantDict *values;
    GVariant *queue, *context, *original;
    gboolean failed;
    int lock;
} Preferences;

Preferences *snapshot(Preferences *owner, gboolean writing);
void save(Preferences *owner, Preferences *edit, gboolean protection_changed);
int64_t cache_gb(Preferences *p);
