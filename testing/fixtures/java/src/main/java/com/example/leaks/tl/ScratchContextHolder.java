package com.example.leaks.tl;

/** GOLDEN: ThreadLocal leak. set() on pooled threads, never remove(). */
public final class ScratchContextHolder {
    private static final ThreadLocal<ScratchContext> CTX = new ThreadLocal<>();

    private ScratchContextHolder() {
    }

    public static void set(ScratchContext c) {
        CTX.set(c);
    }

    public static ScratchContext get() {
        return CTX.get();
    }
}
