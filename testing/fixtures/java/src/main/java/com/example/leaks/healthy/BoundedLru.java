package com.example.leaks.healthy;

import java.util.LinkedHashMap;
import java.util.Map;

/** CONTROL: a correctly bounded LRU cache (must NOT be reported as a leak). */
public class BoundedLru<K, V> extends LinkedHashMap<K, V> {
    private final int maxEntries;

    public BoundedLru(int maxEntries) {
        super(16, 0.75f, true);
        this.maxEntries = maxEntries;
    }

    @Override
    protected boolean removeEldestEntry(Map.Entry<K, V> eldest) {
        return size() > maxEntries;
    }
}
