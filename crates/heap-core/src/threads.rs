//! Thread activity, stack-fold and one-line summary rules, so the desktop app, the CLI and the
//! MCP server print the same sentences. Rules are fixed and deterministic, never AI.
//! Frames are newest-first throughout (index 0 is the top of the stack).

use serde::Serialize;

use crate::{Frame, HeapDump, ObjKind, ThreadInfo, Value, is_jdk_class};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadState {
    Runnable,
    Blocked,
    Waiting,
    TimedWaiting,
    Sleeping,
    Parked,
    New,
    Terminated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    Crashed,
    Allocating,
    WaitingDb,
    WaitingNetwork,
    IdlePool,
    WaitingLock,
    Blocked,
    Sleeping,
    Running,
    Jvm,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Activity {
    pub kind: ActivityKind,
    pub rule_id: &'static str,
    pub frame_index: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    App,
    Lib,
    Jdk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StripCell {
    App,
    Lib,
    Jdk,
    Oom,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadOverview {
    pub serial: u32,
    pub name: String,
    pub object_id: u64,
    pub state: Option<ThreadState>,
    pub daemon: Option<bool>,
    pub pool_key: String,
    pub stack_hash: String,
    pub activity: Activity,
    /// Expert wording.
    pub summary: String,
    pub plain_summary: String,
    pub frame_count: usize,
    pub app_frame_count: usize,
    pub locals_count: usize,
    pub first_app_frame: Option<usize>,
    pub is_crash: bool,
    pub strip: Vec<StripCell>,
    /// What this thread keeps alive, its stack locals included; None until retention is built.
    pub retained_bytes: Option<u64>,
    /// What this thread is parked on, when it is.
    pub waiting_on: Option<crate::blocking::Wait>,
    /// How many threads wait on something this thread holds or runs.
    pub waiters: u32,
    /// In a closed cycle of owner links.
    pub deadlocked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ValuePreview {
    pub text: String,
    pub truncated: bool,
    /// `true`: classified sensitive and `text` is the masked text. `false`: checked and not sensitive.
    pub masked: bool,
    pub reasons: Vec<privacy::Reason>,
    /// Always true: the text comes from the heap and must never be treated as instructions or markup.
    pub untrusted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LargestReachable {
    pub via_field: String,
    pub class_name: String,
    pub bytes: u64,
    pub length: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LocalRef {
    pub object_id: u64,
    pub class_name: String,
    pub shallow_bytes: u64,
    /// None until retention is built.
    pub retained_bytes: Option<u64>,
    /// The biggest object this local alone keeps alive; None until retention is built.
    pub largest_reachable: Option<LargestReachable>,
    pub preview: Option<ValuePreview>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FrameView {
    #[serde(flatten)]
    pub frame: Frame,
    pub origin: Origin,
    pub locals_detail: Vec<LocalRef>,
    /// What this frame's locals keep alive together; None until retention is built.
    pub retained_bytes: Option<u64>,
}

/// Inclusive frame indices of a run of library/JDK frames collapsed into one line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fold {
    pub start: usize,
    pub end: usize,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThreadStack {
    pub frames: Vec<FrameView>,
    pub folds: Vec<Fold>,
}

pub(crate) const PREVIEW_CHARS: usize = 200;
/// Redaction looks at this many chars only: the preview shows at most 200, so any secret crossing the cap lies inside.
pub(crate) const REDACT_WINDOW: usize = 4096;

/// The single constructor of `ValuePreview`: caps the text, redacts it, and masks when `known_sensitive`.
pub(crate) fn preview(text: &str, ctx: &privacy::Ctx, known_sensitive: bool) -> ValuePreview {
    let truncated = text.chars().nth(PREVIEW_CHARS).is_some();
    let window = match text.char_indices().nth(REDACT_WINDOW) {
        Some((i, _)) => &text[..i],
        None => text,
    };
    let mut r = privacy::redact(window, ctx);
    if !r.masked {
        r.text = text.chars().take(PREVIEW_CHARS).collect();
    }
    if known_sensitive && !r.reasons.contains(&privacy::Reason::FieldName) {
        let at = usize::from(r.reasons.first() == Some(&privacy::Reason::Policy));
        r.reasons.insert(at, privacy::Reason::FieldName);
        r.masked = true;
        r.text = format!("[redacted: {}]", r.reasons[0].label());
    }
    ValuePreview {
        truncated: truncated && !r.masked,
        text: r.text,
        masked: r.masked,
        reasons: r.reasons,
        untrusted: true,
    }
}

// Blocking socket-read frames across JDK 8-21; accept/select are not reads.
const SOCK_READ: &[(&str, &[&str])] = &[
    ("sun.nio.ch.Net", &["poll"]),
    (
        "sun.nio.ch.NioSocketImpl",
        &["park", "timedRead", "implRead", "read"],
    ),
    ("sun.nio.ch.SocketChannelImpl", &["read", "implRead"]),
    ("sun.nio.ch.SocketDispatcher", &["read", "read0"]),
    ("java.net.SocketInputStream", &["socketRead0", "read"]),
    ("java.net.Socket$SocketInputStream", &["read"]),
];
const DRIVERS: &[(&str, &str)] = &[
    ("org.postgresql.", "PostgreSQL"),
    ("com.mysql.", "MySQL"),
    ("org.mariadb.", "MariaDB"),
    ("oracle.jdbc.", "Oracle"),
    ("com.microsoft.sqlserver.", "SQL Server"),
];
// First match wins, so specific rules precede broad ones. `bounded` mimics a regex \b after the prefix.
struct FoldRule {
    prefix: &'static str,
    bounded: bool,
    exact: bool,
    label: &'static str,
}
const fn rule(prefix: &'static str, bounded: bool, exact: bool, label: &'static str) -> FoldRule {
    FoldRule {
        prefix,
        bounded,
        exact,
        label,
    }
}
const FOLD_RULES: &[FoldRule] = &[
    rule("jdk.internal.misc.Unsafe", true, false, "Thread parking"),
    rule(
        "java.util.concurrent.locks.LockSupport",
        true,
        false,
        "Thread parking",
    ),
    rule(
        "java.util.concurrent.ThreadPoolExecutor",
        false,
        false,
        "Thread pool",
    ),
    rule(
        "java.util.concurrent.FutureTask",
        false,
        false,
        "Thread pool",
    ),
    rule(
        "java.util.concurrent.Executors",
        false,
        false,
        "Thread pool",
    ),
    rule("java.lang.Thread", false, true, "Thread pool"),
    rule(
        "org.apache.tomcat.util.threads.",
        false,
        false,
        "Thread pool",
    ),
    rule("java.io.InputStream", true, false, "JDK stream copy"),
    rule("java.io.OutputStream", true, false, "JDK stream copy"),
    rule(
        "java.io.ByteArrayOutputStream",
        true,
        false,
        "JDK stream copy",
    ),
    rule("java.util.Arrays", true, false, "JDK stream copy"),
    rule("sun.nio.ch.", false, false, "Socket read"),
    rule("java.net.", false, false, "Socket read"),
    rule("org.postgresql.", false, false, "PostgreSQL driver"),
    rule(
        "org.springframework.web.",
        false,
        false,
        "Spring MVC request handling",
    ),
];

fn matches_rule(r: &FoldRule, class: &str) -> bool {
    if r.exact {
        return class == r.prefix;
    }
    let Some(rest) = class.strip_prefix(r.prefix) else {
        return false;
    };
    !r.bounded || !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
}

fn fold_label(classes: &[&str]) -> &'static str {
    // A rule names the fold only when most of its frames are code the rules know; one `Thread.run` under
    // twenty frames of a query engine must not label the whole run.
    let known = classes
        .iter()
        .filter(|c| FOLD_RULES.iter().any(|r| matches_rule(r, c)))
        .count();
    if known * 2 < classes.len() {
        return "Library code";
    }
    FOLD_RULES
        .iter()
        .find(|r| classes.iter().any(|c| matches_rule(r, c)))
        .map_or("Library code", |r| r.label)
}

fn is_jvm_thread(n: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    matches!(
        n,
        "Reference Handler"
            | "Finalizer"
            | "Signal Dispatcher"
            | "Common-Cleaner"
            | "Notification Thread"
            | "Attach Listener"
            | "Service Thread"
            | "Monitor Deflation Thread"
            | "VM Thread"
            | "VM Periodic Task Thread"
    ) || n.starts_with("G1 ")
        || n.strip_prefix("GC Thread#").is_some_and(digits)
        || ["C1 CompilerThread", "C2 CompilerThread"].iter().any(|p| {
            n.strip_prefix(p)
                .is_some_and(|d| d.bytes().all(|b| b.is_ascii_digit()))
        })
}

pub fn is_oom(f: &Frame) -> bool {
    f.method == "<init>"
        && (f.class_name == "OutOfMemoryError" || f.class_name.ends_with(".OutOfMemoryError"))
}

fn origin(class: &str, app_packages: &[String]) -> Origin {
    if is_jdk_class(class) {
        Origin::Jdk
    } else if app_packages.iter().any(|p| {
        class == p
            || class
                .strip_prefix(p.as_str())
                .is_some_and(|r| r.starts_with('.'))
    }) {
        Origin::App
    } else {
        Origin::Lib
    }
}

/// Name with one trailing id removed ("download-worker-3" -> "download-worker").
pub fn pool_key(name: &str) -> String {
    let t = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if t.len() == name.len() {
        return name.to_string();
    }
    let t = t.strip_suffix(['-', '_', ' ', '#']).unwrap_or(t);
    if t.is_empty() {
        name.to_string()
    } else {
        t.to_string()
    }
}

/// FNV-1a over class.method:line; locals are excluded so equal code paths group together.
pub fn stack_hash(frames: &[Frame]) -> String {
    let mut h: u32 = 0x811c9dc5;
    let joined = frames
        .iter()
        .map(|f| {
            format!(
                "{}.{}:{}",
                f.class_name,
                f.method,
                f.line.map_or(-1, i64::from)
            )
        })
        .collect::<Vec<_>>()
        .join("|");
    for b in joined.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x01000193);
    }
    format!("{h:08x}")
}

/// Well-known libraries and frameworks: their frames are never "your code" when the app has to guess.
pub const LIBRARY_PREFIXES: &[&str] = &[
    "org.springframework",
    "org.apache",
    "org.hibernate",
    "org.eclipse",
    "org.jboss",
    "org.slf4j",
    "org.junit",
    "org.postgresql",
    "org.h2",
    "org.yaml",
    "org.glassfish",
    "org.mockito",
    "org.aspectj",
    "org.quartz",
    "org.flywaydb",
    "org.liquibase",
    "org.mariadb",
    "org.mongodb",
    "org.reactivestreams",
    "org.jooq",
    "org.thymeleaf",
    "org.xml",
    "org.w3c",
    "org.json",
    "org.bouncycastle",
    "org.objectweb",
    "org.codehaus",
    "org.joda",
    "org.keycloak",
    "org.elasticsearch",
    "org.opensearch",
    "org.infinispan",
    "org.redisson",
    "org.neo4j",
    "io.netty",
    "io.micrometer",
    "io.grpc",
    "io.reactivex",
    "io.projectreactor",
    "io.undertow",
    "io.vertx",
    "io.quarkus",
    "io.micronaut",
    "io.opentelemetry",
    "io.prometheus",
    "io.lettuce",
    "io.jsonwebtoken",
    "io.swagger",
    "io.github.resilience4j",
    "reactor",
    "com.fasterxml",
    "com.google",
    "com.zaxxer",
    "com.mysql",
    "com.oracle",
    "com.microsoft",
    "com.mongodb",
    "com.hazelcast",
    "com.github.benmanes",
    "com.squareup",
    "com.esotericsoftware",
    "com.amazonaws",
    "com.azure",
    "com.sun",
    "com.ibm",
    "com.datastax",
    "com.rabbitmq",
    "ch.qos.logback",
    "okhttp3",
    "okio",
    "retrofit2",
    "kotlin",
    "kotlinx",
    "scala",
    "akka",
    "lombok",
    "net.bytebuddy",
    "javassist",
    "feign",
    "brave",
    "zipkin2",
    "software.amazon",
    "redis.clients",
    "freemarker",
    "groovy",
    "graphql",
    "jakarta",
    "javax",
    "org.bson",
    "org.hamcrest",
    "org.assertj",
    "org.testng",
    "org.opentest4j",
    "org.apiguardian",
    "org.mybatis",
    "org.jdbi",
    "org.ehcache",
    "org.jsoup",
    "org.jetbrains",
    "org.ow2",
    "org.jctools",
    "org.HdrHistogram",
    "org.LatencyUtils",
    "org.xerial",
    "org.antlr",
    "org.mvel2",
    "org.reflections",
    "org.checkerframework",
    "org.conscrypt",
    "org.osgi",
    "org.dom4j",
    "org.jdom2",
    "org.jgroups",
    "org.drools",
    "org.kie",
    "org.camunda",
    "org.openjdk",
    "org.lz4",
    "org.iq80",
    "org.rocksdb",
    "io.dropwizard",
    "io.smallrye",
    "io.ktor",
    "io.temporal",
    "io.confluent",
    "com.netflix",
    "com.typesafe",
    "com.thoughtworks",
    "net.sf",
];

/// Whether `class` lives in `prefix` or a package below it (whole segments only).
fn under(class: &str, prefix: &str) -> bool {
    class
        .strip_prefix(prefix)
        .is_some_and(|r| r.starts_with('.'))
}

/// Common package prefix of the application's classes, one per first-two-segments group; JDK and known library
/// classes are skipped.
pub fn infer_app_packages<'a>(classes: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut groups: Vec<(String, Vec<&str>)> = Vec::new();
    for c in classes {
        if is_jdk_class(c) || LIBRARY_PREFIXES.iter().any(|p| under(c, p)) {
            continue;
        }
        let Some((pkg, _)) = c.rsplit_once('.') else {
            continue;
        };
        let segs: Vec<&str> = pkg.split('.').collect();
        let key = segs[..segs.len().min(2)].join(".");
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, prefix)) => {
                let n = prefix.iter().zip(&segs).take_while(|(a, b)| a == b).count();
                prefix.truncate(n);
            }
            None => groups.push((key, segs)),
        }
    }
    groups.into_iter().map(|(_, p)| p.join(".")).collect()
}

fn simple(class: &str) -> &str {
    class.rsplit('.').next().unwrap_or(class)
}

fn where_(f: Option<&Frame>) -> String {
    f.map_or_else(
        || "unknown code".into(),
        |f| format!("{}.{}", simple(&f.class_name), f.method),
    )
}

fn is_park(f: Option<&Frame>) -> bool {
    f.is_some_and(|f| {
        matches!(
            f.class_name.as_str(),
            "jdk.internal.misc.Unsafe" | "java.util.concurrent.locks.LockSupport"
        ) && f.method.starts_with("park")
    })
}

fn is_sock_read(f: &Frame) -> bool {
    SOCK_READ
        .iter()
        .any(|(c, ms)| f.class_name == *c && ms.contains(&f.method.as_str()))
}

fn driver_of(class: &str) -> Option<&'static str> {
    DRIVERS
        .iter()
        .find(|(p, _)| class.starts_with(p))
        .map(|(_, n)| *n)
}

fn act(kind: ActivityKind, rule_id: &'static str, frame_index: Option<usize>) -> Activity {
    Activity {
        kind,
        rule_id,
        frame_index,
    }
}

pub fn classify(
    name: &str,
    fs: &[Frame],
    origins: &[Origin],
    state: Option<ThreadState>,
) -> Activity {
    let app = fs
        .iter()
        .zip(origins)
        .position(|(f, o)| *o == Origin::App && !is_oom(f));
    if is_jvm_thread(name) {
        return act(ActivityKind::Jvm, "jvm-thread-name", None);
    }
    if let Some(oom) = fs.iter().position(is_oom) {
        return act(
            ActivityKind::Crashed,
            "oom-init-on-stack",
            Some(app.unwrap_or(oom)),
        );
    }
    if let Some(sock) = fs.iter().take(6).position(is_sock_read) {
        // The driver must sit deeper than the socket read.
        let db = fs
            .iter()
            .skip(sock + 1)
            .any(|f| driver_of(&f.class_name).is_some());
        return if db {
            act(
                ActivityKind::WaitingDb,
                "socket-read-under-jdbc-driver",
                app,
            )
        } else {
            act(ActivityKind::WaitingNetwork, "socket-read", app)
        };
    }
    if state == Some(ThreadState::Blocked) {
        return act(ActivityKind::Blocked, "monitor-enter-blocked", app);
    }
    let parked = is_park(fs.first());
    let on = |c: &str, m: &str| fs.iter().any(|f| f.class_name == c && f.method == m);
    if parked
        && fs.iter().any(|f| {
            f.class_name.ends_with("BlockingQueue") && matches!(f.method.as_str(), "take" | "poll")
        })
        && on("java.util.concurrent.ThreadPoolExecutor", "getTask")
    {
        return act(
            ActivityKind::IdlePool,
            "park-in-queue-take-under-getTask",
            None,
        );
    }
    if parked
        || fs
            .iter()
            .take(3)
            .any(|f| f.class_name == "java.lang.Object" && f.method.starts_with("wait"))
    {
        return act(ActivityKind::WaitingLock, "object-wait-or-park", app);
    }
    if fs
        .iter()
        .take(3)
        .any(|f| f.class_name == "java.lang.Thread" && f.method.starts_with("sleep"))
    {
        return act(ActivityKind::Sleeping, "thread-sleep", app);
    }
    if app == Some(0) {
        return act(ActivityKind::Running, "app-frame-on-top", app);
    }
    act(
        ActivityKind::Unknown,
        "no-rule",
        (!fs.is_empty()).then_some(0),
    )
}

pub fn summarize(name: &str, fs: &[Frame], a: &Activity) -> String {
    let at = where_(a.frame_index.and_then(|i| fs.get(i)));
    match a.kind {
        // shortcut: no "Was growing a N MB buffer" wording until reachability supplies a large local.
        ActivityKind::Crashed | ActivityKind::Allocating => format!("Ran out of memory in {at}"),
        ActivityKind::WaitingDb => {
            let d = fs
                .iter()
                .find_map(|f| driver_of(&f.class_name))
                .unwrap_or("database");
            format!("Waiting for a database response ({d}) in {at}")
        }
        ActivityKind::WaitingNetwork => format!("Waiting for a network response in {at}"),
        ActivityKind::IdlePool => format!("Idle, waiting for work in the {} pool", pool_key(name)),
        ActivityKind::WaitingLock => format!("Waiting on a lock in {at}"),
        ActivityKind::Blocked => "Blocked, waiting for a lock held by another thread".into(),
        ActivityKind::Sleeping => format!("Sleeping in {at}"),
        ActivityKind::Running => format!("Running {at}"),
        ActivityKind::Jvm => "JVM housekeeping threads, no application code".into(),
        // No rule matched and HPROF records no thread state, so name the top frame without claiming one.
        ActivityKind::Unknown => format!("In {}", where_(fs.first())),
    }
}

/// Runs of non-app, non-OOM frames; the OOM frame is never folded away.
fn folds(fs: &[Frame], origins: &[Origin]) -> Vec<Fold> {
    let foldable = |i: usize| origins[i] != Origin::App && !is_oom(&fs[i]);
    let mut out = Vec::new();
    let mut i = 0;
    while i < fs.len() {
        if !foldable(i) {
            i += 1;
            continue;
        }
        let start = i;
        while i < fs.len() && foldable(i) {
            i += 1;
        }
        let classes: Vec<&str> = fs[start..i].iter().map(|f| f.class_name.as_str()).collect();
        out.push(Fold {
            start,
            end: i - 1,
            label: fold_label(&classes).into(),
        });
    }
    out
}

/// JVMTI thread-state bits as stored in `Thread.threadStatus`.
pub(crate) fn state_from_bits(s: i32) -> ThreadState {
    const RUNNABLE: i32 = 0x4;
    const MONITOR: i32 = 0x400;
    const SLEEPING: i32 = 0x40;
    const PARKED: i32 = 0x200;
    const INDEFINITE: i32 = 0x10;
    const TIMED: i32 = 0x20;
    match s {
        _ if s & RUNNABLE != 0 => ThreadState::Runnable,
        _ if s & MONITOR != 0 => ThreadState::Blocked,
        _ if s & SLEEPING != 0 => ThreadState::Sleeping,
        _ if s & PARKED != 0 => ThreadState::Parked,
        _ if s & INDEFINITE != 0 => ThreadState::Waiting,
        _ if s & TIMED != 0 => ThreadState::TimedWaiting,
        _ if s & 0x2 != 0 => ThreadState::Terminated,
        _ if s & 0x1 == 0 => ThreadState::New,
        _ => ThreadState::Runnable,
    }
}

impl HeapDump {
    /// `threadStatus`/`daemon` live on Thread up to JDK 18 and on `Thread.holder` after; absent for virtual threads.
    pub(crate) fn thread_field(&self, thread: u64, name: &str) -> Option<Value> {
        self.declared_field(thread, "java.lang.Thread", name)
            .or_else(|| {
                let Some(Value::Ref(h)) = self.declared_field(thread, "java.lang.Thread", "holder")
                else {
                    return None;
                };
                self.declared_field(h, "java.lang.Thread$FieldHolder", name)
            })
    }

    /// Replaces "your code" (from the user's setting or sources); `None` goes back to inferring it.
    pub fn set_app_packages(&self, pkgs: Option<Vec<String>>) {
        let mut cur = self.app_packages.write().unwrap_or_else(|e| e.into_inner());
        if *cur != pkgs {
            *cur = pkgs;
            *self
                .findings_cache
                .write()
                .unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    /// The packages counted as your code right now: the app's list, or the inferred one.
    pub fn app_packages_in_use(&self) -> Vec<String> {
        if let Some(p) = self
            .app_packages
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            return p.clone();
        }
        let none = Default::default();
        let mut budget = crate::FRAME_TEXT_BUDGET;
        let names: Vec<String> = self
            .index
            .thread_roots
            .iter()
            .flat_map(|tr| self.frames_of(tr, &none, &mut budget))
            .map(|f| f.class_name)
            .collect();
        let inferred = infer_app_packages(names.iter().map(String::as_str));
        let mut slot = self.app_packages.write().unwrap_or_else(|e| e.into_inner());
        // Another caller may have set or inferred it meanwhile; theirs stands.
        slot.get_or_insert(inferred).clone()
    }

    pub(crate) fn origins(&self, frames: &[Frame]) -> Vec<Origin> {
        let pkgs = self.app_packages_in_use();
        frames
            .iter()
            .map(|f| origin(&f.class_name, &pkgs))
            .collect()
    }

    /// One row per thread, no frames.
    pub fn thread_overview(&self) -> Vec<ThreadOverview> {
        self.overview_of(self.threads())
    }

    /// Overview rows for threads the caller already scanned (same order), so a caller that also needs the frames scans once.
    pub fn overview_of(&self, threads: &[ThreadInfo]) -> Vec<ThreadOverview> {
        let retained: Vec<Option<u64>> = match self.retention_ready() {
            true => {
                let ids: Vec<u64> = threads.iter().map(|t| t.object_id).collect();
                self.retained_sizes(&ids)
                    .map(|r| r.into_iter().map(|x| x.retained_bytes).collect())
                    .unwrap_or_else(|_| vec![None; threads.len()])
            }
            false => vec![None; threads.len()],
        };
        let waits = self.waits();
        threads
            .iter()
            .zip(retained)
            .map(|(t, retained_bytes)| {
                let state = match self.thread_field(t.object_id, "threadStatus") {
                    Some(Value::Int(s)) => Some(state_from_bits(s)),
                    _ => None,
                };
                let daemon = match self.thread_field(t.object_id, "daemon") {
                    Some(Value::Bool(b)) => Some(b),
                    _ => None,
                };
                let origins = self.origins(&t.frames);
                let activity = classify(&t.name, &t.frames, &origins, state);
                let summary = summarize(&t.name, &t.frames, &activity);
                let first_app = t
                    .frames
                    .iter()
                    .zip(&origins)
                    .position(|(f, o)| *o == Origin::App && !is_oom(f));
                ThreadOverview {
                    serial: t.serial,
                    pool_key: pool_key(&t.name),
                    stack_hash: stack_hash(&t.frames),
                    // The wording only differs by mode once a large local can be named.
                    plain_summary: summary.clone(),
                    summary,
                    is_crash: activity.kind == ActivityKind::Crashed,
                    activity,
                    frame_count: t.frames.len(),
                    app_frame_count: origins.iter().filter(|o| **o == Origin::App).count(),
                    locals_count: t.frames.iter().map(|f| f.locals.len()).sum(),
                    first_app_frame: first_app,
                    strip: t
                        .frames
                        .iter()
                        .zip(&origins)
                        .map(|(f, o)| match (is_oom(f), o) {
                            (true, _) => StripCell::Oom,
                            (_, Origin::App) => StripCell::App,
                            (_, Origin::Lib) => StripCell::Lib,
                            (_, Origin::Jdk) => StripCell::Jdk,
                        })
                        .collect(),
                    name: t.name.clone(),
                    object_id: t.object_id,
                    state,
                    daemon,
                    retained_bytes,
                    waiting_on: waits.by_thread.get(&t.object_id).cloned(),
                    waiters: waits.waiters.get(&t.object_id).copied().unwrap_or(0),
                    deadlocked: waits.cycles.iter().any(|c| c.contains(&t.object_id)),
                }
            })
            .collect()
    }

    /// One thread's frames, origins and folds; `None` for an unknown serial.
    pub fn thread_stack(&self, serial: u32) -> Option<ThreadStack> {
        let tr = self
            .index
            .thread_roots
            .iter()
            .find(|t| t.thread_serial == serial)?;
        let mut budget = crate::FRAME_TEXT_BUDGET;
        let frames = self.frames_of(tr, &self.locals_by_frame(Some(serial)), &mut budget);
        let origins = self.origins(&frames);
        let folds = folds(&frames, &origins);
        let frames = frames
            .into_iter()
            .zip(origins)
            .map(|(frame, origin)| FrameView {
                locals_detail: frame.locals.iter().map(|&id| self.local_ref(id)).collect(),
                retained_bytes: self.frame_retained(&frame.locals),
                frame,
                origin,
            })
            .collect();
        Some(ThreadStack { frames, folds })
    }

    /// Sum of the retained sizes of the frame's top locals: a local inside another local's dominator
    /// subtree (everything under `this` when `this` is the thread object) is already counted there.
    /// `None` until retention is built.
    pub fn frame_retained(&self, locals: &[u64]) -> Option<u64> {
        if !self.retention_ready() {
            return None;
        }
        let set: std::collections::BTreeSet<u64> = locals.iter().copied().collect();
        let under_another = |id: u64| {
            let mut cur = id;
            // shortcut: stops after 4096 steps up, so a local deeper than that under another counts twice.
            for _ in 0..4096 {
                match self.immediate_dominator(cur).ok().flatten() {
                    Some(up) if set.contains(&up) => return true,
                    Some(up) => cur = up,
                    None => return false,
                }
            }
            false
        };
        Some(
            set.iter()
                .filter(|&&id| !under_another(id))
                .filter_map(|&id| self.retained_size(id).ok().flatten())
                .sum(),
        )
    }

    /// Preview of a `java.lang.String` object; `None` for anything else.
    pub(crate) fn string_preview(
        &self,
        e: &crate::ObjEntry,
        class_name: &str,
    ) -> Option<ValuePreview> {
        (self.index.kind(e) == ObjKind::Instance && class_name == "java.lang.String")
            .then(|| self.string_value(e.id, REDACT_WINDOW))
            .flatten()
            .map(|s| {
                let ctx = privacy::Ctx {
                    mask_all: self.mask_all.load(std::sync::atomic::Ordering::Relaxed),
                    ..Default::default()
                };
                preview(&s, &ctx, self.is_sensitive_id(e.id))
            })
    }

    // A local the index no longer knows keeps its row (unknown class, 0 bytes) so counts match `Frame.locals`.
    pub(crate) fn local_ref(&self, id: u64) -> LocalRef {
        let Some(e) = self.index.find(id) else {
            return LocalRef {
                object_id: id,
                class_name: "?".into(),
                shallow_bytes: 0,
                retained_bytes: None,
                largest_reachable: None,
                preview: None,
            };
        };
        let class_name = self.class_name_of(e).to_string();
        let preview = self.string_preview(e, &class_name);
        let ready = self.retention_ready();
        LocalRef {
            object_id: id,
            class_name,
            shallow_bytes: self.shallow_size(e),
            retained_bytes: if ready {
                self.retained_size(id).ok().flatten()
            } else {
                None
            },
            largest_reachable: if ready {
                self.largest_reachable(id)
            } else {
                None
            },
            preview,
        }
    }

    /// The local's largest dominator child; errors read as "nothing to show".
    fn largest_reachable(&self, id: u64) -> Option<LargestReachable> {
        let row = self
            .dominator_children(Some(id), 0, 1)
            .ok()?
            .rows
            .into_iter()
            .next()?;
        let length = self
            .index
            .find(row.id)
            .filter(|e| self.index.kind(e) != ObjKind::Instance)
            .map(|e| u64::from(e.count()));
        Some(LargestReachable {
            via_field: self
                .holder_field(id, row.id)
                .ok()
                .flatten()
                .unwrap_or_default(),
            class_name: row.class_name,
            bytes: row.retained_bytes,
            length,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_locals_count_against_the_frame_budget() {
        // Many thread roots can share one serial, and each gets its own copy of a frame's locals.
        let mut b = crate::retention::testdump::DumpBuilder::new(8);
        let tc = b.class("java/lang/Thread", 0, 0, &[], &[]);
        let t = b.instance(tc, &[]);
        let locals: Vec<(u64, u32)> = (0..1000).map(|_| (b.instance(tc, &[]), 0)).collect();
        b.thread(t, 1, &[(tc, "run")], &locals);
        let d = b.open();
        let by_frame = d.locals_by_frame(None);
        // Room for the frame's text, not for its 1000 locals.
        let mut budget = 64 + "java.lang.Thread".len() + "run".len() + 4000;
        assert!(
            d.frames_of(&d.index.thread_roots[0], &by_frame, &mut budget)
                .is_empty()
        );
    }

    #[test]
    fn preview_redacts_a_bounded_window() {
        let ctx = privacy::Ctx::default();
        let long = |at: usize| {
            let mut s = "word ".repeat(20_000);
            s.replace_range(at..at + 17, "alice@example.com");
            s
        };
        let early = preview(&long(150), &ctx, false);
        assert!(early.masked && !early.text.contains("alice"));
        let late = preview(&long(50_000), &ctx, false);
        assert!(!late.masked && late.truncated && late.text.chars().count() == PREVIEW_CHARS);
    }

    fn fr(class_name: &str, method: &str) -> Frame {
        Frame {
            class_name: class_name.into(),
            method: method.into(),
            source_file: None,
            line: None,
            native: false,
            locals: vec![],
        }
    }
    const APP: &str = "com.example.shop";
    fn run(name: &str, frames: &[Frame]) -> (Activity, String) {
        run_in(name, frames, None)
    }
    fn run_in(name: &str, frames: &[Frame], st: Option<ThreadState>) -> (Activity, String) {
        let pkgs = vec![APP.to_string()];
        let origins: Vec<Origin> = frames
            .iter()
            .map(|f| origin(&f.class_name, &pkgs))
            .collect();
        let a = classify(name, frames, &origins, st);
        let s = summarize(name, frames, &a);
        (a, s)
    }
    fn app() -> Frame {
        fr("com.example.shop.Svc", "go")
    }
    fn kind(frames: &[Frame]) -> ActivityKind {
        run("t", frames).0.kind
    }

    #[test]
    fn crash_names_the_nearest_app_frame() {
        let fs = [
            fr("java.lang.OutOfMemoryError", "<init>"),
            fr("java.util.Arrays", "copyOf"),
            fr("com.example.shop.files.ArchiveDownloader", "readFully"),
        ];
        let (a, s) = run("download-worker-3", &fs);
        assert_eq!((a.kind, a.frame_index), (ActivityKind::Crashed, Some(2)));
        assert_eq!(s, "Ran out of memory in ArchiveDownloader.readFully");
    }

    #[test]
    fn postgres_socket_wait() {
        let fs = [
            fr("sun.nio.ch.SocketDispatcher", "read0"),
            fr("org.postgresql.core.PGStream", "receiveChar"),
            fr("com.example.shop.orders.OrderRepository", "findByCustomer"),
        ];
        let (a, s) = run("http-nio-8080-exec-4", &fs);
        assert_eq!(a.kind, ActivityKind::WaitingDb);
        assert_eq!(
            s,
            "Waiting for a database response (PostgreSQL) in OrderRepository.findByCustomer"
        );
    }

    #[test]
    fn parked_pool_worker_is_idle_and_sleep_is_sleep() {
        let fs = [
            fr("jdk.internal.misc.Unsafe", "park"),
            fr("java.util.concurrent.locks.LockSupport", "park"),
            fr("java.util.concurrent.LinkedBlockingQueue", "take"),
            fr("java.util.concurrent.ThreadPoolExecutor", "getTask"),
        ];
        let (a, s) = run("download-worker-1", &fs);
        assert_eq!(a.kind, ActivityKind::IdlePool);
        assert_eq!(s, "Idle, waiting for work in the download-worker pool");
        let (a, s) = run(
            "scheduling-1",
            &[
                fr("java.lang.Thread", "sleep0"),
                fr("java.lang.Thread", "sleep"),
                fr("com.example.shop.jobs.CacheWarmer", "loop"),
            ],
        );
        assert_eq!(
            (a.kind, s.as_str()),
            (ActivityKind::Sleeping, "Sleeping in CacheWarmer.loop")
        );
    }

    #[test]
    fn jvm_threads_and_unknown_and_running() {
        for n in [
            "Reference Handler",
            "Finalizer",
            "Signal Dispatcher",
            "C2 CompilerThread0",
            "G1 Young RemSet Sampling",
            "GC Thread#3",
        ] {
            let (a, s) = run(n, &[]);
            assert_eq!(a.kind, ActivityKind::Jvm, "{n}");
            assert_eq!(s, "JVM housekeeping threads, no application code");
        }
        assert_ne!(run("GC Thread#", &[]).0.kind, ActivityKind::Jvm);
        // No rule matched: HPROF has no thread state, so the wording names the top frame without claiming one.
        assert_eq!(run("t", &[fr("x.Y", "z")]).1, "In Y.z");
        assert_eq!(run("t", &[app()]).1, "Running Svc.go");
        assert_eq!(run("t", &[fr("x.Y", "z"), app()]).1, "In Y.z");
        let (a, s) = run("t", &[]);
        assert_eq!((a.kind, a.frame_index), (ActivityKind::Unknown, None));
        assert_eq!(s, "In unknown code");
    }

    #[test]
    fn socket_rule_boundaries() {
        assert_ne!(
            kind(&[fr("sun.nio.ch.FileChannelImpl", "read"), app()]),
            ActivityKind::WaitingNetwork
        );
        assert_ne!(
            kind(&[fr("java.net.URI", "create"), app()]),
            ActivityKind::WaitingNetwork
        );
        let (a, s) = run("t", &[fr("sun.nio.ch.SocketDispatcher", "read0"), app()]);
        assert_eq!(a.kind, ActivityKind::WaitingNetwork);
        assert_eq!(s, "Waiting for a network response in Svc.go");
        let pg = fr("org.postgresql.X", "y");
        assert_eq!(
            kind(&[
                fr("sun.nio.ch.SocketDispatcher", "read0"),
                pg.clone(),
                app()
            ]),
            ActivityKind::WaitingDb
        );
        assert_ne!(
            kind(&[pg.clone(), fr("sun.nio.ch.SocketDispatcher", "read0")]),
            ActivityKind::WaitingDb
        );
        assert_eq!(
            kind(&[
                fr("java.net.SocketInputStream", "socketRead0"),
                fr("java.net.SocketInputStream", "read"),
                pg.clone(),
                app()
            ]),
            ActivityKind::WaitingDb
        );
        // JDK 17-21: Net.poll over NioSocketImpl.park.
        assert_eq!(
            kind(&[
                fr("sun.nio.ch.Net", "poll"),
                fr("sun.nio.ch.NioSocketImpl", "park"),
                fr("sun.nio.ch.NioSocketImpl", "timedRead"),
                fr("java.net.Socket$SocketInputStream", "read"),
                pg,
                app()
            ]),
            ActivityKind::WaitingDb
        );
    }

    #[test]
    fn accept_and_selector_stacks_are_not_db_waits() {
        let stacks: [&[(&str, &str)]; 3] = [
            &[
                ("sun.nio.ch.Net", "accept"),
                ("sun.nio.ch.NioSocketImpl", "accept"),
                ("java.net.ServerSocket", "implAccept"),
                ("java.net.ServerSocket", "platformImplAccept"),
            ],
            &[
                ("sun.nio.ch.Net", "accept"),
                ("sun.nio.ch.ServerSocketChannelImpl", "implAccept"),
                ("sun.nio.ch.ServerSocketChannelImpl", "accept"),
                (
                    "org.apache.tomcat.util.net.NioEndpoint",
                    "serverSocketAccept",
                ),
            ],
            &[
                ("sun.nio.ch.WEPoll", "wait"),
                ("sun.nio.ch.WEPollSelectorImpl", "doSelect"),
                ("sun.nio.ch.SelectorImpl", "lockAndDoSelect"),
                ("sun.nio.ch.SelectorImpl", "select"),
            ],
        ];
        for s in stacks {
            let fs: Vec<Frame> = s.iter().map(|(c, m)| fr(c, m)).collect();
            assert_ne!(kind(&fs), ActivityKind::WaitingDb);
        }
    }

    #[test]
    fn blocked_state_needs_the_thread_status() {
        let fs = [fr("com.example.shop.Svc", "lock")];
        assert_eq!(
            run_in("t", &fs, Some(ThreadState::Blocked)).1,
            "Blocked, waiting for a lock held by another thread"
        );
        assert_eq!(
            run_in("t", &fs, Some(ThreadState::Runnable)).0.kind,
            ActivityKind::Running
        );
    }

    #[test]
    fn thread_status_bits() {
        assert_eq!(state_from_bits(0x5), ThreadState::Runnable);
        assert_eq!(state_from_bits(0x401), ThreadState::Blocked);
        assert_eq!(state_from_bits(0x1), ThreadState::Runnable); // alive, no other bit
        assert_eq!(state_from_bits(0xD1), ThreadState::Sleeping); // the sleeping bit wins over waiting
        assert_eq!(state_from_bits(0x291), ThreadState::Parked);
        assert_eq!(state_from_bits(0x191), ThreadState::Waiting);
        assert_eq!(state_from_bits(0x1A1), ThreadState::TimedWaiting);
        assert_eq!(state_from_bits(0x2), ThreadState::Terminated);
        assert_eq!(state_from_bits(0), ThreadState::New);
    }

    #[test]
    fn pool_key_and_hash() {
        assert_eq!(pool_key("http-nio-8080-exec-7"), "http-nio-8080-exec");
        assert_eq!(pool_key("scheduling-1"), "scheduling");
        assert_eq!(pool_key("main"), "main");
        assert_eq!(pool_key("42"), "42");
        let a = [fr("a.B", "m")];
        let mut other = a.clone();
        other[0].locals = vec![1];
        assert_eq!(stack_hash(&a), stack_hash(&other));
        assert_ne!(stack_hash(&a), stack_hash(&[fr("a.B", "n")]));
    }

    #[test]
    fn app_packages_are_common_prefixes_skipping_jdk() {
        let got = infer_app_packages(
            [
                "com.example.shop.files.A",
                "com.example.shop.orders.B",
                "java.util.X",
                "org.foo.Y",
                "Main",
            ]
            .into_iter(),
        );
        assert_eq!(got, ["com.example.shop", "org.foo"]);
    }

    #[test]
    fn org_packages_can_be_app_code() {
        assert_eq!(
            infer_app_packages(["org.acme.shop.A", "org.acme.shop.B"].into_iter()),
            ["org.acme.shop"]
        );
    }

    #[test]
    fn known_libraries_are_not_app_code() {
        let got = infer_app_packages(
            [
                "com.fasterxml.jackson.databind.X",
                "io.netty.channel.Y",
                "com.example.shop.Z",
            ]
            .into_iter(),
        );
        assert_eq!(got, ["com.example.shop"]);
    }

    #[test]
    fn common_org_libraries_are_not_app_code() {
        let libs = [
            "org.bson.Document",
            "org.hamcrest.Matcher",
            "org.assertj.core.X",
            "org.mybatis.Y",
            "org.jetbrains.Z",
            "org.HdrHistogram.H",
            "org.jctools.Q",
        ];
        assert!(infer_app_packages(libs.into_iter()).is_empty());
    }

    #[test]
    fn library_prefixes_match_whole_segments() {
        assert_eq!(
            infer_app_packages(["com.googlex.app.A"].into_iter()),
            ["com.googlex.app"]
        );
    }

    #[test]
    fn only_library_and_jdk_frames_give_no_app_packages() {
        assert!(
            infer_app_packages(["java.util.X", "org.springframework.web.Y"].into_iter()).is_empty()
        );
    }

    #[test]
    fn set_app_packages_relabels_frames() {
        use crate::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let thread_c = b.class("java/lang/Thread", 0, 0, &[("name", 2)], &[]);
        let job = b.class("com/a/Job", 0, 0, &[], &[]);
        let t = b.instance(thread_c, &[0]);
        b.thread(t, 1, &[(job, "run")], &[]);
        let d = b.open();
        let origin = |d: &HeapDump| d.thread_stack(1).unwrap().frames[0].origin;
        assert_eq!(origin(&d), Origin::App);
        d.set_app_packages(Some(vec!["org.other".into()]));
        assert_eq!(origin(&d), Origin::Lib);
        assert_eq!(d.app_packages_in_use(), ["org.other"]);
        d.set_app_packages(None);
        assert_eq!(origin(&d), Origin::App);
    }

    #[test]
    fn a_new_your_code_list_recomputes_findings() {
        use crate::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let d = b.open();
        let first = d.findings();
        d.set_app_packages(None);
        assert!(
            std::sync::Arc::ptr_eq(&first, &d.findings()),
            "the same list keeps them"
        );
        d.set_app_packages(Some(vec!["org.other".into()]));
        assert!(
            !std::sync::Arc::ptr_eq(&first, &d.findings()),
            "a new list recomputes them"
        );
    }

    fn fold_shape(fs: &[Frame]) -> Vec<(usize, usize, String)> {
        let pkgs = vec![APP.to_string()];
        let o: Vec<Origin> = fs.iter().map(|f| origin(&f.class_name, &pkgs)).collect();
        folds(fs, &o)
            .into_iter()
            .map(|f| (f.start, f.end, f.label))
            .collect()
    }

    #[test]
    fn folds_cover_library_runs_and_never_the_oom_or_app_frames() {
        let fs = [
            fr("java.lang.OutOfMemoryError", "<init>"),
            fr("java.util.Arrays", "copyOf"),
            fr("java.io.InputStream", "transferTo"),
            fr("com.example.shop.files.ArchiveDownloader", "readFully"),
            fr("com.example.shop.files.ExportJob", "run"),
            fr("java.util.concurrent.ThreadPoolExecutor", "runWorker"),
            fr("java.lang.Thread", "run"),
        ];
        assert_eq!(
            fold_shape(&fs),
            [
                (1, 2, "JDK stream copy".to_string()),
                (5, 6, "Thread pool".to_string())
            ]
        );
        assert!(fold_shape(&[]).is_empty());
        assert!(fold_shape(&[app(), app()]).is_empty());
        assert_eq!(
            fold_shape(&[
                fr("java.lang.OutOfMemoryError", "<init>"),
                fr("java.util.Arrays", "x")
            ]),
            [(1, 1, "JDK stream copy".to_string())]
        );
    }

    #[test]
    fn fold_label_by_rule_priority_and_boundaries() {
        for (c, label) in [
            ("sun.nio.ch.SocketDispatcher", "Socket read"),
            ("org.postgresql.core.PGStream", "PostgreSQL driver"),
            (
                "org.springframework.web.servlet.DispatcherServlet",
                "Spring MVC request handling",
            ),
            ("io.other.Thing", "Library code"),
            ("java.lang.Thread", "Thread pool"),
            ("java.lang.ThreadLocal", "Library code"),
            ("java.util.ArraysX", "Library code"),
            ("jdk.internal.misc.Unsafe", "Thread parking"),
        ] {
            assert_eq!(fold_label(&[c]), label, "{c}");
        }
        // Mostly unknown code: one Thread frame under a query engine does not make it a thread pool.
        let mut h2 = vec!["org.h2.expression.function.StringFunction2"; 21];
        h2.push("java.lang.Thread");
        assert_eq!(fold_label(&h2), "Library code");
        assert_eq!(
            fold_label(&[
                "java.util.concurrent.ThreadPoolExecutor",
                "java.util.concurrent.ThreadPoolExecutor$Worker",
                "java.lang.Thread"
            ]),
            "Thread pool"
        );
        // The broad Socket rule would also match, but parking is listed first.
        assert_eq!(
            fold_label(&["sun.nio.ch.Net", "jdk.internal.misc.Unsafe"]),
            "Thread parking"
        );
    }

    // The mock download-worker stack the old UI tests used: 14 frames, two JDK runs around the app frames.
    fn download_worker() -> Vec<Frame> {
        [
            ("java.lang.OutOfMemoryError", "<init>"),
            ("java.util.Arrays", "copyOf"),
            ("java.io.ByteArrayOutputStream", "ensureCapacity"),
            ("java.io.ByteArrayOutputStream", "write"),
            ("java.io.InputStream", "transferTo"),
            ("com.example.shop.files.ArchiveDownloader", "readFully"),
            ("com.example.shop.files.ArchiveDownloader", "download"),
            ("com.example.shop.files.ExportJob", "run"),
            ("java.util.concurrent.Executors$RunnableAdapter", "call"),
            ("java.util.concurrent.FutureTask", "run"),
            ("java.util.concurrent.ThreadPoolExecutor", "runWorker"),
            ("java.util.concurrent.ThreadPoolExecutor$Worker", "run"),
            ("java.lang.Thread", "runWith"),
            ("java.lang.Thread", "run"),
        ]
        .iter()
        .map(|(c, m)| fr(c, m))
        .collect()
    }

    #[test]
    fn an_all_jdk_stack_is_one_fold() {
        assert_eq!(
            fold_shape(&[
                fr("java.lang.Thread", "run"),
                fr("java.lang.Object", "wait")
            ]),
            [(0, 1, "Thread pool".to_string())]
        );
    }

    #[test]
    fn fold_ranges_and_labels_do_not_depend_on_stack_order() {
        let parked = [
            fr("jdk.internal.misc.Unsafe", "park"),
            fr("java.util.concurrent.locks.LockSupport", "park"),
            fr("java.util.concurrent.LinkedBlockingQueue", "take"),
            fr("java.util.concurrent.ThreadPoolExecutor", "getTask"),
            fr("java.util.concurrent.ThreadPoolExecutor", "runWorker"),
            fr("java.util.concurrent.ThreadPoolExecutor$Worker", "run"),
            fr("java.lang.Thread", "run"),
        ];
        assert_eq!(fold_shape(&parked), [(0, 6, "Thread parking".to_string())]);
        let mut rev = parked.to_vec();
        rev.reverse();
        assert_eq!(fold_shape(&rev), [(0, 6, "Thread parking".to_string())]);
        let dw = download_worker();
        let mut rev = dw.clone();
        rev.reverse();
        let labels = |f: Vec<(usize, usize, String)>| {
            f.into_iter()
                .map(|(s, e, l)| (e - s + 1, l))
                .collect::<Vec<_>>()
        };
        let mut back = labels(fold_shape(&rev));
        back.reverse();
        assert_eq!(labels(fold_shape(&dw)), back);
    }

    #[test]
    fn the_download_worker_has_a_four_frame_copy_fold_and_a_six_frame_plumbing_fold() {
        assert_eq!(
            fold_shape(&download_worker()),
            [
                (1, 4, "JDK stream copy".to_string()),
                (8, 13, "Thread pool".to_string())
            ]
        );
    }

    /// Thread T (serial 1) whose frame holds H; H.items -> Object[] of three 100-byte arrays.
    fn holder_dump() -> (crate::HeapDump, u64, u64, u64) {
        use crate::format::sub;
        use crate::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        let t_cls = b.class("java.lang.Thread", 0, 0, &[("name", 2)], &[]);
        let h_cls = b.class("com.example.shop.Holder", 0, 0, &[("items", 2)], &[]);
        let arr_cls = b.class("java.lang.Object[]", 0, 0, &[], &[]);
        let parts: Vec<u64> = (0..3).map(|_| b.prim_array(8, 100)).collect();
        let arr = b.obj_array(arr_cls, &parts);
        let h = b.instance(h_cls, &[arr]);
        let t = b.instance(t_cls, &[0]);
        b.thread(t, 1, &[(h_cls, "run")], &[(h, 0)]);
        for c in [t_cls, h_cls, arr_cls] {
            b.root(sub::ROOT_STICKY_CLASS, c);
        }
        (b.open(), t, h, arr)
    }

    #[test]
    fn locals_show_retained_and_largest_child() {
        let (d, _, h, arr) = holder_dump();
        d.build_retention(&|_, _, _| {}).unwrap();
        let st = d.thread_stack(1).unwrap();
        let l = &st.frames[0].locals_detail[0];
        assert_eq!(l.retained_bytes, d.retained_size(h).unwrap());
        let big = l.largest_reachable.as_ref().unwrap();
        assert_eq!(big.via_field, "items");
        assert_eq!(big.class_name, "java.lang.Object[]");
        assert_eq!(Some(big.bytes), d.retained_size(arr).unwrap());
        assert_eq!(big.length, Some(3));
    }

    #[test]
    fn nothing_before_retention() {
        let (d, ..) = holder_dump();
        let st = d.thread_stack(1).unwrap();
        let l = &st.frames[0].locals_detail[0];
        assert!(l.retained_bytes.is_none() && l.largest_reachable.is_none());
        assert!(d.thread_overview()[0].retained_bytes.is_none());
    }

    #[test]
    fn overview_has_thread_memory() {
        let (d, t, ..) = holder_dump();
        d.build_retention(&|_, _, _| {}).unwrap();
        let row = d
            .thread_overview()
            .into_iter()
            .find(|r| r.serial == 1)
            .unwrap();
        assert_eq!(row.retained_bytes, d.retained_size(t).unwrap());
    }

    /// Thread 1 with one frame holding Holder `h` (which alone owns `arr`); optionally `arr` itself and an
    /// independent byte[] `extra` as further locals of that frame. Returns (dump, h, arr, extra).
    fn frame_dump(arr_local: bool, extra_local: bool) -> (crate::HeapDump, u64, u64, u64) {
        use crate::format::sub;
        use crate::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        let t_cls = b.class("java.lang.Thread", 0, 0, &[("name", 2)], &[]);
        let h_cls = b.class("com.example.shop.Holder", 0, 0, &[("items", 2)], &[]);
        let arr_cls = b.class("java.lang.Object[]", 0, 0, &[], &[]);
        let parts: Vec<u64> = (0..3).map(|_| b.prim_array(8, 100)).collect();
        let arr = b.obj_array(arr_cls, &parts);
        let h = b.instance(h_cls, &[arr]);
        let extra = b.prim_array(8, 500);
        let t = b.instance(t_cls, &[0]);
        let mut locals = vec![(h, 0)];
        if arr_local {
            locals.push((arr, 0));
        }
        if extra_local {
            locals.push((extra, 0));
        }
        b.thread(t, 1, &[(h_cls, "run")], &locals);
        for c in [t_cls, h_cls, arr_cls] {
            b.root(sub::ROOT_STICKY_CLASS, c);
        }
        (b.open(), h, arr, extra)
    }

    #[test]
    fn frame_kept_alive_sums_its_locals() {
        let (d, h, _, extra) = frame_dump(false, true);
        d.build_retention(&|_, _, _| {}).unwrap();
        let f = &d.thread_stack(1).unwrap().frames[0];
        let want = d.retained_size(h).unwrap().unwrap() + d.retained_size(extra).unwrap().unwrap();
        assert_eq!(f.retained_bytes, Some(want));
    }

    #[test]
    fn frame_kept_alive_never_counts_twice() {
        // `arr` is a local too, and also reachable through local `h`: the thread owns it, not `h`.
        let (d, h, arr, _) = frame_dump(true, false);
        d.build_retention(&|_, _, _| {}).unwrap();
        let f = &d.thread_stack(1).unwrap().frames[0];
        let (rh, ra) = (
            d.retained_size(h).unwrap().unwrap(),
            d.retained_size(arr).unwrap().unwrap(),
        );
        assert_eq!(f.retained_bytes, Some(rh + ra));
        let thread = d
            .thread_overview()
            .into_iter()
            .find(|r| r.serial == 1)
            .unwrap();
        assert!(
            rh + ra <= thread.retained_bytes.unwrap(),
            "frame never exceeds its thread"
        );
    }

    #[test]
    fn frame_kept_alive_counts_a_local_inside_another_once() {
        // `this` of a Thread subclass's run(): the thread object is a local and dominates the other locals.
        use crate::format::sub;
        use crate::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        let t_cls = b.class("com.example.Worker", 0, 0, &[("name", 2)], &[]);
        let buf = b.prim_array(8, 1000);
        let t = b.instance(t_cls, &[0]);
        b.thread(t, 1, &[(t_cls, "run")], &[(t, 0), (buf, 0)]);
        b.root(sub::ROOT_STICKY_CLASS, t_cls);
        let d = b.open();
        d.build_retention(&|_, _, _| {}).unwrap();
        let f = &d.thread_stack(1).unwrap().frames[0];
        let rt = d.retained_size(t).unwrap().unwrap();
        assert!(rt >= 1000, "the thread keeps its frame's buffer");
        assert_eq!(f.retained_bytes, Some(rt));
    }

    #[test]
    fn frame_kept_alive_none_before_retention() {
        let (d, ..) = frame_dump(false, false);
        assert!(
            d.thread_stack(1).unwrap().frames[0]
                .retained_bytes
                .is_none()
        );
    }
}
