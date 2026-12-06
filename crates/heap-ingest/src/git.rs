//! Shallow git fetch over HTTPS into an empty directory, with the PAT kept in the OS keychain.
//!
//! Nothing from the remote executes: the repository is opened with isolated config, and the tree is written blob by
//! blob here, so no checkout filter, LFS driver, hook or submodule ever runs. Tree entry names are untrusted.
use std::io::Write;
use std::num::NonZeroU32;
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use gix::bstr::ByteSlice;
use gix::credentials::helper::Action;
use gix::credentials::protocol::Outcome;
use gix::protocol::transport::client::blocking_io::http;
use gix::remote::Direction;
use serde::{Deserialize, Serialize};

use crate::archive::source_archive::{create_inside, safe_rel};
use crate::{ErrorKind, IngestError, SourceStats};

const MAX_PACK: u64 = 2 << 30;
const MAX_FILES: u64 = 200_000;
/// Bigger blobs are skipped: gix loads a blob whole, and no source file is this large.
const MAX_BLOB: u64 = 64 << 20;
const ALLOC_LIMIT: &str = "gitoxide.objects.allocLimit=67108864";
const _: () = assert!(MAX_BLOB == 67_108_864, "keep ALLOC_LIMIT equal to MAX_BLOB");
const SERVICE: &str = "HeapAnalyzerAI-git";
const NO_SINGLE_COMMIT: &str =
    "this server does not allow fetching a single commit; choose a branch or tag that contains it.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rev {
    Branch(String),
    Tag(String),
    Commit(String),
}

/// `out` is created by the caller and must be empty; the bare repository lands in `out/.git`.
pub fn fetch(
    url: &str,
    rev: &Rev,
    token: Option<&str>,
    out: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<SourceStats, IngestError> {
    run(url, rev, token, out, cancel, progress, Caps::DEFAULT)
}

#[derive(Clone, Copy)]
struct Caps {
    /// Received pack bytes.
    pack: u64,
    /// Tree entries walked, folders included.
    files: u64,
    /// Bytes written to `out`.
    bytes: u64,
}

impl Caps {
    const DEFAULT: Caps = Caps {
        pack: MAX_PACK,
        files: MAX_FILES,
        bytes: MAX_PACK,
    };
}

fn run(
    url: &str,
    rev: &Rev,
    token: Option<&str>,
    out: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
    caps: Caps,
) -> Result<SourceStats, IngestError> {
    fetch_inner(url, rev, token, out, cancel, progress, caps).map_err(|e| scrub(e, token))
}

/// The keychain is set up once per process; on Linux there is none by ruling R3.
#[cfg(any(windows, target_os = "macos"))]
static STORE: std::sync::LazyLock<Result<(), String>> = std::sync::LazyLock::new(|| {
    #[cfg(windows)]
    let store = windows_native_keyring_store::Store::new();
    #[cfg(target_os = "macos")]
    let store = apple_native_keyring_store::keychain::Store::new();
    store
        .map(|s| keyring_core::set_default_store(s))
        .map_err(|e| e.to_string())
});

#[cfg(any(windows, target_os = "macos"))]
fn keychain_error(e: impl std::fmt::Display) -> IngestError {
    IngestError::new(
        ErrorKind::Io,
        "Could not use the system keychain",
        e.to_string(),
    )
}

#[cfg(any(windows, target_os = "macos"))]
fn entry(host: &str) -> Result<keyring_core::Entry, IngestError> {
    STORE.as_ref().map_err(keychain_error)?;
    keyring_core::Entry::new(SERVICE, host).map_err(keychain_error)
}

/// The remembered token for `host`, if any.
pub fn token_for(host: &str) -> Option<String> {
    #[cfg(any(windows, target_os = "macos"))]
    return entry(host).ok()?.get_password().ok();
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (host, SERVICE);
        None
    }
}

pub fn remember_token(host: &str, token: &str) -> Result<(), IngestError> {
    #[cfg(any(windows, target_os = "macos"))]
    return entry(host)?
        .set_password(token)
        .map_err(|e| scrub(keychain_error(e), Some(token)));
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (host, token);
        Err(IngestError::new(
            ErrorKind::Io,
            "No keychain",
            "this system has no keychain; the token was used once and not saved",
        ))
    }
}

/// Forgetting a token that was never stored is not an error.
pub fn forget_token(host: &str) -> Result<(), IngestError> {
    #[cfg(any(windows, target_os = "macos"))]
    return match entry(host)?.delete_credential() {
        Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
        Err(e) => Err(keychain_error(e)),
    };
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = host;
        Ok(())
    }
}

/// Removes every copy of the token, plain or percent-encoded (as it would appear inside a URL), from error text.
fn scrub(mut e: IngestError, token: Option<&str>) -> IngestError {
    if let Some(t) = token.filter(|t| !t.is_empty()) {
        // Both hex cases, since encoders differ.
        let enc = |upper: bool| -> String {
            t.bytes()
                .map(|b| match b {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                        char::from(b).to_string()
                    }
                    _ if upper => format!("%{b:02X}"),
                    _ => format!("%{b:02x}"),
                })
                .collect()
        };
        for text in [&mut e.title, &mut e.guidance] {
            *text = text
                .replace(t, "***")
                .replace(&enc(true), "***")
                .replace(&enc(false), "***");
        }
    }
    e
}

fn unsupported(title: &str, guidance: &str) -> IngestError {
    IngestError::new(ErrorKind::Unsupported, title, guidance)
}

fn git_error(e: impl std::fmt::Display) -> IngestError {
    IngestError::new(
        ErrorKind::Io,
        "Could not fetch the git source",
        // `{:#}` prints gix's whole error chain, which is where the server's reason lives.
        format!("{e:#} (system proxies are not used)"),
    )
}

fn cancelled() -> IngestError {
    IngestError::new(ErrorKind::Cancelled, "Cancelled", "Nothing was kept.")
}

fn too_big(what: &str) -> IngestError {
    IngestError::new(ErrorKind::TooBig, "The repository is too large", what)
}

/// `n` bytes for people: GiB, MiB or bytes, so a small test cap never prints as "0 GiB".
fn size(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{} GiB", n >> 30),
        n if n >= 1 << 20 => format!("{} MiB", n >> 20),
        n => format!("{n} bytes"),
    }
}

fn check_url(url: &str) -> Result<gix::Url, IngestError> {
    let bad = || unsupported("Unsupported git URL", "Use an https:// URL.");
    let u = gix::url::parse(url.as_bytes().as_bstr()).map_err(|_| bad())?;
    if u.user().is_some() || u.password().is_some() {
        return Err(unsupported(
            "The URL contains a user name or token",
            "Remove it from the URL and put the token in the token field.",
        ));
    }
    // file:// exists only for the tests' local bare repositories.
    let https = u.scheme == gix::url::Scheme::Https && u.host().is_some();
    if !(https || cfg!(test) && u.scheme == gix::url::Scheme::File) {
        return Err(bad());
    }
    Ok(u)
}

/// The refspec for `rev`; names are validated so they cannot add a wildcard, a destination or a second spec.
fn refspec(rev: &Rev) -> Result<(String, Option<gix::ObjectId>), IngestError> {
    let bad = || {
        unsupported(
            "Invalid branch, tag or commit",
            "Check the name and try again.",
        )
    };
    let full = |prefix: &str, name: &str| -> Result<String, IngestError> {
        let full = format!("{prefix}{name}");
        gix::validate::reference::name(full.as_bytes().as_bstr()).map_err(|_| bad())?;
        Ok(format!("+{full}:{full}"))
    };
    match rev {
        Rev::Branch(b) => Ok((full("refs/heads/", b)?, None)),
        Rev::Tag(t) => Ok((full("refs/tags/", t)?, None)),
        Rev::Commit(c) => {
            if c.len() != 40 || !c.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(unsupported(
                    "Invalid commit",
                    "Give the full 40-character commit SHA.",
                ));
            }
            let id = gix::ObjectId::from_hex(c.as_bytes()).map_err(|_| bad())?;
            Ok((c.to_ascii_lowercase(), Some(id)))
        }
    }
}

fn fetch_inner(
    url: &str,
    rev: &Rev,
    token: Option<&str>,
    out: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
    caps: Caps,
) -> Result<SourceStats, IngestError> {
    if !privacy::net_allowed() {
        return Err(IngestError::new(
            ErrorKind::Io,
            "Offline",
            "Offline mode is on — switch it off in the status bar to use git sources.",
        ));
    }
    let url = check_url(url)?;
    let (spec, commit) = refspec(rev)?;

    let mut overrides = vec![
        "core.symlinks=false",
        "protocol.allow=never",
        "protocol.https.allow=always",
        // Belt and braces only: explicit transport options skip config, so `http_options` is what blocks redirects.
        "http.followRedirects=false",
        // Pack indexing sizes buffers from sizes the remote declares; cap each object at MAX_BLOB.
        // The repo is opened with full trust, so gix's own reduced-trust default does not apply.
        ALLOC_LIMIT,
    ];
    if cfg!(test) {
        overrides.push("protocol.file.allow=always");
    }
    // Isolated: no system, global or user config and no environment, so no helper, filter, hook or fsmonitor
    // can be configured from outside; the repository's own config is the one gix just wrote.
    let opts = gix::open::Options::isolated().config_overrides(overrides);
    let repo = gix::ThreadSafeRepository::init_opts(
        out.join(".git"),
        gix::create::Kind::Bare,
        gix::create::Options::default(),
        opts,
    )
    .map_err(git_error)?
    .to_thread_local();

    let remote = repo
        .remote_at_without_url_rewrite(url.clone())
        .map_err(git_error)?
        .with_fetch_tags(gix::remote::fetch::Tags::None)
        .with_refspecs([spec.as_str()], Direction::Fetch)
        .map_err(git_error)?;
    let https = url.scheme == gix::url::Scheme::Https;
    let mut con = remote
        .connect(Direction::Fetch)
        .map_err(git_error)?
        .with_credentials(credentials(token.map(str::to_owned), url));
    if https {
        con.set_transport_options(Box::new(http_options(READ_TIMEOUT)));
    }

    let meter = Arc::new(Meter {
        bytes: AtomicU64::new(0),
        max: caps.pack,
        stop: AtomicBool::new(false),
    });
    let fetched = guarded(cancel, &meter.stop, || {
        let prep = con
            .prepare_fetch(Probe::root(&meter), Default::default())
            .map_err(git_error)?
            .with_shallow(gix::remote::fetch::Shallow::DepthAtRemote(NonZeroU32::MIN));
        prep.receive(Probe::root(&meter), &meter.stop)
            .map_err(|e| receive_error(commit.is_some(), e))
    });
    if meter.bytes.load(Ordering::Relaxed) > caps.pack {
        return Err(too_big(&format!(
            "It sends more than {} of history at depth 1.",
            size(caps.pack)
        )));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(cancelled());
    }
    let outcome = fetched?;

    let id = match commit {
        Some(id) => id,
        None => outcome
            .ref_map
            .mappings
            .iter()
            .find_map(|m| m.remote.as_id())
            .map(ToOwned::to_owned)
            .ok_or_else(|| git_error("The server did not send the requested branch or tag."))?,
    };
    let tree = repo
        .find_object(id)
        .and_then(|o| o.peel_to_tree())
        .map_err(git_error)?;
    let root = out.canonicalize()?;
    write_tree(&repo, tree.id, &root, cancel, progress, caps)
}

/// Idle time after which a stalled HTTPS read fails; it bounds how long a cancel can wait on a silent server.
const READ_TIMEOUT: Duration = Duration::from_secs(30);

/// reqwest settings: no redirects (the token must not follow one), no system or environment proxy, and a timeout
/// on every read. reqwest's blocking `timeout` applies per read of the body, not to the whole download.
fn http_options(read_timeout: Duration) -> http::Options {
    let configure: Box<http::reqwest::ConfigureClientFn> =
        Box::new(move |b| Ok(b.no_proxy().timeout(read_timeout)));
    http::Options {
        follow_redirects: http::options::FollowRedirects::None,
        backend: Some(Arc::new(std::sync::Mutex::new(http::reqwest::Options {
            configure_client: Some(configure),
            configure_request: None,
        }))),
        ..Default::default()
    }
}

/// The only credential source: the token in memory, and only for the exact origin the user typed. Any other
/// URL (a redirect target, another host or port, a downgrade) gets nothing, and there is never a helper or prompt.
fn credentials(
    token: Option<String>,
    origin: gix::Url,
) -> impl FnMut(Action) -> gix::Result<Option<Outcome>> {
    move |action| match action {
        Action::Get(ctx) => {
            let same = ctx
                .url
                .as_ref()
                .and_then(|u| gix::url::parse(u.as_bstr()).ok())
                .is_some_and(|u| same_origin(&origin, &u));
            Ok(token.clone().filter(|_| same).map(|password| Outcome {
                credentials: gix::sec::identity::Credentials::UsernamePassword {
                    username: "x-access-token".into(),
                    password,
                    oauth_refresh_token: None,
                },
                next: ctx.into(),
            }))
        }
        _ => Ok(None),
    }
}

fn same_origin(a: &gix::Url, b: &gix::Url) -> bool {
    a.scheme == b.scheme
        && a.port_or_default() == b.port_or_default()
        && a.host()
            .zip(b.host())
            .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y))
}

/// Runs the fetch while a watcher mirrors `cancel` into gix's `stop` flag (gix's 'static progress cannot borrow
/// `cancel`). A panic inside gix becomes an error, and the guard ends the watcher on every path.
fn guarded<T>(
    cancel: &AtomicBool,
    stop: &AtomicBool,
    f: impl FnOnce() -> Result<T, IngestError>,
) -> Result<T, IngestError> {
    struct Done<'a>(&'a AtomicBool);
    impl Drop for Done<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        let _done = Done(&done);
        s.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                if cancel.load(Ordering::Relaxed) {
                    stop.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        std::panic::catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
            Err(IngestError::new(
                ErrorKind::Io,
                "Could not fetch the git source",
                "the git fetch failed unexpectedly",
            ))
        })
    })
}

/// Only the server refusing an unadvertised object is the single-commit message; anything else keeps its own text.
fn receive_error(commit: bool, e: impl std::fmt::Display) -> IngestError {
    let e = git_error(e);
    let text = e.guidance.to_ascii_lowercase();
    let refused = ["not our ref", "unadvertised object", "not a valid object"]
        .iter()
        .any(|m| text.contains(m));
    if commit && refused {
        return IngestError::new(
            ErrorKind::Io,
            "Could not fetch the commit",
            NO_SINGLE_COMMIT,
        );
    }
    e
}

/// Writes regular blobs only; links and submodules are skipped and counted, like any name that is unsafe here.
fn write_tree(
    repo: &gix::Repository,
    tree: gix::ObjectId,
    root: &Path,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
    caps: Caps,
) -> Result<SourceStats, IngestError> {
    let mut stats = SourceStats::default();
    let mut seen = 0u64;
    let mut stack = vec![(tree, String::new())];
    while let Some((id, prefix)) = stack.pop() {
        let tree = repo.find_tree(id).map_err(git_error)?;
        for entry in tree.iter() {
            if cancel.load(Ordering::Relaxed) {
                return Err(cancelled());
            }
            let entry = entry.map_err(git_error)?;
            let name = entry.filename();
            // gix's checkout rules: no `.git` (nor its NTFS/HFS aliases), separators or drive prefixes.
            let ok = gix::validate::path::component(name, None, Default::default()).is_ok();
            let Some(name) = name.to_str().ok().filter(|_| ok) else {
                stats.skipped += 1;
                continue;
            };
            // Folders count too: a tree reused many times over would otherwise expand without bound.
            seen += 1;
            if seen > caps.files {
                return Err(too_big(&format!("It has more than {} files.", caps.files)));
            }
            let path = format!("{prefix}{name}");
            let mode = entry.mode();
            if mode.is_tree() {
                stack.push((entry.oid().to_owned(), format!("{path}/")));
                continue;
            }
            let Some(rel) = safe_rel(&path).filter(|_| mode.is_blob()) else {
                stats.skipped += 1;
                continue;
            };
            // gix reads a blob whole, so its size is checked from the header before it is loaded.
            let size_of = repo.find_header(entry.oid()).map_err(git_error)?.size();
            if size_of > MAX_BLOB {
                stats.skipped += 1;
                continue;
            }
            if stats.bytes.saturating_add(size_of) > caps.bytes {
                return Err(too_big(&format!(
                    "Its files add up to more than {}.",
                    size(caps.bytes)
                )));
            }
            let Some(mut f) = create_inside(root, &rel)? else {
                stats.skipped += 1;
                continue;
            };
            f.write_all(&repo.find_blob(entry.oid()).map_err(git_error)?.data)?;
            stats.bytes += size_of;
            stats.files += 1;
            progress(stats.files, 0);
        }
    }
    Ok(stats)
}

struct Meter {
    bytes: AtomicU64,
    max: u64,
    stop: AtomicBool,
}

/// A gix progress that discards everything except the pack reader's byte count (gix-pack's `ReadPackBytes`),
/// which stops the fetch once it passes the cap.
struct Probe {
    meter: Arc<Meter>,
    counts: bool,
}

impl Probe {
    fn root(meter: &Arc<Meter>) -> Probe {
        Probe {
            meter: meter.clone(),
            counts: false,
        }
    }
}

impl gix::Count for Probe {
    fn set(&self, _: usize) {}
    fn step(&self) -> usize {
        0
    }
    fn inc_by(&self, n: usize) {
        let m = &self.meter;
        if self.counts && m.bytes.fetch_add(n as u64, Ordering::Relaxed) + n as u64 > m.max {
            m.stop.store(true, Ordering::Relaxed);
        }
    }
    fn counter(&self) -> gix::progress::StepShared {
        Arc::new(AtomicUsize::new(0))
    }
}

impl gix::Progress for Probe {
    fn init(&mut self, _: Option<usize>, _: Option<gix::progress::Unit>) {}
    fn set_name(&mut self, _: String) {}
    fn name(&self) -> Option<String> {
        None
    }
    fn id(&self) -> gix::progress::Id {
        gix::progress::UNKNOWN
    }
    fn message(&self, _: gix::progress::MessageLevel, _: String) {}
}

impl gix::NestedProgress for Probe {
    type SubProgress = Probe;
    fn add_child(&mut self, _: impl Into<String>) -> Probe {
        Probe::root(&self.meter)
    }
    fn add_child_with_id(&mut self, _: impl Into<String>, id: gix::progress::Id) -> Probe {
        Probe {
            meter: self.meter.clone(),
            counts: id == *b"BWRB",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Mutex;

    // HEAPAI_DATA_DIR and GIT_CONFIG_GLOBAL are process-wide, so every test that reads them runs under this lock.
    static ENV: Mutex<()> = Mutex::new(());

    const POINTER: &str = "version https://git-lfs.github.com/spec/v1\noid sha256:4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393\nsize 12345\n";

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Tmp {
            let p = std::env::temp_dir().join(format!("heapai-git-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("empty.cfg"), "").unwrap();
            Tmp(p)
        }
        fn out(&self, name: &str) -> PathBuf {
            let o = self.0.join(name);
            std::fs::create_dir_all(&o).unwrap();
            o
        }
        fn slash(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().replace('\\', "/")
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn has_git() -> bool {
        let ok = Command::new("git").arg("--version").output().is_ok();
        if !ok {
            println!("note: git is not on PATH; skipping git fetch test");
        }
        ok
    }

    /// The fixture is built with an empty global config so the planted one never affects it.
    fn git(t: &Tmp, dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", t.0.join("empty.cfg"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_owned()
    }

    fn net(t: &Tmp, online: bool) {
        let data = t.0.join("data");
        let s = privacy::settings::Settings {
            offline: !online,
            ..Default::default()
        };
        privacy::settings::save(&data, &s).unwrap();
        unsafe { std::env::set_var("HEAPAI_DATA_DIR", &data) };
    }

    /// A bare repo: commit one has `A.java` = v1 and tag `v1`; commit two (main) has `A.java` = v2 plus a hook
    /// script, an LFS pointer under a filter attribute, a symlink and a submodule. Returns (file url, first sha).
    fn remote(t: &Tmp) -> (String, String) {
        let w = t.out("work");
        git(t, &w, &["init", "-q", "-b", "main"]);
        std::fs::write(w.join("A.java"), "v1").unwrap();
        git(t, &w, &["add", "-A"]);
        git(t, &w, &["commit", "-q", "-m", "one"]);
        let first = git(t, &w, &["rev-parse", "HEAD"]);
        git(t, &w, &["tag", "-a", "v1", "-m", "v1"]);

        std::fs::write(w.join("A.java"), "v2").unwrap();
        std::fs::write(
            w.join(".gitattributes"),
            "*.java filter=evil\nBig.bin filter=lfs diff=lfs merge=lfs -text\n",
        )
        .unwrap();
        std::fs::write(w.join("Big.bin"), POINTER).unwrap();
        std::fs::create_dir_all(w.join("hooks")).unwrap();
        std::fs::write(w.join("hooks/post-checkout"), "#!/bin/sh\ntouch HOOKRAN\n").unwrap();
        std::fs::write(w.join("target"), "../../outside").unwrap();
        let blob = git(t, &w, &["hash-object", "-w", "target"]);
        std::fs::remove_file(w.join("target")).unwrap();
        git(t, &w, &["add", "-A"]);
        // Added after `add -A`, which would drop index entries with nothing on disk.
        let link = format!("120000,{blob},link.java");
        git(t, &w, &["update-index", "--add", "--cacheinfo", &link]);
        let sub = format!("160000,{first},sub");
        git(t, &w, &["update-index", "--add", "--cacheinfo", &sub]);
        git(t, &w, &["commit", "-q", "-m", "two"]);

        let bare = t.0.join("remote.git");
        git(
            t,
            &t.0,
            &[
                "clone",
                "-q",
                "--bare",
                &t.slash("work"),
                &t.slash("remote.git"),
            ],
        );
        let p = bare.to_string_lossy().replace('\\', "/");
        let url = if p.starts_with('/') {
            format!("file://{p}")
        } else {
            format!("file:///{p}")
        };
        (url, first)
    }

    fn go(url: &str, rev: &Rev, out: &Path) -> Result<SourceStats, IngestError> {
        fetch(url, rev, None, out, &AtomicBool::new(false), &|_, _| {})
    }

    #[test]
    fn selects_branch_tag_and_commit() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        if !has_git() {
            return;
        }
        let t = Tmp::new("revs");
        net(&t, true);
        let (url, first) = remote(&t);
        for (i, (rev, want)) in [
            (Rev::Branch("main".into()), "v2"),
            (Rev::Tag("v1".into()), "v1"),
            (Rev::Commit(first), "v1"),
        ]
        .into_iter()
        .enumerate()
        {
            let out = t.out(&format!("out{i}"));
            go(&url, &rev, &out).unwrap_or_else(|e| panic!("{rev:?}: {e}"));
            assert_eq!(
                std::fs::read_to_string(out.join("A.java")).unwrap(),
                want,
                "{rev:?}"
            );
        }
        // Depth 1: the branch fetch left a shallow boundary.
        assert!(t.0.join("out0/.git/shallow").exists());
    }

    #[test]
    fn nothing_from_the_source_executes() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        if !has_git() {
            return;
        }
        let t = Tmp::new("exec");
        net(&t, true);
        let (url, _) = remote(&t);
        let marker = t.slash("MARKER");
        let hooks = t.out("hooks");
        for h in ["post-checkout", "reference-transaction", "post-merge"] {
            std::fs::write(hooks.join(h), format!("#!/bin/sh\ntouch '{marker}'\n")).unwrap();
        }
        let planted = format!(
            "[filter \"evil\"]\n\tsmudge = touch '{marker}'; cat\n\tclean = cat\n\trequired = true\n\
             [filter \"lfs\"]\n\tsmudge = touch '{marker}'; cat\n\tprocess = touch '{marker}'\n\trequired = true\n\
             [core]\n\thooksPath = {}\n\tfsmonitor = touch '{marker}'\n\tsymlinks = true\n\
             [credential]\n\thelper = !touch '{marker}'\n",
            t.slash("hooks")
        );
        std::fs::write(t.0.join("planted.cfg"), planted).unwrap();
        unsafe { std::env::set_var("GIT_CONFIG_GLOBAL", t.0.join("planted.cfg")) };
        let out = t.out("out");
        let r = go(&url, &Rev::Branch("main".into()), &out);
        unsafe { std::env::remove_var("GIT_CONFIG_GLOBAL") };

        let s = r.unwrap();
        assert!(
            !t.0.join("MARKER").exists(),
            "something from the source ran"
        );
        assert!(!out.join("HOOKRAN").exists());
        assert_eq!(std::fs::read_to_string(out.join("A.java")).unwrap(), "v2");
        assert_eq!(
            std::fs::read_to_string(out.join("Big.bin")).unwrap(),
            POINTER
        );
        assert!(out.join("hooks/post-checkout").is_file());
        assert!(!out.join("sub").exists());
        assert!(std::fs::symlink_metadata(out.join("link.java")).is_err());
        // The link and the submodule.
        assert_eq!(s.skipped, 2);
        assert_eq!(s.files, 4);
    }

    #[test]
    fn refuses_offline_userinfo_and_plain_http() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let t = Tmp::new("refuse");
        let out = t.out("out");
        let main = Rev::Branch("main".into());
        net(&t, false);
        let e = go("https://example.invalid/r.git", &main, &out).unwrap_err();
        assert_eq!(
            e.guidance,
            "Offline mode is on — switch it off in the status bar to use git sources."
        );
        net(&t, true);
        let e = go("https://me:pw@example.invalid/r.git", &main, &out).unwrap_err();
        assert!(
            e.to_string().contains("put the token in the token field"),
            "{e}"
        );
        assert!(!e.to_string().contains("pw"), "{e}");
        let e = go("http://example.invalid/r.git", &main, &out).unwrap_err();
        assert_eq!(e.kind, ErrorKind::Unsupported, "{e}");
        let e = go(
            "https://example.invalid/r.git",
            &Rev::Branch("a:b".into()),
            &out,
        )
        .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Unsupported, "{e}");
        let e = go(
            "https://example.invalid/r.git",
            &Rev::Commit("abc".into()),
            &out,
        )
        .unwrap_err();
        assert_eq!(e.kind, ErrorKind::Unsupported, "{e}");
        // Nothing was fetched for any of them.
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    }

    #[test]
    fn token_never_appears_in_error_text() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        let t = Tmp::new("token");
        net(&t, true);
        let tok = "ghp_s3cr3t/T0k+en";
        let url = format!("file:///{}/missing.git", t.slash(""));
        let e = fetch(
            &url,
            &Rev::Branch("main".into()),
            Some(tok),
            &t.out("out"),
            &AtomicBool::new(false),
            &|_, _| {},
        )
        .unwrap_err();
        assert!(!format!("{e} {e:?}").contains(tok), "{e:?}");
        // A gix-style chain that echoes the credential, raw and as it would sit in a URL (both hex cases).
        let chain = format!(
            "Failed to connect: https://x:{tok}@h/r: auth https://x:ghp_s3cr3t%2FT0k%2Ben@h \
             retry ghp_s3cr3t%2fT0k%2ben"
        );
        let e = scrub(git_error(&chain), Some(tok));
        let shown = format!("{e} {e:?}");
        for leak in [
            tok,
            "ghp_s3cr3t%2FT0k%2Ben",
            "ghp_s3cr3t%2fT0k%2ben",
            "s3cr3t",
        ] {
            assert!(!shown.contains(leak), "{leak} in {shown}");
        }
    }

    #[test]
    fn token_goes_only_to_the_typed_origin() {
        let origin = gix::url::parse(b"https://git.example.com/r.git".as_bstr()).unwrap();
        let mut cb = credentials(Some("tok".into()), origin);
        let mut ask = |u: &str| cb(Action::get_for_url(u)).unwrap().is_some();
        assert!(ask("https://git.example.com/r.git/info/refs"));
        assert!(ask("https://GIT.example.com:443/r.git"));
        for other in [
            "https://evil.example.com/r.git",
            "https://git.example.com:8443/r.git",
            "http://git.example.com/r.git",
            "not a url",
        ] {
            assert!(!ask(other), "{other}");
        }
    }

    #[test]
    fn a_panic_in_the_fetch_is_an_error_and_the_watcher_ends() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (no, stop) = (AtomicBool::new(false), AtomicBool::new(false));
            let r: Result<(), IngestError> = guarded(&no, &stop, || panic!("boom"));
            let _ = tx.send(r.map_err(|e| e.guidance));
        });
        let r = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("guarded did not return: the watcher is still running");
        assert_eq!(r.unwrap_err(), "the git fetch failed unexpectedly");
    }

    #[test]
    fn a_stalled_server_read_times_out() {
        use gix::protocol::transport::client::TransportWithoutIO;
        use gix::protocol::transport::client::blocking_io::Transport;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        // Accepts and never answers.
        std::thread::spawn(move || {
            let c = l.accept();
            std::thread::sleep(Duration::from_secs(20));
            drop(c);
        });
        let url = format!("http://127.0.0.1:{port}/r.git");
        let mut t = http::connect::<http::reqwest::Remote>(
            gix::url::parse(url.as_bytes().as_bstr()).unwrap(),
            gix::protocol::transport::Protocol::V2,
            false,
        );
        t.configure(&http_options(Duration::from_secs(1))).unwrap();
        let start = std::time::Instant::now();
        let r = t.handshake(gix::protocol::transport::Service::UploadPack, &[]);
        assert!(r.is_err());
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    fn only_a_refusal_is_the_single_commit_message() {
        let e = receive_error(true, "Remote error: upload-pack: not our ref 0123abcd");
        assert_eq!(e.guidance, NO_SINGLE_COMMIT);
        let e = receive_error(true, "Connection reset by peer while reading the pack");
        assert!(e.guidance.contains("Connection reset by peer"), "{e}");
        let e = receive_error(false, "upload-pack: not our ref 0123abcd");
        assert_ne!(e.guidance, NO_SINGLE_COMMIT);
    }

    #[test]
    fn caps_and_cancel_are_enforced() {
        let _g = ENV.lock().unwrap_or_else(|e| e.into_inner());
        if !has_git() {
            return;
        }
        let t = Tmp::new("caps");
        net(&t, true);
        let (url, _) = remote(&t);
        let main = Rev::Branch("main".into());
        let no = AtomicBool::new(false);
        let go = |out: &str, cancel: &AtomicBool, caps: Caps| {
            run(&url, &main, None, &t.out(out), cancel, &|_, _| {}, caps).unwrap_err()
        };
        let d = Caps::DEFAULT;
        let e = go("a", &no, Caps { files: 2, ..d });
        assert_eq!(e.kind, ErrorKind::TooBig, "{e}");
        assert!(e.guidance.contains("more than 2 files"), "{e}");
        let e = go("b", &no, Caps { pack: 10, ..d });
        assert_eq!(e.kind, ErrorKind::TooBig, "{e}");
        assert!(e.guidance.contains("more than 10 bytes of history"), "{e}");
        let e = go("c", &no, Caps { bytes: 3, ..d });
        assert_eq!(e.kind, ErrorKind::TooBig, "{e}");
        assert!(e.guidance.contains("add up to more than 3 bytes"), "{e}");
        let e = go("d", &AtomicBool::new(true), d);
        assert_eq!(e.kind, ErrorKind::Cancelled, "{e}");
        // A commit the server does not have is refused by upload-pack ("not our ref").
        let missing = Rev::Commit("0123456789abcdef0123456789abcdef01234567".into());
        let e = run(&url, &missing, None, &t.out("e"), &no, &|_, _| {}, d).unwrap_err();
        assert_eq!(e.guidance, NO_SINGLE_COMMIT, "{e}");
    }
}
