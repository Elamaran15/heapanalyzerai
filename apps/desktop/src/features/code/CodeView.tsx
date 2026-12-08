import { useEffect, useRef, useState } from "react";
import Editor, { type OnMount } from "@monaco-editor/react";
import { Group, Panel, Separator } from "react-resizable-panels";
import { sanitizeSizes, useWorkspace } from "../../state/workspace";
import { api, type LineAnnotation, type Report, type SourceFile } from "../../ipc/api";
import { useAnnotations, useThreadStack, useThreads } from "../../ipc/queries";
import { monaco } from "../../monaco";
import { useApplyTheme } from "../../state/prefs";
import { useSelection } from "../../state/selection";
import { applyMonacoTheme } from "../../theme/monacoTheme";
import { visibleText } from "../../ipc/escape";
import { CallStackPane } from "./CallStackPane";
import { codeThread, yourCodeThreads } from "./codeThread";
import { threadLabel } from "../threads/threadLabel";
import { bytes } from "../../ipc/api";
import { FrameValues } from "./FrameValues";
import { frameHint } from "./frameHint";
import { useValueSummaries } from "../values/useValueSummaries";
import { decorationsFor } from "./decorations";
import { EmptySource } from "./EmptySource";
import { PeekZone } from "./PeekZone";
import { NavResults } from "./NavResults";
import { registerNavigation } from "./navigation";
import type { NavTargetHit } from "../../ipc/types";

// Monaco cannot read CSS variables; keep in step with --font-mono in tokens.css.
const CODE_FONT = '"JetBrains Mono Variable", "Cascadia Mono", Consolas, monospace';
// Monaco measures glyphs once; if the bundled font finishes loading later, measure again.
void document.fonts?.ready.then(() => monaco.editor.remeasureFonts?.());

export function CodeView({ report, hasSources, sourceRoot, onConnect }: { report: Report; hasSources: boolean; sourceRoot?: string; onConnect: () => void }) {
  const sel = useSelection();
  const threads = useThreads(report.summary.path).data;
  // No thread chosen yet: the crash thread when it runs your code, else your code's thread keeping the most alive.
  const crash = report.crash_site;
  const opening = codeThread(threads ?? [], crash?.thread_serial ?? null);
  const thread = threads?.find((t) => (sel.thread != null ? t.serial === sel.thread : t.serial === opening?.serial));
  const choices = yourCodeThreads(threads ?? [], crash?.thread_serial ?? null);
  const stack = useThreadStack(report.summary.path, thread?.serial ?? null).data;
  const idx =
    sel.frame ??
    (sel.file
      ? (stack?.frames.findIndex((f) => f.class_name === sel.file && f.line === (sel.line ?? null)) ?? -1)
      : sel.thread == null
        ? thread?.serial === crash?.thread_serial
          ? (crash?.frame_index ?? -1)
          : (thread?.first_app_frame ?? -1)
        : -1);
  const frame = stack?.frames[idx];
  const { described } = useValueSummaries(report.summary.path, [...new Set((frame?.locals_detail ?? []).map((l) => l.object_id))]);
  // A string, so the decoration effect re-runs only when the text changes.
  const hintText = frame ? frameHint(frame.locals_detail, described) : "";
  const className = sel.file ?? frame?.class_name ?? null;
  const line = sel.line ?? frame?.line ?? null;
  const srcPath = sel.path ?? null; // a navigation hit names its file; the class rule could pick another

  const [file, setFile] = useState<SourceFile | null>(null);
  const [missing, setMissing] = useState(false);
  const [reason, setReason] = useState<string | undefined>();
  const editorRef = useRef<monaco.editor.IStandaloneCodeEditor | null>(null);
  const [peek, setPeek] = useState<LineAnnotation | null>(null);
  const annotations = useAnnotations(report.summary.path, file?.path ?? null).data;
  const annRef = useRef(annotations);
  annRef.current = annotations;
  const peekOpenKey = useRef<monaco.editor.IContextKey<boolean> | null>(null);
  useEffect(() => peekOpenKey.current?.set(!!peek), [peek]);
  const closePeek = () => {
    setPeek(null);
    editorRef.current?.focus();
  };
  const [nav, setNav] = useState<{ title: string; hits: NavTargetHit[] } | null>(null);
  const closeNav = () => {
    setNav(null);
    editorRef.current?.focus();
  };
  const pathRef = useRef<string | null>(null);
  pathRef.current = file?.path ?? null;
  const navDispose = useRef<monaco.IDisposable | null>(null);
  useEffect(() => () => navDispose.current?.dispose(), []);
  const decorations = useRef<monaco.editor.IEditorDecorationsCollection | null>(null);

  useEffect(() => {
    if (!className || !hasSources) return;
    let live = true;
    setPeek(null);
    setNav(null);
    setFile(null); // never reveal the new line in the old file
    setMissing(false);
    setReason(undefined);
    (srcPath ? api.readSourcePath(srcPath) : api.readSource(className)).then((f) => {
      if (!live) return;
      setFile(f);
      setMissing(!f);
      if (f) return;
      // Say why there is no source; an older backend without code_anchor just gets no reason.
      api
        .codeAnchor(className)
        .then((r) => live && "unresolved" in r && setReason(r.unresolved))
        .catch(() => {});
    });
    return () => {
      live = false;
    };
  }, [className, srcPath, hasSources, sourceRoot]);

  useEffect(() => {
    const ed = editorRef.current;
    decorations.current?.clear();
    if (!ed || !file) return;
    const at = line ?? file.anchor.line; // no frame line: the declaration
    if (at) {
      ed.revealLineInCenter(at);
      ed.setPosition({ lineNumber: at, column: 1 }); // Alt+F12 peeks at the cursor line
    }
    // Crash and frame lines come from the engine; a crash on a line wins over a plain frame there.
    const marks = (annotations ?? []).filter((a) => a.kind === "crash" || a.kind === "frame");
    const lineCount = ed.getModel()?.getLineCount() ?? 0;
    const decos = decorationsFor(
      marks.filter((a) => a.kind === "crash" || !marks.some((c) => c.kind === "crash" && c.line === a.line)).map((a) => ({ line: a.line, kind: a.kind as "crash" | "frame", method: a.label })),
      lineCount,
    );
    // What the selected frame holds, at the end of its own line. Monaco renders `content` as text, never HTML.
    const hint = frame && frame.line === at && frame.class_name === className ? hintText : "";
    if (hint && at && at <= lineCount) {
      const end = ed.getModel()!.getLineMaxColumn(at);
      // Monaco drops injected text on an empty range unless showIfCollapsed is set.
      decos.push({ range: new monaco.Range(at, end, at, end), options: { showIfCollapsed: true, after: { content: `   ← ${hint}`, inlineClassName: "frame-hint" } } });
    }
    decorations.current = ed.createDecorationsCollection(decos);
  }, [file, line, annotations, frame, className, hintText]);

  const onMount: OnMount = (ed) => {
    editorRef.current = ed;
    peekOpenKey.current = ed.createContextKey("peekOpen", false);
    ed.addCommand(monaco.KeyCode.Escape, () => closePeek(), "peekOpen"); // scoped so Monaco keeps its own Escape
    navDispose.current?.dispose(); // a remounted editor must not leave the old providers registered
    navDispose.current = registerNavigation(ed, () => pathRef.current, (title, hits) => setNav({ title, hits }));
    ed.addCommand(monaco.KeyMod.Alt | monaco.KeyCode.F12, () => {
      const l = ed.getPosition()?.lineNumber;
      const a = annRef.current?.find((x) => x.line === l && x.object_id != null);
      if (a) setPeek(a);
    });
  };
  const [codeSizes] = useState(() => sanitizeSizes(useWorkspace.getState().sizes.code, 2));
  const [leftSizes] = useState(() => sanitizeSizes(useWorkspace.getState().sizes["code-left"], 2));
  const resolved = useApplyTheme();
  useEffect(() => applyMonacoTheme(resolved), [resolved]);

  return (
    // The call stack and the code share the width; drag the divider to give long names more room (remembered).
    <Group
      id="code"
      orientation="horizontal"
      className="h-full min-h-[500px]"
      defaultLayout={codeSizes ? { stack: codeSizes[0], source: codeSizes[1] } : undefined}
      onLayoutChanged={(l) => useWorkspace.getState().setSizes("code", [l.stack, l.source])}
    >
      <Panel id="stack" defaultSize="26rem" minSize="24rem" maxSize="70%" className="code-left">
        {choices.length > 1 && (
          <label className="flex items-center gap-2 px-4 pt-2 text-sm">
            <span className="muted shrink-0">Thread</span>
            <select
              className="min-w-0 flex-1"
              value={thread?.serial ?? ""}
              onChange={(e) => {
                const t = choices.find((c) => c.serial === Number(e.target.value));
                if (t) sel.select({ thread: t.serial, ...(t.first_app_frame != null ? { frame: t.first_app_frame } : {}) });
              }}
            >
              {choices.map((c) => (
                <option key={c.serial} value={c.serial}>
                  {threadLabel(c)}
                  {c.serial === crash?.thread_serial ? " (ran out of memory)" : ""}
                  {c.retained_bytes ? ` · keeps ${bytes(c.retained_bytes)}` : ""}
                </option>
              ))}
            </select>
          </label>
        )}
        {/* Two panes with their own headers and a draggable divider: where the thread is, then what that frame holds. */}
        <Group
          id="code-left"
          orientation="vertical"
          className="flex-1 min-h-0"
          defaultLayout={leftSizes ? { calls: leftSizes[0], values: leftSizes[1] } : undefined}
          onLayoutChanged={(l) => useWorkspace.getState().setSizes("code-left", [l.calls, l.values])}
        >
          <Panel id="calls" defaultSize="60%" minSize="20%" className="flex flex-col min-h-0">
            <CallStackPane thread={thread} stack={stack} current={idx >= 0 ? idx : undefined} />
          </Panel>
          <Separator className="shell-sep shell-sep-row" aria-label="Resize the call stack and the frame values" />
          <Panel id="values" defaultSize="40%" minSize="15%" className="flex flex-col min-h-0">
            <FrameValues dump={report.summary.path} frame={frame} serial={thread?.serial} index={idx >= 0 ? idx : undefined} />
          </Panel>
        </Group>
      </Panel>
      <Separator className="shell-sep" aria-label="Resize the call stack" />
      <Panel id="source" minSize="25%" className="flex flex-col min-w-0">
        <div className="px-3 py-2 text-xs mono muted border-b truncate" style={{ borderColor: "var(--border)" }} title={file ? visibleText(file.path).text : className ?? undefined}>
          {file ? `${visibleText(file.path).text} · ${file.anchor.confidence}` : className ?? "Select a frame"}
        </div>
        {!hasSources ? (
          <EmptySource className={className} onConnect={onConnect} />
        ) : missing ? (
          <EmptySource className={className} reason={reason} />
        ) : (
          // The editor fills what the path bar leaves; at height 100% under it, its bottom row and sideways scrollbar were cut off.
          <div className="flex-1 min-h-0">
          <Editor
            height="100%"
            language="java"
            theme={`heapai-${resolved}`}
            beforeMount={() => applyMonacoTheme(resolved)}
            path={file?.path}
            value={file?.text ?? ""}
            onMount={onMount}
            options={{ readOnly: true, glyphMargin: true, minimap: { enabled: true }, fontSize: 13, lineHeight: 20, fontFamily: CODE_FONT, fontLigatures: false, scrollBeyondLastLine: false, wordWrap: "off", automaticLayout: true, scrollbar: { horizontal: "visible", horizontalScrollbarSize: 12, alwaysConsumeMouseWheel: false } }}
          />
          </div>
        )}
        {nav && <NavResults title={nav.title} hits={nav.hits} onClose={closeNav} />}
        {peek && <PeekZone key={peek.object_id} dump={report.summary.path} annotation={peek} onClose={closePeek} />}
      </Panel>
    </Group>
  );
}
