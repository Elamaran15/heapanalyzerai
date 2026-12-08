//! AI commands: connections, probe, egress preview and consent, budget, audit, assessments (spec E §2–§4, §8).
//! Keys go from the UI straight into the keychain; no command, error or audit row ever carries one.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ai_core::analysis::{self, AiAnalysis};
use ai_core::conn::{self, Config, Connection, Kind, Tier};
use ai_core::pack::{self, Pack, Snippet};
use ai_core::store::{self, AiState, ChatTurn, Consent, StoryClaims};
use ai_core::talk::{self, Task};
use ai_core::types::{AiSuggestion, Assessment, Label, Level};
use ai_core::{AiError, assess, cli, cost, probe, secret};
use heap_core::verify::{self, Rejected, Suggestion};
use privacy::audit::now_rfc3339;
use privacy::audit::{AuditEvent, AuditKind, Channel, audit, audit_global};
use privacy::egress::clean;
use privacy::settings::net_allowed;
use privacy::workspace::{self, Workspace};
use serde::Serialize;
use serde_json::{Value, json};

use super::{AppState, Cmd, blocking, cached_workspace, current, live};

const OFFLINE_NOTE: &str = "Offline mode is on — not checked.";
const EXPIRED: &str = "The preview expired; open it again.";
const NO_DUMP: &str = "No heap dump is open.";
const MAX_OUT: u64 = assess::MAX_TOKENS as u64;
const MAX_QUESTION: usize = 2000;
const NO_CHIP: &str = "Pick a finding that exists.";

pub struct Pending {
    id: String,
    /// `None` is "assess".
    task: Option<Task>,
    question: Option<String>,
    /// The history the preview was built with, so the run rebuilds the same text.
    history: Vec<ChatTurn>,
    /// The full first-call user text, as previewed; the run sends exactly this.
    user: String,
    conn_id: String,
    model: String,
    level: Level,
    pack: Pack,
    ws_dir: PathBuf,
    dump_path: PathBuf,
    destination: String,
    local: bool,
    tokens_in: u64,
    tokens_out: u64,
}

#[derive(Default)]
pub struct AiRuntime {
    pending: Mutex<Option<Pending>>,
    cancel: Arc<AtomicBool>,
    running: AtomicBool,
}

/// One AI run at a time: two runs would each pass the budget against the same spend and
/// overwrite each other's `ai.json`. Cleared on every exit.
struct OneRun<'a>(&'a AtomicBool);

impl<'a> OneRun<'a> {
    fn take(flag: &'a AtomicBool) -> Cmd<Self> {
        flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self(flag))
            .map_err(|_| BUSY.to_owned())
    }
}

impl Drop for OneRun<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

const BUSY: &str = "Another AI request is running. Wait for it or cancel it.";

#[derive(Serialize)]
pub struct Detected {
    kind: Kind,
    path: String,
}

#[derive(Serialize)]
pub struct Preview {
    id: String,
    kind: Kind,
    destination: String,
    confirm_name: String,
    local: bool,
    connection: String,
    model: String,
    level: Level,
    findings: usize,
    snippets: usize,
    snippet_lines: usize,
    values_shown: u32,
    masked: u32,
    masked_by_reason: BTreeMap<String, u32>,
    instruction_like: u32,
    tokens_in: u64,
    tokens_out: u64,
    cost_usd: Option<f64>,
    quota_note: Option<String>,
    budget_usd: f64,
    spent_usd: f64,
    needs_consent: bool,
    payload: String,
}

#[derive(Serialize)]
pub struct RunResult {
    assessments: Vec<Assessment>,
    failed: Vec<(String, String)>,
    spent_usd: f64,
    budget_usd: f64,
    /// Set when the results were obtained but could not be saved to `ai.json`.
    warning: Option<String>,
    chat: Option<ChatTurn>,
    story: Option<StoryClaims>,
    analysis: Option<AiAnalysis>,
    /// Why a chat, story or analysis run produced nothing.
    failed_reason: Option<String>,
    /// Assess only: AI suggestions the engine confirmed, and the ones it rejected with the reason.
    suggestions: Vec<AiSuggestion>,
    rejected: Vec<Rejected>,
    /// What this run used: tokens as the provider reported them, and the cost when the price is known.
    tokens_in: u64,
    tokens_out: u64,
    cost_usd: Option<f64>,
}

fn parse_task(task: &str) -> Cmd<Option<Task>> {
    match task {
        "assess" => Ok(None),
        "chat" => Ok(Some(Task::Chat)),
        "story" => Ok(Some(Task::Story)),
        "analysis" => Ok(Some(Task::Analysis)),
        _ => Err(format!("Unknown AI task: {}", clean(task, 40))),
    }
}

fn task_name(t: Option<Task>) -> &'static str {
    match t {
        None => "assess",
        Some(Task::Chat) => "chat",
        Some(Task::Story) => "story",
        Some(Task::Analysis) => "analysis",
    }
}

fn model_for(c: &Connection, t: Option<Task>) -> &str {
    match t {
        None => &c.models.assessment,
        Some(Task::Chat) => &c.models.chat,
        Some(Task::Story) => &c.models.summary,
        // The deepest task: the model chosen for assessments.
        Some(Task::Analysis) => &c.models.assessment,
    }
}

/// The cleaned chat question: non-empty and at most 2000 characters.
fn chat_question(q: Option<&str>) -> Cmd<String> {
    // Count after trimming, so a long question is refused rather than silently cut.
    let q = clean(q.unwrap_or_default(), usize::MAX);
    let q = q.trim();
    if q.is_empty() {
        return Err("Type a question first.".into());
    }
    if q.chars().count() > MAX_QUESTION {
        return Err(format!("Keep the question to {MAX_QUESTION} characters."));
    }
    Ok(q.to_owned())
}

/// Chips narrow the pack to existing findings; none given means all findings.
fn chip_filter(chips: Option<Vec<String>>, ids: &[&str]) -> Cmd<Option<BTreeSet<String>>> {
    let Some(chips) = chips.filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    let keep: BTreeSet<String> = chips
        .into_iter()
        .filter(|c| ids.contains(&c.as_str()))
        .collect();
    if keep.is_empty() {
        return Err(NO_CHIP.into());
    }
    Ok(Some(keep))
}

/// What a chat or story run adds to `ai.json`.
fn talk_result(
    task: Task,
    out: &talk::TalkOutcome,
    question: &str,
    conn_label: &str,
    model: &str,
    sent: Option<Level>,
) -> (Option<ChatTurn>, Option<StoryClaims>) {
    if out.failed.is_some() {
        return (None, None);
    }
    match task {
        Task::Chat => (
            Some(talk::turn(
                question,
                out.claims.clone(),
                conn_label,
                model,
                sent,
            )),
            None,
        ),
        Task::Story => (
            None,
            Some(StoryClaims {
                claims: out.claims.clone(),
                connection: conn_label.to_owned(),
                model: model.to_owned(),
                at: now_rfc3339(),
                playbook: ai_core::playbook::PLAYBOOK_VERSION.to_owned(),
            }),
        ),
        Task::Analysis => (None, None),
    }
}

/// What an analysis run adds to `ai.json`: the summary and issues, or nothing when it failed.
fn analysis_result(
    task: Task,
    out: &talk::TalkOutcome,
    conn_label: &str,
    model: &str,
) -> Option<AiAnalysis> {
    (task == Task::Analysis && out.failed.is_none()).then(|| AiAnalysis {
        summary: out.claims.clone(),
        issues: out.issues.clone(),
        connection: conn_label.to_owned(),
        model: model.to_owned(),
        at: now_rfc3339(),
        playbook: ai_core::playbook::PLAYBOOK_VERSION.to_owned(),
        tokens_in: out.tokens_in,
        tokens_out: out.tokens_out,
    })
}

/// Audit first; a failed row leaves the history in place.
fn clear_chat(ws: &Workspace) -> Cmd<AiState> {
    let ev = AuditEvent {
        kind: AuditKind::Setting,
        channel: Some(Channel::Ui),
        target: "ai-chat".into(),
        bytes: 0,
        masked_count: 0,
        reasons: vec![],
        detail: "chat history deleted".into(),
    };
    audit(ws, &ev).map_err(es)?;
    let mut ai = store::load(&ws.dir).map_err(es)?;
    ai.chat.clear();
    store::save(&ws.dir, &ai).map_err(es)?;
    Ok(ai)
}

fn random_id() -> String {
    use std::hash::BuildHasher;
    let h = std::collections::hash_map::RandomState::new().hash_one(std::process::id());
    format!("{h:016x}")
}

fn is_cli(k: Kind) -> bool {
    matches!(k, Kind::ClaudeCode | Kind::Codex)
}

fn es(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn load_config() -> Cmd<Config> {
    conn::load(&workspace::root()).map_err(es)
}

fn save_config(c: &Config) -> Cmd<()> {
    conn::save(&workspace::root(), c).map_err(es)
}

fn upsert(cfg: &mut Config, c: &Connection) {
    match cfg.connections.iter_mut().find(|x| x.id == c.id) {
        Some(x) => *x = c.clone(),
        None => cfg.connections.push(c.clone()),
    }
}

/// Save a connection; the first one saved while none is active becomes active.
fn add(cfg: &mut Config, c: &Connection) {
    upsert(cfg, c);
    if cfg.active.is_none() {
        cfg.active = Some(c.id.clone());
    }
}

fn active(cfg: &Config) -> Option<Connection> {
    let id = cfg.active.as_deref()?;
    cfg.connections.iter().find(|c| c.id == id).cloned()
}

fn exe_for(kind: Kind) -> Option<PathBuf> {
    cli::detect()
        .into_iter()
        .find(|(k, _)| *k == kind)
        .map(|(_, p)| p)
}

fn consent_for(conn: &Connection, model: &str, level: Level) -> Consent {
    Consent {
        connection_id: conn.id.clone(),
        model: model.to_owned(),
        level,
        destination: conn.destination(),
    }
}

/// Consent is per (connection, model, level, destination). A loopback address is not proof that
/// the listener is the user's own model server, so local connections ask too (once, if remembered).
pub fn needs_consent(conn: &Connection, model: &str, level: Level, state: &AiState) -> bool {
    !state.consents.contains(&consent_for(conn, model, level))
}

/// Server-side gate: a send that needs consent goes out only after the dialog's Send or a remembered choice.
pub fn consent_gate(
    conn: &Connection,
    model: &str,
    level: Level,
    state: &AiState,
    consent: bool,
    remember: bool,
) -> Cmd<()> {
    if needs_consent(conn, model, level, state) && !consent && !remember {
        return Err(format!("Confirm sending to {} first.", conn.destination()));
    }
    Ok(())
}

/// Pack reason keys back to `privacy::Reason`; unknown keys are skipped.
fn reasons(by: &BTreeMap<String, u32>) -> Vec<privacy::Reason> {
    by.keys()
        .filter_map(|k| serde_json::from_value(Value::String(k.clone())).ok())
        .collect()
}

/// After a send: the spend is saved first, on its own, so a later failure never undercounts the budget.
#[allow(clippy::too_many_arguments)]
fn persist(
    dir: &Path,
    spend: f64,
    consent: Option<Consent>,
    ok: &[Assessment],
    chat: Option<&ChatTurn>,
    story: Option<&StoryClaims>,
    analysis: Option<&AiAnalysis>,
    suggestions: Option<(&[AiSuggestion], &[Rejected])>,
) -> Cmd<AiState> {
    let mut ai = store::load(dir).map_err(es)?;
    if spend > 0.0 {
        ai.spent_usd += spend;
        store::save(dir, &ai).map_err(es)?;
    }
    if let Some(c) = consent
        && !ai.consents.contains(&c)
    {
        ai.consents.push(c);
    }
    for a in ok {
        ai.assessments.insert(a.finding_id.clone(), a.clone());
    }
    if let Some(t) = chat {
        ai.push_turn(t.clone());
    }
    if let Some(s) = story {
        ai.story = Some(s.clone());
    }
    if let Some(a) = analysis {
        ai.analysis = Some(a.clone());
    }
    if let Some((s, r)) = suggestions {
        ai.set_suggestions(s.to_vec(), r.to_vec());
    }
    store::save(dir, &ai).map_err(es)?;
    Ok(ai)
}

/// The run must send exactly what was previewed: same id, and the active connection unchanged.
pub fn check_pending(p: Option<&Pending>, id: &str, active: Option<&Connection>) -> Cmd<()> {
    match (p, active) {
        (Some(p), Some(c))
            if p.id == id
                && c.id == p.conn_id
                && model_for(c, p.task) == p.model
                && c.destination() == p.destination
                && c.is_local() == p.local =>
        {
            Ok(())
        }
        _ => Err(EXPIRED.into()),
    }
}

/// Audit first; if the row can't be written, `send` never runs.
pub fn run_audited<T>(
    ws: &Workspace,
    ev: &AuditEvent,
    send: impl FnOnce() -> Result<T, AiError>,
) -> Result<T, AiError> {
    audit(ws, ev).map_err(|e| AiError::Audit(e.to_string()))?;
    send()
}

/// One audit row per AI call, with the whole request's size; call 2+ is the repair round.
fn call_event(
    base: &AuditEvent,
    detail: &Value,
    call: u32,
    req: &ai_core::wire::Req,
) -> AuditEvent {
    let mut detail = detail.clone();
    if call > 0 {
        let task = detail["task"].as_str().unwrap_or("assess");
        detail["task"] = format!("{task}-repair").into();
    }
    let schema = req.schema.as_ref().map_or(0, |s| s.to_string().len());
    AuditEvent {
        bytes: (req.system.len() + req.user.len() + schema) as u64,
        detail: detail.to_string(),
        ..base.clone()
    }
}

/// ±8 lines around a 1-based line, clamped to the file.
fn snippet_around(file: &str, text: &str, line: u32) -> Option<Snippet> {
    snippet_near(file, text, line, 8)
}

fn snippet_near(file: &str, text: &str, line: u32, radius: u32) -> Option<Snippet> {
    let lines: Vec<&str> = text.lines().collect();
    let n = u32::try_from(lines.len()).ok()?;
    if n == 0 {
        return None;
    }
    let mid = line.clamp(1, n);
    let start = mid.saturating_sub(radius).max(1);
    let end = mid.saturating_add(radius).min(n);
    let lines = lines.get(start as usize - 1..end as usize)?;
    Some(Snippet {
        file: file.to_owned(),
        start,
        lines: lines.iter().map(|l| (*l).to_owned()).collect(),
    })
}

/// No-data capability check; writes one global audit row before anything leaves.
fn run_probe(c: &mut Connection) -> Cmd<()> {
    let cli = is_cli(c.kind);
    if (cli || !c.is_local()) && !net_allowed() {
        c.tier = None;
        c.probe_note = Some(OFFLINE_NOTE.into());
        return Ok(());
    }
    let exe = if cli {
        match exe_for(c.kind) {
            Some(p) => Some(p),
            None => {
                c.tier = None;
                c.probe_note = Some(format!("{} was not found on PATH.", c.destination()));
                return Ok(());
            }
        }
    } else {
        None
    };
    let key = if cli {
        None
    } else {
        secret::get_key(&c.id).map_err(es)?
    };
    let ev = AuditEvent {
        kind: AuditKind::Egress,
        channel: Some(Channel::Ai),
        target: c.destination(),
        bytes: 0,
        masked_count: 0,
        reasons: vec![],
        detail: json!({"task": "probe", "connection": c.id}).to_string(),
    };
    audit_global(&workspace::root(), &ev)
        .map_err(|e| format!("The audit log could not be written, so nothing was sent: {e}"))?;
    let (tier, note) = match exe {
        Some(exe) => cli::probe_cli(c.kind, &exe),
        None => probe::probe_api(c, key.as_deref()),
    };
    c.tier = tier;
    c.probe_note = Some(note);
    Ok(())
}

async fn dump_workspace(state: &AppState) -> Cmd<(PathBuf, Workspace)> {
    let path = state.dump_path.lock().unwrap().clone();
    let path = path.ok_or_else(|| NO_DUMP.to_string())?;
    let (cache, open, p) = (state.ws.clone(), state.dump_path.clone(), path.clone());
    let ws = blocking(move || cached_workspace(&cache, &open, &p)).await?;
    Ok((path, ws))
}

#[tauri::command]
pub async fn ai_status() -> Cmd<Option<Connection>> {
    Ok(active(&load_config()?))
}

#[tauri::command]
pub async fn ai_connections() -> Cmd<Config> {
    load_config()
}

#[tauri::command]
pub async fn ai_detect() -> Cmd<Vec<Detected>> {
    blocking(|| {
        Ok(cli::detect()
            .into_iter()
            .map(|(kind, p)| Detected {
                kind,
                path: p.display().to_string(),
            })
            .collect())
    })
    .await
}

/// A cloud connection with no key typed and none stored would save as if set up, then fail on first use.
fn missing_key(c: &Connection, key_given: bool, has_stored: bool) -> bool {
    !is_cli(c.kind) && !c.is_local() && !key_given && !has_stored
}

#[tauri::command]
pub async fn ai_save_connection(mut conn: Connection, key: Option<String>) -> Cmd<Connection> {
    blocking(move || {
        if conn.id.trim().is_empty() {
            conn.id = random_id();
        }
        if !is_cli(conn.kind) && conn.url().is_none() {
            return Err("Enter a base URL that starts with http:// or https://.".into());
        }
        let typed = key.as_deref().map(str::trim).filter(|k| !k.is_empty());
        let stored = || !is_cli(conn.kind) && secret::get_key(&conn.id).ok().flatten().is_some();
        if missing_key(&conn, typed.is_some(), typed.is_some() || stored()) {
            return Err("Paste your API key.".into());
        }
        if let Some(k) = typed {
            secret::set_key(&conn.id, k).map_err(es)?;
        }
        let mut cfg = load_config()?;
        add(&mut cfg, &conn);
        save_config(&cfg)?;
        run_probe(&mut conn)?;
        upsert(&mut cfg, &conn);
        save_config(&cfg)?;
        Ok(conn)
    })
    .await
}

#[tauri::command]
pub async fn ai_probe(id: String) -> Cmd<Connection> {
    blocking(move || {
        let mut cfg = load_config()?;
        let mut c = cfg
            .connections
            .iter()
            .find(|c| c.id == id)
            .cloned()
            .ok_or_else(|| "No such AI connection.".to_string())?;
        run_probe(&mut c)?;
        upsert(&mut cfg, &c);
        save_config(&cfg)?;
        Ok(c)
    })
    .await
}

#[tauri::command]
pub async fn ai_remove_connection(id: String) -> Cmd<()> {
    blocking(move || {
        secret::delete_key(&id).map_err(es)?;
        let mut cfg = load_config()?;
        cfg.connections.retain(|c| c.id != id);
        if cfg.active.as_deref() == Some(id.as_str()) {
            cfg.active = None;
        }
        save_config(&cfg)
    })
    .await
}

#[tauri::command]
pub async fn ai_set_active(id: Option<String>) -> Cmd<()> {
    let mut cfg = load_config()?;
    if let Some(id) = &id
        && !cfg.connections.iter().any(|c| &c.id == id)
    {
        return Err("No such AI connection.".into());
    }
    cfg.active = id;
    save_config(&cfg)
}

#[tauri::command]
pub async fn ai_preview(
    task: String,
    level: Level,
    question: Option<String>,
    chips: Option<Vec<String>>,
    state: tauri::State<'_, AppState>,
    rt: tauri::State<'_, AiRuntime>,
) -> Cmd<Preview> {
    let task = parse_task(&task)?;
    let question = match task {
        Some(Task::Chat) => Some(chat_question(question.as_deref())?),
        _ => None,
    };
    let dump = live(&state).await?;
    let open0 = state.dump_path.lock().unwrap().clone();
    let (dump_path, ws) = dump_workspace(&state).await?;
    let conn =
        active(&load_config()?).ok_or_else(|| "Turn on an AI connection first.".to_string())?;
    if conn.tier == Some(Tier::ChatOnly) {
        // Chat and story still need JSON claims, so prose-only connections can't do them either.
        return Err(match task {
            None => "This connection can only chat; assessments need a model that returns JSON.",
            Some(_) => "This connection can't return cited claims.",
        }
        .into());
    }
    let chat_chips = if task == Some(Task::Chat) {
        chips
    } else {
        None
    };
    let ix = state.sources.lock().unwrap().clone();
    let (dump0, ix0) = (dump.clone(), ix.clone());
    let local = conn.is_local();
    let ws_dir = ws.dir.clone();
    let (pack, ai) = blocking(move || {
        let ai = store::load(&ws_dir).map_err(es)?;
        let snip = |class: &str, member: Option<&str>, line: Option<u32>| {
            let ix = ix.as_ref()?;
            let a = ix.anchor(class, member).ok()?;
            let f = ix.read_path(&a.path)?;
            snippet_around(&a.path, &f.text, line.unwrap_or(a.line))
        };
        let findings = dump.findings();
        // The pack never carries the crash finding (its own section does), so it can't be a chip.
        let ids: Vec<&str> = findings
            .findings
            .iter()
            .filter(|f| f.detector != ai_core::pack::CRASH_DETECTOR)
            .map(|f| f.id.as_str())
            .collect();
        let only = chip_filter(chat_chips, &ids)?;
        Ok((pack::build(&dump, level, local, &snip, only.as_ref()), ai))
    })
    .await?;
    // A dump or source folder swapped while the pack was built would mix two analyses.
    let same_dump = current(&state).is_ok_and(|d| Arc::ptr_eq(&d, &dump0));
    let same_path = *state.dump_path.lock().unwrap() == open0 && open0.as_ref() == Some(&dump_path);
    let same_ix = match (&*state.sources.lock().unwrap(), &ix0) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
    };
    if !(same_dump && same_path && same_ix) {
        return Err(EXPIRED.into());
    }
    let model = model_for(&conn, task).to_owned();
    let history = if task == Some(Task::Chat) {
        talk::replayable(&ai.chat, level, local)
    } else {
        vec![]
    };
    // Must match what assess::run / talk::run send on the first call.
    let (system, user, tokens_out) = match task {
        None => (assess::system_prompt(&pack), assess::user_text(), MAX_OUT),
        Some(t) => (
            talk::system_prompt(t, &pack),
            talk::user_text(t, question.as_deref(), &history),
            u64::from(talk::max_tokens(t)),
        ),
    };
    let tokens_in = cost::tokens(&system) + cost::tokens(&user);
    let cli = is_cli(conn.kind);
    let cost_usd = (!cli)
        .then_some(conn.price)
        .flatten()
        .map(|p| cost::usd(&p, tokens_in, tokens_out));
    let quota_note = cli.then(|| {
        let mut s = "Uses your plan quota · 3 turns · 180 s cap".to_owned();
        if conn.kind == Kind::Codex {
            s.push_str(" · Codex can read files on this computer");
        }
        s
    });
    let destination = conn.destination();
    let preview = Preview {
        id: random_id(),
        kind: conn.kind,
        destination: destination.clone(),
        confirm_name: destination.clone(),
        local,
        connection: conn.label.clone(),
        model: model.clone(),
        level,
        findings: pack.findings,
        snippets: pack.snippets,
        snippet_lines: pack.snippet_lines,
        values_shown: pack.values_shown,
        masked: pack.masked,
        masked_by_reason: pack.masked_by_reason.clone(),
        instruction_like: pack.instruction_like,
        tokens_in,
        tokens_out,
        cost_usd,
        quota_note,
        budget_usd: ai.budget_usd,
        spent_usd: ai.spent_usd,
        needs_consent: needs_consent(&conn, &model, level, &ai),
        // The evidence (now in the system prompt), then for chat and story the user text.
        payload: match task {
            None => pack.payload.clone(),
            Some(_) => format!(
                "{}

{user}",
                pack.payload
            ),
        },
    };
    *rt.pending.lock().unwrap() = Some(Pending {
        id: preview.id.clone(),
        task,
        question,
        history,
        user,
        conn_id: conn.id,
        model,
        level,
        pack,
        ws_dir: ws.dir,
        dump_path,
        destination,
        local,
        tokens_in,
        tokens_out,
    });
    Ok(preview)
}

#[tauri::command]
pub async fn ai_run(
    preview_id: String,
    remember: bool,
    consent: bool,
    confirm: Option<String>,
    on_progress: tauri::ipc::Channel<u64>,
    state: tauri::State<'_, AppState>,
    rt: tauri::State<'_, AiRuntime>,
) -> Cmd<RunResult> {
    let _one = OneRun::take(&rt.running)?;
    let conn = active(&load_config()?);
    let open = state.dump_path.lock().unwrap().clone();
    // Checked again (and taken) right before the send, so two runs can't both go out.
    let (level, model, destination, local, tokens, dump_path) = {
        let g = rt.pending.lock().unwrap();
        check_pending(g.as_ref(), &preview_id, conn.as_ref())?;
        let p = g.as_ref().ok_or(EXPIRED)?;
        if open.as_deref() != Some(p.dump_path.as_path()) {
            return Err(EXPIRED.into());
        }
        let tokens = (p.tokens_in, p.tokens_out);
        (
            p.level,
            p.model.clone(),
            p.destination.clone(),
            p.local,
            tokens,
            p.dump_path.clone(),
        )
    };
    let conn = conn.ok_or(EXPIRED)?;
    if level == Level::Full && !local && confirm.as_deref().map(str::trim) != Some(&destination) {
        return Err("Type the destination name to send full values.".into());
    }
    if !local && !net_allowed() {
        return Err(AiError::Offline(destination).to_string());
    }
    let (cache, open_p) = (state.ws.clone(), state.dump_path.clone());
    let ws = blocking(move || cached_workspace(&cache, &open_p, &dump_path)).await?;
    let ai = store::load(&ws.dir).map_err(es)?;
    consent_gate(&conn, &model, level, &ai, consent, remember)?;
    let cli = is_cli(conn.kind);
    // The current price over the previewed tokens: an edited price can't slip past the budget.
    let price = conn.price.filter(|_| !cli);
    match price {
        // ×2: the repair round counts too.
        Some(pr) => {
            let est = cost::usd(&pr, tokens.0, tokens.1);
            cost::check_budget(ai.spent_usd, ai.budget_usd, est * 2.0)?
        }
        None if !cli && !local => {
            return Err("Set a price for this connection to enforce the budget.".into());
        }
        None => {}
    }
    let exe = if cli {
        Some(exe_for(conn.kind).ok_or_else(|| format!("{destination} was not found on PATH."))?)
    } else {
        None
    };
    let key = if cli {
        None
    } else {
        secret::get_key(&conn.id).map_err(es)?
    };
    let p = {
        let mut g = rt.pending.lock().unwrap();
        check_pending(g.as_ref(), &preview_id, Some(&conn))?;
        g.take().ok_or(EXPIRED)?
    };
    if p.ws_dir != ws.dir {
        return Err(EXPIRED.into());
    }
    let mut detail = json!({
        "connection": conn.id,
        "model": p.model,
        "task": task_name(p.task),
        "level": p.level,
        "preview": p.id,
    });
    if cli {
        let schema = match p.task {
            None => assess::assess_schema(),
            Some(t) => talk::schema(t),
        };
        detail["argv"] = cli::argv(conn.kind, Path::new("<scratch>"), &schema)
            .join(" ")
            .into();
    }
    let ev = AuditEvent {
        kind: AuditKind::Egress,
        channel: Some(Channel::Ai),
        target: p.destination.clone(),
        bytes: 0,
        masked_count: p.pack.masked,
        reasons: reasons(&p.pack.masked_by_reason),
        detail: String::new(),
    };
    let remembered = remember.then(|| consent_for(&conn, &p.model, p.level));
    rt.cancel.store(false, Ordering::Relaxed);
    let cancel = rt.cancel.clone();
    let (c2, model, pack, task) = (conn.clone(), p.model, p.pack, p.task);
    // Suggestions are checked against the dump that is open now; none open means none confirmed.
    let dump_now = current(&state).ok();
    let (question, history, user) = (p.question.unwrap_or_default(), p.history, p.user);
    let sent = (!local).then_some(level);
    let out = blocking(move || {
        let mut calls = 0;
        let mut first_audit = None;
        let progress = |n: u64| {
            let _ = on_progress.send(n);
        };
        let mut ask = |req: &ai_core::wire::Req| {
            // The first call must be the previewed text, byte for byte.
            if calls == 0 && req.user != user {
                first_audit = Some(EXPIRED.to_owned());
                return Err(AiError::BadAnswer(EXPIRED.into()));
            }
            let ev = call_event(&ev, &detail, calls, req);
            calls += 1;
            // Chat and story stream over HTTP so the UI can show progress; CLIs ignore it.
            let mut req = req.clone();
            req.stream = task.is_some() && !cli;
            let r = run_audited(&ws, &ev, || {
                ai_core::ask(
                    &c2,
                    key.as_deref(),
                    exe.as_deref(),
                    &model,
                    &req,
                    &cancel,
                    &progress,
                )
            });
            if let (1, Err(e @ AiError::Audit(_))) = (calls, &r) {
                first_audit = Some(e.to_string());
            }
            r
        };
        let out = match task {
            None => {
                let findings = dump_now
                    .as_ref()
                    .map(|d| d.findings().findings.clone())
                    .unwrap_or_default();
                let check = |s: &Suggestion| match &dump_now {
                    Some(d) => verify::check(d, s, &findings),
                    None => Err(Rejected {
                        suggestion: s.clone(),
                        reason: "the dump is no longer open".into(),
                    }),
                };
                let a = assess::run(&mut ask, &pack, &c2.label, &model, &check);
                let tokens = (a.tokens_in, a.tokens_out);
                // No answer at all (network, refusal): keep the previous run's suggestions.
                let sugg = a
                    .answered()
                    .then(|| (a.suggested.clone(), a.rejected.clone()));
                (tokens, a.ok, a.failed, None, None, None, None, sugg)
            }
            Some(t) => {
                let o = talk::run(&mut ask, t, &pack, Some(&question), &history);
                let (chat, story) = talk_result(t, &o, &question, &c2.label, &model, sent);
                let analysis = analysis_result(t, &o, &c2.label, &model);
                (
                    (o.tokens_in, o.tokens_out),
                    vec![],
                    vec![],
                    chat,
                    story,
                    analysis,
                    o.failed,
                    None,
                )
            }
        };
        // Nothing went out at all: fail the command as before, without saving anything.
        match first_audit {
            Some(e) => Err(e),
            None => Ok((out, ws)),
        }
    })
    .await;
    let (
        ((mut tokens_in, mut tokens_out), ok, failed, chat, story, analysis, failed_reason, sugg),
        ws,
    ) = out?;
    // An answer came back but the provider reported no usage (some OpenAI-compatible streams
    // omit it): charge the previewed estimate so the budget still holds.
    let answered = !ok.is_empty() || chat.is_some() || story.is_some() || analysis.is_some();
    if answered && tokens_in == 0 && tokens_out == 0 {
        (tokens_in, tokens_out) = tokens;
    }
    let cost_usd = price.map(|pr| cost::usd(&pr, tokens_in, tokens_out));
    let spend = cost_usd.unwrap_or(0.0);
    let analysis = analysis.map(|a| AiAnalysis {
        tokens_in,
        tokens_out,
        ..a
    });
    // persist reloads ai.json: budget or overrides may have changed while the request ran.
    let saved = persist(
        &ws.dir,
        spend,
        remembered,
        &ok,
        chat.as_ref(),
        story.as_ref(),
        analysis.as_ref(),
        sugg.as_ref().map(|(s, r)| (s.as_slice(), r.as_slice())),
    );
    let (spent_usd, budget_usd, warning) = match saved {
        Ok(s) => (s.spent_usd, s.budget_usd, None),
        Err(e) => (
            ai.spent_usd + spend,
            ai.budget_usd,
            Some(format!("Could not save the AI results: {e}")),
        ),
    };
    Ok(RunResult {
        assessments: ok,
        failed,
        spent_usd,
        budget_usd,
        warning,
        chat,
        story,
        analysis,
        failed_reason,
        suggestions: sugg.as_ref().map(|s| s.0.clone()).unwrap_or_default(),
        rejected: sugg.map(|s| s.1).unwrap_or_default(),
        tokens_in,
        tokens_out,
        cost_usd,
    })
}

#[tauri::command]
pub async fn ai_chat_clear(state: tauri::State<'_, AppState>) -> Cmd<AiState> {
    let (_, ws) = dump_workspace(&state).await?;
    blocking(move || clear_chat(&ws)).await
}

#[tauri::command]
pub fn ai_cancel(rt: tauri::State<'_, AiRuntime>) {
    rt.cancel.store(true, Ordering::Relaxed);
}

/// The Markdown report of the saved analysis, with code excerpts (secrets and personal data
/// masked) from the open source folder, and how many lines were masked.
pub(crate) async fn analysis_markdown(
    state: &AppState,
) -> Cmd<(String, u32, Vec<privacy::Reason>)> {
    let (dump_path, ws) = dump_workspace(state).await?;
    let ix = state.sources.lock().unwrap().clone();
    blocking(move || {
        let ai = store::load(&ws.dir).map_err(es)?;
        let a = ai
            .analysis
            .ok_or_else(|| "Run the AI analysis first.".to_string())?;
        let masked = std::cell::RefCell::new((0u32, Vec::new()));
        let excerpt = |file: &str, line: u32| {
            let f = ix.as_ref()?.read_path(file)?;
            let mut s = snippet_near(file, &f.text, line, 3)?;
            for l in &mut s.lines {
                let r = privacy::redact(&clean(l, usize::MAX), &privacy::Ctx::default());
                if r.masked {
                    let (count, reasons) = &mut *masked.borrow_mut();
                    *count += 1;
                    for x in &r.reasons {
                        if !reasons.contains(x) {
                            reasons.push(*x);
                        }
                    }
                    *l = r.text;
                }
            }
            Some(s)
        };
        let name = dump_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let md = analysis::markdown(&a, &name, &excerpt);
        let (n, reasons) = masked.into_inner();
        Ok((md, n, reasons))
    })
    .await
}

/// The report exactly as Download would write it.
#[tauri::command]
pub async fn ai_analysis_markdown(state: tauri::State<'_, AppState>) -> Cmd<String> {
    Ok(analysis_markdown(&state).await?.0)
}

#[tauri::command]
pub async fn ai_state(state: tauri::State<'_, AppState>) -> Cmd<AiState> {
    let (_, ws) = dump_workspace(&state).await?;
    let dump = current(&state).ok();
    blocking(move || {
        let mut ai = store::load(&ws.dir).map_err(es)?;
        if let Some(d) = dump {
            recheck(&mut ai, &d);
        }
        Ok(ai)
    })
    .await
}

/// Saved suggestions are checked again against the open dump; any that no longer hold are dropped. Until memory
/// analysis has finished they are kept as saved: checking must never start the detectors or a retention build.
fn recheck(ai: &mut AiState, dump: &heap_core::HeapDump) {
    if ai.suggestions.is_empty() || !dump.retention_ready() {
        return;
    }
    let findings = &dump.findings().findings;
    ai.suggestions.retain_mut(
        |s| match verify::check(dump, &s.confirmed.suggestion, findings) {
            Ok(c) => {
                s.confirmed = c;
                true
            }
            Err(_) => false,
        },
    );
}

#[tauri::command]
pub async fn ai_set_budget(usd: f64, state: tauri::State<'_, AppState>) -> Cmd<AiState> {
    if !(usd > 0.0 && usd <= 1000.0) {
        return Err("The budget must be more than $0 and at most $1000.".into());
    }
    let (_, ws) = dump_workspace(&state).await?;
    let mut ai = store::load(&ws.dir).map_err(es)?;
    ai.budget_usd = usd;
    store::save(&ws.dir, &ai).map_err(es)?;
    Ok(ai)
}

#[tauri::command]
pub async fn ai_override(
    finding_id: String,
    label: Option<Label>,
    state: tauri::State<'_, AppState>,
) -> Cmd<AiState> {
    let (_, ws) = dump_workspace(&state).await?;
    let mut ai = store::load(&ws.dir).map_err(es)?;
    match label {
        Some(l) => ai.overrides.insert(finding_id, l),
        None => ai.overrides.remove(&finding_id),
    };
    store::save(&ws.dir, &ai).map_err(es)?;
    Ok(ai)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recheck_keeps_saved_suggestions_until_memory_analysis_is_done() {
        use heap_core::format::sub;
        use heap_core::retention::testdump::DumpBuilder;
        let mut b = DumpBuilder::new(8);
        b.class("java/lang/Object", 0, 0, &[], &[]);
        let small = b.prim_array(8, 16);
        b.root(sub::ROOT_JNI_GLOBAL, small);
        let path = std::env::temp_dir().join(format!("ai-recheck-{}.hprof", std::process::id()));
        std::fs::write(&path, b.bytes()).unwrap();
        let dump = heap_core::HeapDump::open(&path).unwrap();
        let confirmed = verify::Confirmed {
            suggestion: Suggestion::SuspectObject { object_id: small },
            class_name: "byte[]".into(),
            retained_bytes: 50 << 20,
            instances: None,
            elements: None,
        };
        let mut ai = AiState {
            suggestions: vec![AiSuggestion {
                confirmed,
                why: vec![],
                connection: "c".into(),
                model: "m".into(),
                playbook: "oom-1".into(),
                at: "t".into(),
            }],
            ..Default::default()
        };
        recheck(&mut ai, &dump);
        assert_eq!(
            ai.suggestions.len(),
            1,
            "not analysed yet: kept, and nothing was built"
        );
        assert!(!dump.retention_ready());
        dump.build_retention(&|_, _, _| {}).unwrap();
        recheck(&mut ai, &dump);
        assert!(
            ai.suggestions.is_empty(),
            "analysed: a 16-byte array no longer holds up"
        );
    }

    fn conn(url: &str) -> Connection {
        Connection {
            id: "c1".into(),
            base_url: url.into(),
            ..conn::defaults(Kind::OpenAi)
        }
    }

    fn pending(id: &str, c: &Connection) -> Pending {
        Pending {
            id: id.into(),
            task: None,
            question: None,
            history: vec![],
            user: String::new(),
            conn_id: c.id.clone(),
            model: c.models.assessment.clone(),
            level: Level::Redacted,
            pack: pack::build_from(
                &[],
                None,
                &[],
                Level::Redacted,
                false,
                &|_, _, _| None,
                None,
                &pack::Candidates::default(),
            ),
            ws_dir: PathBuf::new(),
            dump_path: PathBuf::new(),
            destination: c.destination(),
            local: c.is_local(),
            tokens_in: 0,
            tokens_out: 0,
        }
    }

    #[test]
    fn consent_matrix() {
        let mut c = conn("https://api.example.com/v1");
        c.models.assessment = "m1".into();
        let mut st = AiState::default();
        assert!(needs_consent(&c, "m1", Level::Redacted, &st));
        st.consents.push(Consent {
            connection_id: "c1".into(),
            model: "m1".into(),
            level: Level::Redacted,
            destination: "api.example.com".into(),
        });
        assert!(!needs_consent(&c, "m1", Level::Redacted, &st));
        assert!(needs_consent(&c, "m2", Level::Redacted, &st));
        assert!(needs_consent(&c, "m1", Level::Full, &st));
        let mut moved = c.clone();
        moved.base_url = "https://other.example.org/v1".into();
        assert!(needs_consent(&moved, "m1", Level::Redacted, &st));
        // Loopback is not trusted by itself: it asks once, then a remembered consent applies.
        let local = conn("http://127.0.0.1:11434/v1");
        let mut st = AiState::default();
        assert!(needs_consent(&local, "m9", Level::Full, &st));
        st.consents.push(consent_for(&local, "m9", Level::Full));
        assert!(!needs_consent(&local, "m9", Level::Full, &st));
    }

    #[test]
    fn old_consent_without_destination_fails_closed() {
        let c = conn("https://api.example.com/v1");
        let mut st = AiState::default();
        st.consents.push(Consent {
            destination: String::new(),
            ..consent_for(&c, "m", Level::Redacted)
        });
        assert!(needs_consent(&c, "m", Level::Redacted, &st));
    }

    #[test]
    fn a_remote_connection_needs_a_key() {
        let remote = conn("https://api.example.com/v1");
        assert!(
            missing_key(&remote, false, false),
            "new, nothing typed, nothing stored"
        );
        assert!(!missing_key(&remote, true, false), "a key was typed");
        assert!(
            !missing_key(&remote, false, true),
            "editing keeps the stored key"
        );
        assert!(
            !missing_key(&conn("http://localhost:11434/v1"), false, false),
            "a model on this computer needs none"
        );
    }

    #[test]
    fn consent_gate_matrix() {
        let c = conn("https://api.example.com/v1");
        let none = AiState::default();
        let err = consent_gate(&c, "m", Level::Redacted, &none, false, false).unwrap_err();
        assert_eq!(err, "Confirm sending to api.example.com first.");
        assert!(consent_gate(&c, "m", Level::Redacted, &none, true, false).is_ok());
        assert!(consent_gate(&c, "m", Level::Redacted, &none, false, true).is_ok());
        let mut st = AiState::default();
        st.consents.push(consent_for(&c, "m", Level::Redacted));
        assert!(consent_gate(&c, "m", Level::Redacted, &st, false, false).is_ok());
        assert!(consent_gate(&c, "m", Level::Full, &st, false, false).is_err());
        let local = conn("http://localhost:11434/v1");
        assert!(consent_gate(&local, "m", Level::Full, &none, false, false).is_err());
        assert!(consent_gate(&local, "m", Level::Full, &none, true, false).is_ok());
    }

    #[test]
    fn reasons_map_back_and_skip_unknown() {
        let by: BTreeMap<String, u32> = [
            ("password".to_string(), 2),
            ("bogus".to_string(), 1),
            ("jwt".to_string(), 1),
        ]
        .into_iter()
        .collect();
        let r = reasons(&by);
        assert_eq!(r.len(), 2);
        assert!(r.contains(&privacy::Reason::Password) && r.contains(&privacy::Reason::Jwt));
    }

    #[test]
    fn persist_saves_spend_and_results_or_errors() {
        let d = std::env::temp_dir().join(format!("ai-persist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let c = consent_for(&conn("https://api.example.com/v1"), "m", Level::Redacted);
        let s = persist(&d, 0.25, Some(c.clone()), &[], None, None, None, None).unwrap();
        assert_eq!((s.spent_usd, s.consents.len()), (0.25, 1));
        let s = persist(&d, 0.25, Some(c), &[], None, None, None, None).unwrap();
        assert_eq!((s.spent_usd, s.consents.len()), (0.5, 1));
        std::fs::remove_dir_all(&d).ok();
        let f = std::env::temp_dir().join(format!("ai-persist-file-{}", std::process::id()));
        std::fs::write(&f, b"x").unwrap();
        assert!(persist(&f, 0.1, None, &[], None, None, None, None).is_err());
        std::fs::remove_file(f).ok();
    }

    #[test]
    fn stale_or_changed_preview_is_refused() {
        let c = conn("https://api.example.com/v1");
        let p = pending("abc", &c);
        assert!(check_pending(Some(&p), "abc", Some(&c)).is_ok());
        assert_eq!(
            check_pending(Some(&p), "old", Some(&c)).unwrap_err(),
            EXPIRED
        );
        assert!(check_pending(None, "abc", Some(&c)).is_err());
        assert!(check_pending(Some(&p), "abc", None).is_err());
        let mut m = c.clone();
        m.models.assessment = "other".into();
        assert!(check_pending(Some(&p), "abc", Some(&m)).is_err());
        let mut d = c.clone();
        d.base_url = "https://evil.example.org/v1".into();
        assert!(check_pending(Some(&p), "abc", Some(&d)).is_err());
        let mut other = c.clone();
        other.id = "c2".into();
        assert!(check_pending(Some(&p), "abc", Some(&other)).is_err());
    }

    #[test]
    fn audit_failure_sends_nothing() {
        let f = std::env::temp_dir().join(format!("ai-ws-file-{}", std::process::id()));
        std::fs::write(&f, b"x").unwrap();
        let ws = Workspace {
            dir: f.clone(),
            key: "k".into(),
        };
        let ev = AuditEvent {
            kind: AuditKind::Egress,
            channel: Some(Channel::Ai),
            target: "api.example.com".into(),
            bytes: 1,
            masked_count: 0,
            reasons: vec![],
            detail: String::new(),
        };
        let r: Result<(), AiError> =
            run_audited(&ws, &ev, || panic!("sent despite a failed audit"));
        assert!(r.unwrap_err().to_string().contains("nothing was sent"));
        std::fs::remove_file(f).ok();
    }

    #[test]
    fn audited_send_runs_after_the_row() {
        let d = std::env::temp_dir().join(format!("ai-ws-ok-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ws = Workspace {
            dir: d.clone(),
            key: "k".into(),
        };
        let ev = AuditEvent {
            kind: AuditKind::Egress,
            channel: Some(Channel::Ai),
            target: "t".into(),
            bytes: 0,
            masked_count: 0,
            reasons: vec![],
            detail: String::new(),
        };
        assert_eq!(run_audited(&ws, &ev, || Ok(7)).unwrap(), 7);
        assert!(d.join("meta.sqlite").is_file());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn first_saved_connection_becomes_active() {
        let mut cfg = Config::default();
        add(&mut cfg, &conn("https://a.example.com"));
        assert_eq!(cfg.active.as_deref(), Some("c1"));
        let mut other = conn("https://b.example.com");
        other.id = "c2".into();
        add(&mut cfg, &other);
        assert_eq!(
            (cfg.active.as_deref(), cfg.connections.len()),
            (Some("c1"), 2)
        );
    }

    #[test]
    fn every_call_is_audited_with_its_full_size() {
        let d = std::env::temp_dir().join(format!("ai-ws-calls-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ws = Workspace {
            dir: d.clone(),
            key: "k".into(),
        };
        let base = AuditEvent {
            kind: AuditKind::Egress,
            channel: Some(Channel::Ai),
            target: "t".into(),
            bytes: 0,
            masked_count: 0,
            reasons: vec![],
            detail: String::new(),
        };
        let req = ai_core::wire::Req {
            system: "sys".into(),
            user: "user".into(),
            schema: Some(json!({"a": 1})),
            max_tokens: 1,
            tool_probe: false,
            stream: false,
        };
        let detail = json!({"task": "assess"});
        let first = call_event(&base, &detail, 0, &req);
        assert_eq!(first.bytes, 3 + 4 + 7);
        assert!(first.detail.contains("\"assess\""));
        let repair = call_event(&base, &detail, 1, &req);
        assert!(repair.detail.contains("\"assess-repair\""));
        assert!(run_audited(&ws, &repair, || Ok(())).is_ok());
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn snippet_is_clamped() {
        let text: String = (1..=20).map(|i| format!("l{i}\n")).collect();
        let s = snippet_around("A.java", &text, 3).unwrap();
        assert_eq!((s.start, s.lines.len()), (1, 11));
        let s = snippet_around("A.java", &text, 15).unwrap();
        assert_eq!(
            (s.start, s.lines.first().map(String::as_str)),
            (7, Some("l7"))
        );
        assert_eq!(s.lines.last().map(String::as_str), Some("l20"));
        let s = snippet_around("A.java", &text, 999).unwrap();
        assert_eq!(s.start, 12);
        assert_eq!(snippet_around("A.java", &text, 0).unwrap().start, 1);
        assert!(snippet_around("A.java", "", 5).is_none());
    }

    #[test]
    fn random_ids_are_16_hex_and_differ() {
        let (a, b) = (random_id(), random_id());
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn chat_question_is_cleaned_and_bounded() {
        assert_eq!(chat_question(None).unwrap_err(), "Type a question first.");
        assert!(chat_question(Some(" \u{1b}\u{202E} ")).is_err());
        assert_eq!(chat_question(Some(" wh\u{1b}y? ")).unwrap(), "why?");
        assert!(chat_question(Some(&"x".repeat(2000))).is_ok());
        assert!(chat_question(Some(&"x".repeat(2001))).is_err());
        assert!(chat_question(Some(&format!(" {}", "x".repeat(2001)))).is_err());
    }

    #[test]
    fn one_run_at_a_time() {
        let flag = AtomicBool::new(false);
        let a = OneRun::take(&flag).unwrap();
        assert_eq!(OneRun::take(&flag).err().as_deref(), Some(BUSY));
        drop(a);
        assert!(OneRun::take(&flag).is_ok());
    }

    #[test]
    fn chips_keep_existing_findings_only() {
        let ids = ["f1", "f2"];
        assert_eq!(chip_filter(None, &ids).unwrap(), None);
        assert_eq!(chip_filter(Some(vec![]), &ids).unwrap(), None);
        assert_eq!(
            chip_filter(Some(vec!["nope".into()]), &ids).unwrap_err(),
            NO_CHIP
        );
        let got = chip_filter(Some(vec!["nope".into(), "f2".into()]), &ids).unwrap();
        assert_eq!(got, Some(["f2".to_owned()].into()));
    }

    #[test]
    fn pending_checks_the_task_model() {
        let mut c = conn("https://api.example.com/v1");
        c.models.chat = "chat-m".into();
        let mut p = pending("abc", &c);
        p.task = Some(Task::Chat);
        assert!(check_pending(Some(&p), "abc", Some(&c)).is_err());
        p.model = "chat-m".into();
        assert!(check_pending(Some(&p), "abc", Some(&c)).is_ok());
        assert_eq!(parse_task("story").unwrap(), Some(Task::Story));
        assert!(parse_task("tools").is_err());
    }

    fn talk_pack() -> Pack {
        Pack {
            payload: "EVIDENCE".into(),
            citable: pack::Citable {
                objects: [7].into(),
                ..Default::default()
            },
            findings: 0,
            snippets: 0,
            snippet_lines: 0,
            values_shown: 0,
            masked: 0,
            masked_by_reason: BTreeMap::new(),
            instruction_like: 0,
        }
    }

    fn scripted(task: Task, claims: usize) -> talk::TalkOutcome {
        let claim = json!({"text":"t","kind":"observed","citations":[{"kind":"object","id":7}]});
        let answer = ai_core::wire::Answer {
            text: String::new(),
            json: Some(json!({"claims": vec![claim; claims]})),
            tool_called: false,
            tokens_in: 3,
            tokens_out: 2,
        };
        let mut users = vec![];
        let out = talk::run(
            &mut |r: &ai_core::wire::Req| {
                users.push(r.user.clone());
                Ok(answer.clone())
            },
            task,
            &talk_pack(),
            Some("why?"),
            &[],
        );
        // The run's first call is the text the preview showed.
        assert_eq!(users[0], talk::user_text(task, Some("why?"), &[]));
        out
    }

    #[test]
    fn chat_run_stores_a_turn_and_story_replaces() {
        let d = std::env::temp_dir().join(format!("ai-talk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let out = scripted(Task::Chat, 1);
        let (chat, story) = talk_result(Task::Chat, &out, "why?", "conn", "m", None);
        assert!(story.is_none());
        let s = persist(&d, 0.1, None, &[], chat.as_ref(), None, None, None).unwrap();
        assert_eq!(s.chat.len(), 1);
        assert_eq!(
            (s.chat[0].question.as_str(), s.chat[0].model.as_str()),
            ("why?", "m")
        );
        assert_eq!(store::load(&d).unwrap().chat, s.chat);
        // A failed answer stores nothing.
        let bad = scripted(Task::Chat, 9);
        assert!(bad.failed.is_some());
        assert_eq!(
            talk_result(Task::Chat, &bad, "q", "c", "m", None),
            (None, None)
        );
        let (_, story) = talk_result(Task::Story, &scripted(Task::Story, 2), "", "c", "m", None);
        let s = persist(&d, 0.0, None, &[], None, story.as_ref(), None, None).unwrap();
        assert_eq!((s.chat.len(), s.story.unwrap().claims.len()), (1, 2));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn an_analysis_run_is_stored_and_a_failed_one_is_not() {
        let d = std::env::temp_dir().join(format!("ai-analysis-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let claim = json!({"text":"t","kind":"observed","citations":[{"kind":"object","id":7}]});
        let issue = json!({"title":"Holder","finding_id":null,"severity":"high","where":[claim],"why":[claim],"flow":[claim],
            "fix":[{"text":"Bound it.","kind":"inferred","citations":[{"kind":"class","name":"com.a.B"}]}]});
        let mut pack = talk_pack();
        pack.citable.classes.insert("com.a.B".into());
        let go = |body: Value| {
            let a = ai_core::wire::Answer {
                text: String::new(),
                json: Some(body),
                tool_called: false,
                tokens_in: 1,
                tokens_out: 1,
            };
            talk::run(
                &mut |_: &ai_core::wire::Req| Ok(a.clone()),
                Task::Analysis,
                &pack,
                None,
                &[],
            )
        };
        assert!(
            analysis_result(
                Task::Analysis,
                &go(json!({"summary":[],"issues":[]})),
                "c",
                "m"
            )
            .is_none()
        );
        let a = analysis_result(
            Task::Analysis,
            &go(json!({"summary":[claim],"issues":[issue]})),
            "Claude Code",
            "m",
        )
        .unwrap();
        assert_eq!(
            (a.issues.len(), a.connection.as_str(), a.playbook.as_str()),
            (1, "Claude Code", ai_core::playbook::PLAYBOOK_VERSION)
        );
        let s = persist(&d, 0.0, None, &[], None, None, Some(&a), None).unwrap();
        assert_eq!(store::load(&d).unwrap().analysis, s.analysis);
        assert_eq!(parse_task("analysis").unwrap(), Some(Task::Analysis));
        std::fs::remove_dir_all(d).ok();
    }

    #[test]
    fn clear_chat_is_audited_first() {
        let d = std::env::temp_dir().join(format!("ai-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut st = AiState::default();
        st.push_turn(talk::turn("q", vec![], "c", "m", None));
        store::save(&d, &st).unwrap();
        let ws = Workspace {
            dir: d.clone(),
            key: "k".into(),
        };
        // An unwritable audit log refuses and keeps the history.
        std::fs::create_dir_all(d.join("meta.sqlite")).unwrap();
        assert!(clear_chat(&ws).is_err());
        assert_eq!(store::load(&d).unwrap().chat.len(), 1);
        std::fs::remove_dir_all(d.join("meta.sqlite")).unwrap();
        assert!(clear_chat(&ws).unwrap().chat.is_empty());
        assert!(store::load(&d).unwrap().chat.is_empty());
        let log = std::fs::read(d.join("meta.sqlite")).unwrap();
        assert!(log.windows(20).any(|w| w == b"chat history deleted"));
        std::fs::remove_dir_all(d).ok();
    }
}
