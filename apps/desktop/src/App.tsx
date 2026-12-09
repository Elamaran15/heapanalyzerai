import { useEffect, useRef, useState } from "react";
import { FileUp, FolderOpen, RefreshCw } from "lucide-react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { visibleText } from "./ipc/escape";
import { api, bytes, isJdk, type Frame, type Progress as ProgressEvent, type Report, type SearchHit, type DumpCard, type Finding, parseOpenError } from "./ipc/api";
import { Group, Panel, Separator, usePanelRef } from "react-resizable-panels";
import { useApplyTheme, usePrefs } from "./state/prefs";
import { registerCommand } from "./app/commands";
import { installKeymap } from "./app/keymap";
import { CommandPalette, openPalette } from "./shell/CommandPalette";
import { useThreads } from "./ipc/queries";
import { ThreadsView } from "./features/threads/ThreadsView";
import { threadLabel } from "./features/threads/threadLabel";
import { parseHash, toHash, type NavTarget } from "./app/router";
import { useSelection } from "./state/selection";
import { sanitizeSizes, useWorkspace, type Tab } from "./state/workspace";
import { ActivityBar, type ActivityId } from "./shell/ActivityBar";
import { Breadcrumbs } from "./shell/Breadcrumbs";
import { EditorTabs } from "./shell/EditorTabs";
import { SidePanel } from "./shell/SidePanel";
import { StatusBar, type StatusItem } from "./shell/StatusBar";
import { TitleBar } from "./shell/TitleBar";
import { useQueryClient } from "@tanstack/react-query";
import { CodeView } from "./features/code/CodeView";
import { Explorer } from "./features/code/Explorer";
import { DumpCardPanel, Welcome } from "./shell/Welcome";
import { Progress, addProgress } from "./shell/Progress";
import { SecureDeleteDialog, openSecureDelete } from "./ui/SecureDelete";
import { McpApproval } from "./ui/McpApproval";
import { useBackgroundLoad } from "./state/background";
import { ErrorState } from "./ui/ErrorState";
import { StoryView } from "./features/story/StoryView";
import { HistogramView } from "./features/memory/HistogramView";
import { AiPanel } from "./shell/AiPanel";
import { AiReportView } from "./features/ai/AiReport";
import { ObjectInspector } from "./features/inspector/ObjectInspector";
import { GlossaryView } from "./features/glossary/GlossaryView";
import { FindingsView } from "./features/findings/FindingsView";
import { FindingDetail } from "./features/findings/FindingDetail";
import { SEVERITY_LABEL } from "./features/findings/model";
import { useMemoryView } from "./state/memory";
import { refreshNote, refreshSourceViews, sourceStatus } from "./features/code/sourceRefresh";

type View = "overview" | "code" | "threads" | "histogram" | "ai" | "ai-report" | "glossary" | "findings" | "finding";

const TAB_FOR: Record<ActivityId, Tab> = {
  story: { id: "story", kind: "story", title: "Incident story" },
  threads: { id: "threads", kind: "threads", title: "Threads" },
  code: { id: "code", kind: "file", title: "Code" },
  memory: { id: "memory", kind: "memory", title: "Memory" },
  ai: { id: "ai", kind: "ai", title: "AI assistant" },
  findings: { id: "findings", kind: "findings", title: "Findings" },
};
const GLOSSARY_TAB: Tab = { id: "glossary", kind: "glossary", title: "Glossary" };
const AI_REPORT_TAB: Tab = { id: "ai-report", kind: "ai-report", title: "AI report" };
const VIEW_FOR: Record<Tab["kind"], View> = { story: "overview", threads: "threads", thread: "threads", file: "code", memory: "histogram", ai: "ai", "ai-report": "ai-report", glossary: "glossary", findings: "findings", finding: "finding" };
// The tab a deep link lands on.
function tabForTarget(t: NavTarget): Tab {
  if (t.file) return TAB_FOR.code;
  if (t.object != null) return TAB_FOR.memory;
  if (t.thread != null) return { id: `thread:${t.thread}`, kind: "thread", title: `Thread ${t.thread}`, ref: { thread: t.thread } };
  return TAB_FOR.story;
}
// The glossary has no activity-bar entry, so nothing there is marked current.
const ACTIVITY_FOR: Partial<Record<Tab["kind"], ActivityId>> = { story: "story", threads: "threads", thread: "threads", file: "code", memory: "memory", ai: "ai", "ai-report": "ai" };
ACTIVITY_FOR.findings = "findings";
ACTIVITY_FOR.finding = "findings";

export default function App() {
  useApplyTheme();
  const [report, setReport] = useState<Report | null>(null);
  const [dragging, setDragging] = useState(false);
  const { tabs, active, open: openTab, close: closeTab, activate, setSizes } = useWorkspace();
  // Activating a tab that carries a target (a thread) makes that target the selection.
  const goTab = (id: string) => {
    activate(id);
    const ref = useWorkspace.getState().tabs.find((t) => t.id === id)?.ref;
    if (ref) useSelection.getState().select(ref);
  };
  const closeAndSync = (id: string) => {
    closeTab(id);
    const w = useWorkspace.getState();
    const ref = w.tabs.find((t) => t.id === w.active)?.ref;
    if (ref) useSelection.getState().select(ref);
  };
  const activeTab = tabs.find((t) => t.id === active) ?? null;
  const view: View = activeTab ? VIEW_FOR[activeTab.kind] : "overview";
  const [initialSizes] = useState(() => sanitizeSizes(useWorkspace.getState().sizes.main, 2));
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<{ title: string; message: string } | null>(null);
  // Stages reported while a dump opens; null when none is opening.
  const [opening, setOpening] = useState<ProgressEvent[] | null>(null);
  const [card, setCard] = useState<DumpCard | null>(null);
  const queryClient = useQueryClient();
  const [sources, setSources] = useState<{ root: string; java_files: number } | null>(null);
  const sel = useSelection();

  async function openDump() {
    const path = await open({ multiple: false, filters: [{ name: "Heap dump", extensions: ["hprof", "bin", "dump", "gz", "tgz", "zip"] }] });
    if (typeof path === "string") await openDumpAt(path);
  }

  // A ref, not state: it must block a second open (drop, retry, StrictMode) before React re-renders.
  const opened = useRef(false);
  const background = useBackgroundLoad((s) => s.progress);
  const setBackground = useBackgroundLoad((s) => s.set);
  // Which open is current: an older open's late progress must not reach the status bar of a newer one.
  const openSeq = useRef(0);
  async function openDumpAt(path: string) {
    if (opened.current) return;
    opened.current = true;
    setError(null);
    setBusy("Reading the heap dump…");
    setOpening([]);
    setCard(null);
    setBackground(null);
    const seq = ++openSeq.current;
    try {
      const r = await api.openDump(path, (p) => {
        // A reopen from the saved summary keeps reporting after it resolves: the full heap loads behind it.
        if (seq !== openSeq.current) return;
        if (p.stage === "background" || p.stage === "background_failed") return setBackground(p);
        if (p.stage === "done") setBackground(null);
        setOpening((o) => o && addProgress(o, p));
      });
      setCard(await api.dumpCard());
      // Sources added in the Welcome panel (or restored at startup) are what the Code view reads.
      const rows = await api.listSources();
      if (rows.length) setSources({ root: rows[0].label, java_files: rows.reduce((n, s) => n + s.files, 0) });
      queryClient.removeQueries(); // keys are dump-path scoped and never stale; a reopened path must refetch
      setReport(r);
      useWorkspace.getState().reset();
      useSelection.getState().reset();
      useMemoryView.getState().reset();
    } catch (e) {
      const oe = parseOpenError(e);
      if (oe.kind !== "cancelled") setError({ title: oe.title, message: oe.guidance });
    } finally {
      setBusy(null);
      setOpening(null);
      opened.current = false;
    }
  }

  async function connectSources() {
    const dir = await open({ directory: true, multiple: false });
    if (typeof dir === "string") await connectSourcesAt(dir);
  }

  async function connectSourcesAt(dir: string) {
    setBusy("Indexing source files…");
    let note: string | null = null;
    try {
      const next = await api.setSourceRoot(dir);
      // Re-reading the same folder says what it found, so a refresh that changed nothing still answers.
      if (sources?.root === next.root) note = refreshNote(sources.java_files, next.java_files);
      setSources(next);
      refreshSourceViews(queryClient);
    } catch (e) {
      setError({ title: "That did not work", message: String(e) });
    } finally {
      setBusy(note);
      if (note) setTimeout(() => setBusy((b) => (b === note ? null : b)), 4000);
    }
  }

  // Open a dump passed on the command line ("Open with…"), and accept drag-and-drop.
  useEffect(() => {
    // Saved sources load in the background at startup; an instant reopen can finish first, so show them when they land.
    const restored = api.onSourcesRestored(async () => {
      const rows = await api.listSources();
      if (rows.length) setSources((s) => s ?? { root: rows[0].label, java_files: rows.reduce((n, r) => n + r.files, 0) });
    });
    api.startupRequest().then(async (req) => {
      if (req.sources) await connectSourcesAt(req.sources);
      if (req.dump) await openDumpAt(req.dump);
    });
    const unlisten = getCurrentWebview().onDragDropEvent((e) => {
      setDragging(e.payload.type === "enter" || e.payload.type === "over");
      if (e.payload.type === "drop" && e.payload.paths.length > 0) openDumpAt(e.payload.paths[0]);
    });
    return () => {
      unlisten.then((f) => f());
      restored.then((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function showInCode(f: Frame, thread?: number, index?: number) {
    openTab(TAB_FOR.code);
    useSelection.getState().select({ ...(thread != null ? { thread, frame: index } : {}), file: f.class_name, ...(f.line ? { line: f.line } : {}) });
  }

  // Deep links: the hash follows the selection and the selection follows the hash.
  useEffect(() => {
    const fromHash = () => {
      const t = parseHash(window.location.hash);
      if (!t) return;
      useSelection.getState().select(t);
      const w = useWorkspace.getState();
      const tab = tabForTarget(t);
      if (w.tabs.some((x) => x.id === tab.id)) w.activate(tab.id);
      else w.open(tab);
    };
    fromHash();
    window.addEventListener("hashchange", fromHash);
    const unsub = useSelection.subscribe((sel) => {
      const h = toHash(sel);
      if (h !== "#/" && h !== window.location.hash) window.history.replaceState(null, "", h);
    });
    return () => {
      window.removeEventListener("hashchange", fromHash);
      unsub();
    };
  }, []);

  const dump = report?.summary.path ?? null;
  const threadList = useThreads(dump);
  const sidePanel = usePanelRef();
  const [sideOpen, setSideOpen] = useState(true);

  // A story citation: select the target and open the tab that shows it.
  function go(t: NavTarget) {
    useSelection.getState().select(t);
    openTab(tabForTarget(t));
  }

  function openThread(t: { serial: number; name: string }, frame?: number) {
    useSelection.getState().select({ thread: t.serial, ...(frame != null ? { frame } : {}) });
    openTab({ id: `thread:${t.serial}`, kind: "thread", title: threadLabel(t), ref: { thread: t.serial, ...(frame != null ? { frame } : {}) } });
  }

  const openAiReport = () => openTab(AI_REPORT_TAB);
  function openFinding(f: Finding) {
    const t = visibleText(f.title_plain).text;
    openTab({ id: `finding:${f.id}`, kind: "finding", title: `${SEVERITY_LABEL[f.severity]}: ${t.length > 40 ? t.slice(0, 39) + "…" : t}` });
  }

  function openHit(h: SearchHit) {
    const t = h.target;
    // shortcut: a class pick only opens Memory, when the histogram takes a selection pass the class to it.
    if ("class_name" in t) openTab(TAB_FOR.memory);
    else if (h.kind === "thread" && "thread" in t) openThread({ serial: t.thread, name: h.label });
    else go(t);
  }

  // Commands read live state through refs so the registration runs once.
  const live = useRef({ report, showInCode });
  live.current = { report, showInCode };
  useEffect(() => {
    const loaded = () => !!live.current.report;
    const view = (n: number, id: ActivityId) => ({ id: `view.${id}`, title: `Go to ${TAB_FOR[id].title}`, keys: `$mod+Digit${n}`, when: loaded, run: () => goTab2(TAB_FOR[id]) });
    const goTab2 = (t: Tab) => useWorkspace.getState().open(t);
    registerCommand({ id: "palette.open", title: "Open command palette", keys: "$mod+KeyK|$mod+Shift+KeyP", inInput: true, run: openPalette });
    registerCommand(view(1, "story"));
    registerCommand(view(2, "threads"));
    registerCommand(view(3, "code"));
    registerCommand(view(4, "memory"));
    registerCommand(view(5, "findings"));
    registerCommand({ id: "view.ai", title: "Open AI assistant", when: loaded, run: () => goTab2(TAB_FOR.ai) });
    registerCommand({ id: "view.side", title: "Toggle side panel", keys: "$mod+KeyB", when: loaded, run: () => (sidePanel.current?.isCollapsed() ? sidePanel.current.expand() : sidePanel.current?.collapse()) });
    registerCommand({
      id: "crash.go",
      title: "Go to crash site",
      keys: "$mod+Shift+KeyC",
      when: () => !!live.current.report?.crash_site,
      run: () => {
        const c = live.current.report?.crash_site;
        const f = c?.frames[c.frame_index];
        if (f) live.current.showInCode(f);
      },
    });
    registerCommand({ id: "nav.back", title: "Go back to the previous selection", keys: "Alt+ArrowLeft", when: loaded, run: () => useSelection.getState().back() });
    registerCommand({ id: "nav.forward", title: "Go forward to the next selection", keys: "Alt+ArrowRight", when: loaded, run: () => useSelection.getState().forward() });
    registerCommand({ id: "view.glossary", title: "Open glossary", when: loaded, run: () => goTab2(GLOSSARY_TAB) });
    registerCommand({ id: "mode.toggle", title: "Switch between Plain and Expert", keys: "$mod+Shift+KeyM", run: () => usePrefs.getState().setMode(usePrefs.getState().mode === "plain" ? "expert" : "plain") });
    registerCommand({ id: "analysis.secureDelete", title: "Delete this analysis securely…", when: loaded, run: openSecureDelete });
    return installKeymap();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const selectedThread = useSelection((s) => s.thread);
  const sourceLabel = sources ? "Change source folder" : "Connect source folder";
  const status: StatusItem[] = report
    ? [
        ...(report.crash_site ? [{ key: "crash", text: `Crash site ${report.crash_site.certainty}` }] : []),
        { key: "heap", text: `${bytes(report.summary.shallow_bytes)} in ${report.summary.objects.toLocaleString("en-US")} objects` },
        { key: "threads", text: `${report.summary.threads.toLocaleString("en-US")} threads` },
        { key: "src", text: sourceStatus(sources) },
        ...(sel.line && view === "code" ? [{ key: "ln", text: `Line ${sel.line}` }] : []),
      ]
    : [];
  const crumbs = report
    ? ["Dump", activeTab?.title ?? "", ...(view === "code" && sel.file ? [sel.file.split(".").pop() ?? ""] : [])].filter(Boolean)
    : [];
  // Outside Threads and Code the side panel shows the crash thread, so say whose stack it is.
  const crashTitle = report?.crash_site ? `Crash thread: ${threadLabel({ name: report.crash_site.thread, serial: report.crash_site.thread_serial })}` : "Crash thread";
  const sideTitle = { overview: crashTitle, code: "Files", threads: "Threads", histogram: "Biggest classes", ai: crashTitle, "ai-report": crashTitle, glossary: crashTitle, findings: crashTitle, finding: crashTitle }[view];

  return (
    <div className="flex flex-col h-full">
      <a className="skip-link" href="#editor-main">
        Skip to the editor area
      </a>
      <TitleBar dump={report?.summary.path} busy={busy}>
        {/* The welcome screen has these as its main actions; repeating them here would compete. */}
        {report && (
          <>
            {/* Labels hide on a narrow window (shell.css), so each button also carries its name. */}
            <button className="btn btn-primary" onClick={openDump} aria-label="Open heap dump" title="Open heap dump">
              <FileUp size={15} strokeWidth={2} aria-hidden="true" /> <span className="btn-label">Open heap dump</span>
            </button>
            <button className="btn" onClick={connectSources} aria-label={sourceLabel} title={sourceLabel}>
              <FolderOpen size={15} strokeWidth={1.75} aria-hidden="true" /> <span className="btn-label">{sourceLabel}</span>
            </button>
            {sources && (
              // Re-reads the folder (files may have changed) and redoes names, code and links against the open dump.
              <button className="btn" onClick={() => connectSourcesAt(sources.root)} aria-label="Refresh" title="Re-read the source folder and match it to the dump again">
                <RefreshCw size={15} strokeWidth={1.75} aria-hidden="true" /> <span className="btn-label">Refresh</span>
              </button>
            )}
          </>
        )}
      </TitleBar>

      {error && <ErrorState title={error.title} message={error.message} onRetry={openDump} onDismiss={() => setError(null)} />}

      {!report ? (
        <main id="editor-main" tabIndex={-1} className="flex-1 min-h-0 overflow-auto">
          {opening ? <Progress seen={opening} onCancel={() => api.cancelAnalysis()} /> : <Welcome onOpen={openDump} dragging={dragging} />}
        </main>
      ) : (
        <div className="flex flex-1 min-h-0">
          <ActivityBar
            current={activeTab ? (ACTIVITY_FOR[activeTab.kind] ?? null) : null}
            onPick={(id) => openTab(TAB_FOR[id])}
            sideOpen={sideOpen}
            onToggleSide={() => (sidePanel.current?.isCollapsed() ? sidePanel.current.expand() : sidePanel.current?.collapse())}
          />
          <Group
            id="main"
            orientation="horizontal"
            className="flex-1 min-w-0"
            defaultLayout={initialSizes ? { side: initialSizes[0], editor: initialSizes[1] } : undefined}
            onLayoutChanged={(l) => setSizes("main", [l.side, l.editor])}
          >
            <Panel id="side" panelRef={sidePanel} defaultSize="22%" minSize="10%" maxSize="50%" collapsible onResize={() => setSideOpen(!sidePanel.current?.isCollapsed())}>
              <SidePanel title={sideTitle}>
                {view === "threads" ? (
                  threadList.data ? (
                    <div className="flex flex-col">
                      {threadList.data.map((t) => (
                        <button
                          key={t.serial}
                          className="frame-row"
                          aria-current={selectedThread === t.serial ? "true" : undefined}
                          onClick={() => openThread(t)}
                        >
                          <span className="truncate" title={threadLabel(t)}>{threadLabel(t)}</span>
                        </button>
                      ))}
                    </div>
                  ) : (
                    <div className="text-sm muted p-2">Loading threads…</div>
                  )
                ) : view === "histogram" ? (
                  <div className="mono text-xs flex flex-col">
                    {/* Each class filters the Classes table to it, so a row is never a dead end. */}
                    {report.top_classes.slice(0, 20).map((r) => (
                      <button key={r.class_name} className="frame-row truncate" title={`${visibleText(r.class_name).text}\nShow in the Classes table`} onClick={() => useMemoryView.setState({ filter: r.class_name, pane: "classes" })}>
                        {visibleText(r.class_name).text}
                      </button>
                    ))}
                  </div>
                ) : view === "code" ? <Explorer dump={report.summary.path} /> : report.crash_site ? (
                  <FrameList frames={report.crash_site.frames} marked={report.crash_site.frame_index} onFrame={showInCode} />
                ) : (
                  <div className="text-sm muted p-2">No thread ran out of memory: this dump was taken on demand.</div>
                )}
              </SidePanel>
            </Panel>
            <Separator className="shell-sep" />
            <Panel id="editor" defaultSize="78%" minSize="30%">
              <div className="flex flex-col h-full min-w-0">
                <EditorTabs tabs={tabs} active={active} onActivate={goTab} onClose={closeAndSync} />
                <Breadcrumbs segments={crumbs} />
                <main id="editor-main" tabIndex={-1} className="flex-1 min-h-0 overflow-auto">
                  <div id="editor-panel" role="tabpanel" aria-labelledby={active ? `tab-${active}` : undefined} className="h-full">
                  {!activeTab ? (
                    <div className="p-6 muted">Nothing is open. Pick a view from the bar on the left.</div>
                  ) : view === "overview" ? (
                    <StoryView report={report} go={go} aside={card && <DumpCardPanel card={card} />} onFinding={openFinding} onAllFindings={() => openTab(TAB_FOR.findings)} />
                  ) : view === "glossary" ? (
                    <GlossaryView />
                  ) : view === "ai" ? (
                    <AiPanel go={go} dump={dump} onOpenReport={openAiReport} onOpenFindings={() => openTab(TAB_FOR.findings)} />
                  ) : view === "ai-report" ? (
                    <AiReportView dump={report.summary.path} go={go} onRun={() => openTab(TAB_FOR.ai)} />
                  ) : view === "code" ? (
                    <CodeView report={report} hasSources={!!sources} sourceRoot={sources?.root} onConnect={connectSources} />
                  ) : view === "findings" ? (
                    <FindingsView dump={report.summary.path} onOpen={openFinding} />
                  ) : view === "finding" ? (
                    <FindingDetail
                      key={active}
                      dump={report.summary.path}
                      id={active.slice("finding:".length)}
                      heapBytes={report.summary.shallow_bytes}
                      go={go}
                      onFrame={(c) => showInCode({ class_name: c.class_name, method: c.method, line: c.line, source_file: null, native: false, locals: [] }, c.thread_serial, c.frame_index)}
                      onThread={(serial) => openThread({ serial, name: threadList.data?.find((t) => t.serial === serial)?.name ?? `Thread ${serial}` })}
                      onBacktrace={(c) => openThread({ serial: c.thread_serial, name: threadList.data?.find((t) => t.serial === c.thread_serial)?.name ?? `Thread ${c.thread_serial}` }, c.frame_index)}
                      onSource={(c) => showInCode({ class_name: c, method: "", line: null, source_file: null, native: false, locals: [] })}
                      onClass={(c) => {
                        useMemoryView.setState({ filter: c, pane: "classes" });
                        openTab(TAB_FOR.memory);
                      }}
                    />
                  ) : view === "threads" ? (
                    <ThreadsView key={active} dump={dump} onOpenFrame={showInCode} focus={activeTab.kind === "thread" ? activeTab.ref?.thread : undefined} focusFrame={activeTab.kind === "thread" ? activeTab.ref?.frame : undefined} />
                  ) : (
                    <HistogramView key={dump} dump={dump} heapBytes={report.summary.shallow_bytes} />
                  )}
                  </div>
                </main>
              </div>
            </Panel>
          </Group>
          <ObjectInspector dump={report.summary.path} />
        </div>
      )}
      <StatusBar items={status} background={background} />
      <CommandPalette dump={dump} onHit={openHit} />
      <SecureDeleteDialog
        onDeleted={() => {
          setReport(null);
          setBackground(null); // a background load stops with the delete; its last progress must not linger
        }}
      />
      <McpApproval />
    </div>
  );
}

function frameLabel(f: Frame) {
  const where = f.source_file ? `${f.source_file}${f.line ? ":" + f.line : ""}` : f.native ? "native" : "";
  // The short `Class.method` is what you scan for; the package goes in the tooltip.
  const short = `${f.class_name.slice(f.class_name.lastIndexOf(".") + 1)}.${f.method}`;
  return { name: `${f.class_name}.${f.method}`, short, where };
}

function FrameList({ frames, marked, onFrame }: { frames: Frame[]; marked?: number; onFrame: (f: Frame) => void }) {
  return (
    <div className="mono text-xs flex flex-col">
      {frames.map((f, i) => {
        const l = frameLabel(f);
        const app = !isJdk(f.class_name);
        return (
          <button key={i} className={`frame-row stack-row ${app ? "app" : "muted"} ${i === marked ? "marked" : ""}`} onClick={() => onFrame(f)} title={`${visibleText(l.name).text}${l.where ? `\n${visibleText(l.where).text}` : ""}\nOpen in code`}>
            <span className="stack-mark" aria-hidden="true">{i === marked ? "▶" : ""}</span>
            <span className="stack-name">{visibleText(l.short).text}</span>
            {f.locals.length > 0 && <span className="stack-badge">{f.locals.length} local{f.locals.length > 1 ? "s" : ""}</span>}
            <span className="stack-where">{visibleText(l.where).text}</span>
          </button>
        );
      })}
    </div>
  );
}
