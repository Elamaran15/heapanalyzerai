//! Deterministic fix guidance (FR-FIX-01), written by us: one generic fix per detector shape.

use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize, serde::Deserialize)]
pub struct FixGuidance {
    #[serde(deserialize_with = "crate::state::interned::str")]
    pub summary: crate::state::interned::Text,
    #[serde(deserialize_with = "crate::state::interned::strs")]
    pub steps: &'static [crate::state::interned::Text],
    /// Short Java examples.
    #[serde(deserialize_with = "crate::state::interned::str")]
    pub before: crate::state::interned::Text,
    #[serde(deserialize_with = "crate::state::interned::str")]
    pub after: crate::state::interned::Text,
}

pub const CRASH_SITE: FixGuidance = FixGuidance {
    summary: "Look at what the failing code was building when memory ran out, and make it work in smaller pieces.",
    steps: &[
        "Open the highlighted frame: it is the last line of your code before the allocation failed.",
        "Check how big the data it handles can get in production, not in tests.",
        "Process the data in chunks or stream it, or put a hard limit on its size.",
    ],
    before: "List<Order> all = repo.findAll();\nreport.write(all);",
    after: "try (Stream<Order> s = repo.streamAll()) {\n    s.forEach(report::write);\n}",
};

pub const FULL_BUFFERING: FixGuidance = FixGuidance {
    summary: "Stream large data instead of reading all of it into one array, and page large query results.",
    steps: &[
        "Replace readAllBytes / toByteArray on unbounded input with a copy loop or transferTo.",
        "Hand an InputStream or OutputStream to the next step instead of a byte[].",
        "For database results, set a fetch size and process rows as they arrive, or page the query.",
    ],
    before: "byte[] body = in.readAllBytes();\nout.write(body);",
    after: "in.transferTo(out); // constant memory, whatever the size",
};

pub const PER_KEY_DUPLICATION: FixGuidance = FixGuidance {
    summary: "Many objects hold the same few key values: the same data is loaded or copied once per use instead of shared.",
    steps: &[
        "Find where these objects are created and check whether they are built per request or per item.",
        "Load each distinct key once and reuse it, for example through a bounded cache keyed by the id.",
        "If the copies are needed, keep only the fields you use.",
    ],
    before: "for (Line l : lines) {\n    l.customer = customerApi.load(l.customerId);\n}",
    after: "Map<String, Customer> byId = new HashMap<>();\nfor (Line l : lines) {\n    l.customer = byId.computeIfAbsent(l.customerId, customerApi::load);\n}",
};

pub const CAPTURED_OUTER: FixGuidance = FixGuidance {
    summary: "An inner or anonymous class keeps a hidden reference (this$0) to the object that created it, so that object cannot be freed.",
    steps: &[
        "Make the inner class static, or use a lambda that does not touch the outer object's fields.",
        "Pass in only the values the inner object needs.",
        "Unregister listeners and callbacks when their owner is done.",
    ],
    before: "class Report {\n    byte[] data;\n    Runnable task = new Runnable() {\n        public void run() { log(\"done\"); }\n    };\n}",
    after: "class Report {\n    byte[] data;\n    static final Runnable TASK = () -> System.out.println(\"done\");\n}",
};

pub const STATIC_COLLECTION: FixGuidance = FixGuidance {
    summary: "A collection held in a static field only grows: nothing ever removes its entries.",
    steps: &[
        "Decide how many entries the collection really needs and how long each should live.",
        "Use a bounded cache with a maximum size or an expiry time instead of a plain map or list.",
        "Remove entries when the work they belong to finishes.",
    ],
    before: "static final Map<String, Session> SESSIONS = new HashMap<>();",
    after: "static final Map<String, Session> SESSIONS =\n    new LinkedHashMap<>(16, 0.75f, true) {\n        protected boolean removeEldestEntry(Map.Entry<String, Session> e) {\n            return size() > 10_000;\n        }\n    };",
};

pub const DUPLICATE_STRINGS: FixGuidance = FixGuidance {
    summary: "The same text is stored many times over.",
    steps: &[
        "Find the code that builds these strings (parsing, concatenation, reading files or rows).",
        "Reuse one instance for repeated values, for example with a small map or String.intern for a known, bounded set.",
        "On G1, -XX:+UseStringDeduplication can help, but fixing the source is better.",
    ],
    before: "row.status = new String(bytes, UTF_8);",
    after: "row.status = STATUSES.computeIfAbsent(new String(bytes, UTF_8), s -> s);",
};

pub const EMPTY_COLLECTIONS: FixGuidance = FixGuidance {
    summary: "Many empty collections have already allocated their storage.",
    steps: &[
        "Create collections lazily, when the first element arrives.",
        "Use List.of() / Collections.emptyMap() for values that stay empty.",
        "Size collections to what they will hold.",
    ],
    before: "this.tags = new ArrayList<>();",
    after: "this.tags = List.of(); // replace with a real list on first add",
};

pub const BOXED_PRIMITIVES: FixGuidance = FixGuidance {
    summary: "Many numbers are stored as objects (Integer, Long, ...) instead of plain values.",
    steps: &[
        "Use primitive fields and arrays (int, long, int[]) where null is not needed.",
        "For large numeric collections, store values in primitive arrays.",
    ],
    before: "List<Long> ids = new ArrayList<>();",
    after: "long[] ids = new long[count];",
};

pub const CLIENT_CHURN: FixGuidance = FixGuidance {
    summary: "A heavyweight client or factory is created again and again instead of once.",
    steps: &[
        "Create the client once (at startup or as a singleton bean) and share it; these clients are thread-safe.",
        "If each caller needs different settings, derive a configured copy from the shared instance.",
        "Close clients you create for a single use.",
    ],
    before: "String toJson(Object o) throws IOException {\n    return new ObjectMapper().writeValueAsString(o);\n}",
    after: "private static final ObjectMapper MAPPER = new ObjectMapper();\nString toJson(Object o) throws IOException {\n    return MAPPER.writeValueAsString(o);\n}",
};

pub const THREAD_LOCAL: FixGuidance = FixGuidance {
    summary: "A ThreadLocal value stays on a pooled thread after the work that set it has finished.",
    steps: &[
        "Call remove() in a finally block when the work that set the value ends.",
        "Do not keep large objects in ThreadLocals; pass them as parameters instead.",
    ],
    before: "CONTEXT.set(buildContext(request));\nhandle(request);",
    after: "CONTEXT.set(buildContext(request));\ntry {\n    handle(request);\n} finally {\n    CONTEXT.remove();\n}",
};

pub const ACCUMULATION: FixGuidance = FixGuidance {
    summary: "Something keeps adding to this and nothing removes from it.",
    steps: &[
        "Find the code that adds to this field, and the code that should remove from it.",
        "Give entries a lifetime: remove them when the work they belong to ends, or expire them after a time.",
        "If it is a cache, bound it with a maximum size.",
    ],
    before: "private final Map<String, Report> entries = new HashMap<>();",
    after: "private final Map<String, Report> entries =\n    new LinkedHashMap<>(16, 0.75f, true) {\n        protected boolean removeEldestEntry(Map.Entry<String, Report> e) {\n            return size() > 1_000;\n        }\n    };",
};

pub const UNDERFILLED: FixGuidance = FixGuidance {
    summary: "These collections reserved far more room than they use.",
    steps: &[
        "Find where they are created and give them a size close to what they will hold.",
        "For lists filled once and then kept, call trimToSize() after filling.",
        "Avoid a large initial capacity \"just in case\" for collections that stay small.",
    ],
    before: "List<Item> items = new ArrayList<>(1_000);",
    after: "List<Item> items = new ArrayList<>(expected);
// or, after filling a list you keep:
((ArrayList<Item>) items).trimToSize();",
};

pub const DEADLOCK: FixGuidance = FixGuidance {
    summary: "These threads each hold what the next one needs, so none of them can move.",
    steps: &[
        "Open each thread's stack and find where it took the lock it holds.",
        "Take locks in one fixed order everywhere, so no two threads can wait on each other.",
        "Or use tryLock with a timeout, and back off when it fails.",
    ],
    before: "a.lock(); b.lock(); // and elsewhere: b.lock(); a.lock();",
    after: "if (a.tryLock(1, SECONDS)) {\n    try {\n        if (b.tryLock(1, SECONDS)) {\n            try { work(); } finally { b.unlock(); }\n        }\n    } finally { a.unlock(); }\n}",
};

pub const CONTENTION: FixGuidance = FixGuidance {
    summary: "One thread holds a lock that many others are waiting for.",
    steps: &[
        "Open the owner's stack in the Threads view to see what it does while holding the lock.",
        "Move slow work (I/O, remote calls, big loops) out of the locked section.",
        "If readers dominate, consider a read/write lock or a concurrent collection.",
    ],
    before: "lock.lock();\ntry { result = remoteCall(); cache.put(k, result); } finally { lock.unlock(); }",
    after: "result = remoteCall();\nlock.lock();\ntry { cache.put(k, result); } finally { lock.unlock(); }",
};
