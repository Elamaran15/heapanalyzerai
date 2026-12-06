// Synthetic analysis for the mockup. Frames are top-of-stack first, exactly as the engine returns them.
// Anything that would come from a real dump (names, values) is rendered with textContent only.
"use strict";

const F = (c, m, file, line, extra = {}) => ({ c, m, file, line, ...extra });

window.MOCK = {
  dump: { name: "shop-api-2026-10-27.hprof", captured: "03:02 UTC", shallow: "678 MB", objects: "3.48 M" },
  threads: [
    {
      id: "dw3", name: "download-worker-3", pool: "download-worker", activity: "crashed",
      say: ["Was growing a ", { b: "512 MB in-memory buffer" }, " in ArchiveDownloader.readFully when memory ran out"],
      frames: [
        F("java.lang.OutOfMemoryError", "<init>", "OutOfMemoryError.java", 48, { oom: true }),
        F("java.util.Arrays", "copyOf", "Arrays.java", 3537),
        F("java.io.ByteArrayOutputStream", "ensureCapacity", "ByteArrayOutputStream.java", 100),
        F("java.io.ByteArrayOutputStream", "write", "ByteArrayOutputStream.java", 130),
        F("java.io.InputStream", "transferTo", "InputStream.java", 796),
        F("com.example.shop.files.ArchiveDownloader", "readFully", "ArchiveDownloader.java", 88, {
          culprit: true,
          locals: [
            { cls: "java.io.ByteArrayOutputStream", id: "0x7f01b8", shallow: "24 B", reach: "byte[536,870,912] via buf", reachSize: "512 MB", hot: true, guess: "buffer" },
            { cls: "jdk.internal.net.http.ResponseSubscribers$HttpResponseInputStream", id: "0x7f01a0", shallow: "56 B", reach: "", reachSize: "", guess: "in" },
          ],
        }),
        F("com.example.shop.files.ArchiveDownloader", "download", "ArchiveDownloader.java", 61, {
          locals: [{ cls: "java.net.http.HttpRequest", id: "0x7f0210", shallow: "48 B", reach: "", reachSize: "", guess: "request" }],
        }),
        F("com.example.shop.files.ExportJob", "run", "ExportJob.java", 42, {
          locals: [
            { cls: "com.example.shop.files.ExportRequest", id: "0x7f0300", shallow: "32 B", reach: "", reachSize: "" },
            { cls: "java.lang.String", id: "0x7f0318", shallow: "24 B", reach: "", reachSize: "", value: "\"arc-20931\"" },
            { cls: "java.util.ArrayList", id: "0x7f0330", shallow: "24 B", reach: "14 ArchiveEntry", reachSize: "1.1 KB" },
          ],
        }),
        F("java.util.concurrent.Executors$RunnableAdapter", "call", "Executors.java", 572),
        F("java.util.concurrent.FutureTask", "run", "FutureTask.java", 317),
        F("java.util.concurrent.ThreadPoolExecutor", "runWorker", "ThreadPoolExecutor.java", 1144),
        F("java.util.concurrent.ThreadPoolExecutor$Worker", "run", "ThreadPoolExecutor.java", 642),
        F("java.lang.Thread", "runWith", "Thread.java", 1596),
        F("java.lang.Thread", "run", "Thread.java", 1583),
      ],
    },
    {
      id: "http", name: "http-nio-8080-exec-4", also: ["http-nio-8080-exec-7"], pool: "http-nio-8080-exec", activity: "db",
      say: ["Waiting for a ", { b: "database response" }, " (PostgreSQL) in OrderRepository.findByCustomer"],
      frames: [
        F("sun.nio.ch.SocketDispatcher", "read0", null, null, { native: true }),
        F("sun.nio.ch.SocketDispatcher", "read", "SocketDispatcher.java", 47),
        F("sun.nio.ch.NioSocketImpl", "tryRead", "NioSocketImpl.java", 256),
        F("sun.nio.ch.NioSocketImpl", "read", "NioSocketImpl.java", 307),
        F("java.net.Socket$SocketInputStream", "read", "Socket.java", 1099),
        F("org.postgresql.core.VisibleBufferedInputStream", "readMore", "VisibleBufferedInputStream.java", 161),
        F("org.postgresql.core.PGStream", "receiveChar", "PGStream.java", 467),
        F("org.postgresql.core.v3.QueryExecutorImpl", "processResults", "QueryExecutorImpl.java", 2155),
        F("org.postgresql.jdbc.PgPreparedStatement", "executeQuery", "PgPreparedStatement.java", 134),
        F("com.example.shop.orders.OrderRepository", "findByCustomer", "OrderRepository.java", 57, { locals: [{ cls: "java.lang.String", id: "0x7f0800", shallow: "24 B", reach: "", reachSize: "", value: "\"c-●●●●●\" (masked)" }] }),
        F("com.example.shop.orders.OrderService", "history", "OrderService.java", 33, { locals: [{ cls: "java.util.ArrayList", id: "0x7f0810", shallow: "24 B", reach: "", reachSize: "" }] }),
        F("com.example.shop.web.OrderController", "list", "OrderController.java", 29),
        F("org.springframework.web.method.support.InvocableHandlerMethod", "doInvoke", "InvocableHandlerMethod.java", 255),
        F("org.springframework.web.servlet.DispatcherServlet", "doDispatch", "DispatcherServlet.java", 1089),
        F("org.apache.tomcat.util.threads.ThreadPoolExecutor$Worker", "run", "ThreadPoolExecutor.java", 659),
        F("java.lang.Thread", "run", "Thread.java", 1583),
      ],
    },
    {
      id: "sched", name: "scheduling-1", pool: "scheduling", activity: "sleep",
      say: ["Sleeping between runs of ", { b: "CacheWarmer.loop" }],
      frames: [
        F("java.lang.Thread", "sleep0", null, null, { native: true }),
        F("java.lang.Thread", "sleep", "Thread.java", 509),
        F("com.example.shop.jobs.CacheWarmer", "loop", "CacheWarmer.java", 25, { locals: [{ cls: "com.example.shop.jobs.WarmPlan", id: "0x7f0900", shallow: "40 B", reach: "", reachSize: "" }] }),
        F("java.lang.Thread", "run", "Thread.java", 1583),
      ],
    },
    {
      id: "dw", name: "download-worker-1", also: ["download-worker-2"], pool: "download-worker", activity: "idle",
      say: ["Idle, ", { b: "waiting for work" }, " in the download-worker pool"],
      frames: [
        F("jdk.internal.misc.Unsafe", "park", null, null, { native: true }),
        F("java.util.concurrent.locks.LockSupport", "park", "LockSupport.java", 371),
        F("java.util.concurrent.LinkedBlockingQueue", "take", "LinkedBlockingQueue.java", 435),
        F("java.util.concurrent.ThreadPoolExecutor", "getTask", "ThreadPoolExecutor.java", 1070),
        F("java.util.concurrent.ThreadPoolExecutor", "runWorker", "ThreadPoolExecutor.java", 1130),
        F("java.util.concurrent.ThreadPoolExecutor$Worker", "run", "ThreadPoolExecutor.java", 642),
        F("java.lang.Thread", "run", "Thread.java", 1583),
      ],
    },
    {
      id: "jvm", name: "Reference Handler", also: ["Finalizer", "Signal Dispatcher"], pool: "jvm", poolLabel: "JVM threads", activity: "jvm",
      say: ["JVM housekeeping threads, ", { b: "no application code" }],
      frames: [
        F("java.lang.ref.Reference", "waitForReferencePendingList", null, null, { native: true }),
        F("java.lang.ref.Reference", "processPendingReferences", "Reference.java", 246),
        F("java.lang.ref.Reference$ReferenceHandler", "run", "Reference.java", 208),
      ],
    },
  ],
  // Deterministic rules (not AI): frame prefix -> origin + fold label. First match wins.
  foldRules: [
    [/^java\.util\.concurrent\.|^java\.lang\.Thread$|^org\.apache\.tomcat\.util\.threads\./, "Thread pool plumbing"],
    [/^java\.io\.|^java\.util\.Arrays$/, "JDK stream copy"],
    [/^sun\.nio\.|^java\.net\./, "Socket read"],
    [/^org\.postgresql\./, "PostgreSQL driver"],
    [/^org\.springframework\./, "Spring MVC request handling"],
    [/^jdk\.internal\.misc|^java\.util\.concurrent\.locks/, "Thread parking"],
  ],
  appPrefix: "com.example.shop.",
};
