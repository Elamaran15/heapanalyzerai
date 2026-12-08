import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { ChevronDown, ChevronUp, FileArchive, FolderOpen, GitBranch, X } from "lucide-react";
import { api, parseOpenError, type OpenError, type Progress as ProgressEvent, type Rev, type SourceRow, type SourceSpec } from "../ipc/api";
import { visibleText } from "../ipc/escape";
import { ErrorState } from "../ui/ErrorState";
import { Progress, addProgress } from "./Progress";

const v = (s: string) => visibleText(s).text;
const KINDS = [["branch", "Branch"], ["tag", "Tag"], ["commit", "Commit"]] as const;
const ICON = { folder: FolderOpen, git: GitBranch, archive: FileArchive } as const;

export function Sources() {
  const [rows, setRows] = useState<SourceRow[]>([]);
  const [seen, setSeen] = useState<ProgressEvent[] | null>(null);
  const [err, setErr] = useState<OpenError | null>(null);
  const [git, setGit] = useState(false);
  const [url, setUrl] = useState("");
  const [kind, setKind] = useState<"branch" | "tag" | "commit">("branch");
  const [rev, setRev] = useState("");
  const [token, setToken] = useState("");
  const [remember, setRemember] = useState(true);

  useEffect(() => { api.listSources().then(setRows, () => {}); }, []);

  const run = (p: Promise<SourceRow[]>) => p.then((r) => { setRows(r); setErr(null); }, (e) => setErr(parseOpenError(e)));
  const add = async (spec: SourceSpec, tok: string | null = null) => {
    setSeen([]);
    setErr(null);
    await run(api.addSource(spec, tok, remember, (p) => setSeen((s) => addProgress(s ?? [], p))));
    setSeen(null);
  };
  const pick = async (kind: "folder" | "archive") => {
    const path = await open(kind === "folder" ? { directory: true } : { filters: [{ name: "Archive", extensions: ["zip", "tgz", "gz"] }] });
    if (typeof path === "string") await add({ kind, path });
  };
  const addGit = async () => {
    await add({ kind: "git", url: url.trim(), rev: { [kind]: rev.trim() } as Rev }, token || null);
    setToken("");
  };

  return (
    <section className="card" aria-label="Sources">
      <h2 className="card-title">
        Source code <span className="card-tag">optional</span>
      </h2>
      {rows.length === 0 && <p className="card-text">Add your code to see the exact lines behind the crash. A folder, a git repository or an archive.</p>}
      {rows.length > 0 && (
        <ol className="src-list">
          {rows.map((r, i) => {
            const Icon = ICON[r.kind as keyof typeof ICON] ?? FolderOpen;
            return (
              <li key={r.id} className="src-row">
                <Icon size={16} strokeWidth={1.75} aria-label={r.kind} className="src-kind" />
                <span className="mono src-label">{v(r.label)}</span>
                <span className="src-count">{r.files.toLocaleString("en-US")} files{r.skipped > 0 && `, ${r.skipped.toLocaleString("en-US")} skipped`}</span>
                <button className="btn btn-ghost btn-icon" aria-label={`Move ${v(r.label)} up`} disabled={i === 0} onClick={() => run(api.moveSource(r.id, true))}><ChevronUp size={15} aria-hidden="true" /></button>
                <button className="btn btn-ghost btn-icon" aria-label={`Move ${v(r.label)} down`} disabled={i === rows.length - 1} onClick={() => run(api.moveSource(r.id, false))}><ChevronDown size={15} aria-hidden="true" /></button>
                <button className="btn btn-ghost btn-icon" aria-label={`Remove ${v(r.label)}`} title="Remove" onClick={() => run(api.removeSource(r.id))}><X size={15} aria-hidden="true" /></button>
              </li>
            );
          })}
        </ol>
      )}
      {seen ? (
        <Progress seen={seen} onCancel={() => api.cancelSourceAdd()} />
      ) : (
        <div className="flex flex-wrap gap-2">
          <button className="btn" onClick={() => pick("folder")}><FolderOpen size={15} strokeWidth={1.75} aria-hidden="true" />Add folder</button>
          <button className="btn" onClick={() => { setGit((g) => !g); setToken(""); }} aria-expanded={git}><GitBranch size={15} strokeWidth={1.75} aria-hidden="true" />Add git repository</button>
          <button className="btn" onClick={() => pick("archive")}><FileArchive size={15} strokeWidth={1.75} aria-hidden="true" />Add archive</button>
        </div>
      )}
      {git && !seen && (
        <form className="git-form" onSubmit={(e) => { e.preventDefault(); void addGit(); }}>
          <label className="field git-url">Repository URL
            <input className="mono" type="url" required value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://github.com/org/repo.git" />
          </label>
          <fieldset className="field">
            <legend className="mb-1.5">Revision type</legend>
            <div className="seg">
              {KINDS.map(([id, label]) => (
                <label key={id}>
                  <input type="radio" name="rev-kind" value={id} checked={kind === id} onChange={() => setKind(id)} />
                  {label}
                </label>
              ))}
            </div>
          </fieldset>
          <label className="field">Revision
            <input className="mono" required value={rev} onChange={(e) => setRev(e.target.value)} placeholder={kind === "commit" ? "a1b2c3d" : kind === "tag" ? "v1.4.0" : "main"} />
          </label>
          <label className="field git-url">Access token (optional)
            <input type="password" autoComplete="off" value={token} onChange={(e) => setToken(e.target.value)} placeholder="Only needed for a private repository" />
          </label>
          <div className="git-actions">
            <label className="flex items-center gap-2 text-sm">
              <input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} /> Remember on this computer
            </label>
            <button className="btn btn-primary" type="submit">Clone</button>
          </div>
        </form>
      )}
      {err && <ErrorState title={v(err.title)} message={v(err.guidance)} onRetry={() => setErr(null)} onDismiss={() => setErr(null)} />}
    </section>
  );
}
