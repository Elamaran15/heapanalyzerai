package com.example.leaks.cache;

import java.util.HashMap;
import java.util.Map;

/** GOLDEN: static map growth. No size limit, no TTL, no remove(). */
public final class CatalogCache {
    public static final Map<String, CatalogEntry> ENTRIES = new HashMap<>();

    private CatalogCache() {
    }

    public static void remember(CatalogEntry s) {
        ENTRIES.put(s.getEntryId(), s);
    }
}
