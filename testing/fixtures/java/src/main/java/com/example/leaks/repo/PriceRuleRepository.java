package com.example.leaks.repo;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * GOLDEN: per-key duplication + captured outer this$0.
 * A new repository is built on every lookup and never evicted, and each one
 * registers an anonymous listener that captures this$0.
 */
public class PriceRuleRepository extends Repository {
    public static final List<PriceRuleRepository> ALL = new ArrayList<>();
    public static final List<Runnable> LISTENERS = new ArrayList<>();

    private final Map<String, Boolean> rules = new HashMap<>();
    private final byte[] snapshot;

    public PriceRuleRepository(String ownerId, int snapshotBytes) {
        super(ownerId);
        this.snapshot = new byte[snapshotBytes];
        rules.put("rule.a", Boolean.TRUE);
    }

    public String cacheKey() {
        return ownerId;
    }

    public void register() {
        LISTENERS.add(new Runnable() {
            @Override
            public void run() {
                rules.clear();
            }
        });
    }

    public static PriceRuleRepository lookup(String ownerId, int snapshotBytes) {
        PriceRuleRepository r = new PriceRuleRepository(ownerId, snapshotBytes);
        r.register();
        ALL.add(r);
        return r;
    }
}
