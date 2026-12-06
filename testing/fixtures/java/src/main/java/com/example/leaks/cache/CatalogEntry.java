package com.example.leaks.cache;

/** One cached session. entryId is unique; ownerId repeats across entries. */
public class CatalogEntry {
    private final String entryId;
    private final String ownerId;
    private final byte[] payload;

    public CatalogEntry(String entryId, String ownerId, int payloadBytes) {
        this.entryId = entryId;
        this.ownerId = ownerId;
        this.payload = new byte[payloadBytes];
    }

    public String getEntryId() {
        return entryId;
    }

    public String getOwnerId() {
        return ownerId;
    }
}
