package com.example.leaks.repo;

/** Base class: declares the key field on the SUPERCLASS (srcindex superclass-field case). */
public abstract class Repository {
    protected final String ownerId;

    protected Repository(String ownerId) {
        this.ownerId = ownerId;
    }
}
