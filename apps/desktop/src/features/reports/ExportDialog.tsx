import { useEffect, useId, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import type { ExportFormat, ExportPreset } from "../../ipc/types";
import { REASON_LABEL } from "../../ui/Masked";
import "./reports.css";
import { Waiting } from "../../ui/Waiting";

const FORMATS: [ExportFormat, string][] = [
  ["html", "HTML report"],
  ["github", "GitHub issue"],
  ["ado", "Azure DevOps"],
  ["linear", "Linear"],
  ["jira", "Jira"],
  ["csv", "Values CSV"],
];
const PRESETS: [ExportPreset, string, string][] = [
  ["internal", "Internal", "Everything, with secrets and personal data masked."],
  ["customer_safe", "Customer-safe", "No file paths or thread names; every value masked."],
  ["executive", "Executive summary", "Top findings and what to do, no technical detail."],
];

/** Export: pick format and audience, preview the exact text, then save through the native dialog (J8). */
export function ExportDialog({ dump, open, onClose }: { dump: string; open: boolean; onClose(): void }) {
  const id = useId();
  const ref = useRef<HTMLDialogElement>(null);
  const opener = useRef<Element | null>(null);
  const [format, setFormat] = useState<ExportFormat>("html");
  const [preset, setPreset] = useState<ExportPreset>("internal");
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const q = useQuery({ queryKey: ["export-preview", dump, format, preset], queryFn: () => api.exportPreview(format, preset), enabled: open });

  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (open && !d.open) {
      opener.current = document.activeElement;
      setStatus(null);
      d.showModal();
    } else if (!open && d.open) {
      d.close();
      (opener.current as HTMLElement | null)?.focus?.();
    }
  }, [open]);

  const save = async () => {
    setSaving(true);
    setStatus(null);
    try {
      const name = await api.exportSave(format, preset);
      if (name) setStatus({ ok: true, text: `Saved ${visibleText(name).text}` });
    } catch (e) {
      setStatus({ ok: false, text: visibleText(String(e)).text });
    } finally {
      setSaving(false);
    }
  };
  const radios = <T extends string>(name: string, items: [T, string, string?][], value: T, set: (v: T) => void) =>
    items.map(([v, label, hint]) => (
      <label key={v} className="rp-choice">
        <input type="radio" name={`${id}${name}`} value={v} checked={value === v} onChange={() => set(v)} />
        <span>{label}{hint && <span className="muted"> — {hint}</span>}</span>
      </label>
    ));
  const p = q.data;

  return (
    <dialog ref={ref} className="confirm rp-dialog" aria-labelledby={`${id}t`} onCancel={(e) => { e.preventDefault(); onClose(); }}>
      <h2 id={`${id}t`}>Export</h2>
      <div className="rp-opts">
        <fieldset><legend>Format</legend>{radios("f", FORMATS, format, setFormat)}</fieldset>
        <fieldset><legend>Audience</legend>{radios("p", PRESETS, preset, setPreset)}</fieldset>
      </div>
      <h3 className="rp-h">Preview</h3>
      {q.isError ? (
        <p role="alert">Could not build the export: {visibleText(String(q.error)).text}</p>
      ) : !p ? (
        <p className="muted" role="status"><Waiting text="Building the preview…" /></p>
      ) : (
        <>
          <p role="status">
            {p.masked_count === 0 ? "Nothing was masked." : `${p.masked_count} value${p.masked_count === 1 ? "" : "s"} masked (${p.reasons.map((r) => REASON_LABEL[r]).join(", ")}).`}
          </p>
          {format === "html" ? (
            // No allow-* flags: the report cannot run script, navigate or reach the app.
            <iframe className="rp-preview" title="Report preview" sandbox="" srcDoc={p.text} />
          ) : (
            <pre className="rp-preview" tabIndex={0} aria-label="Export preview">{p.text}</pre>
          )}
        </>
      )}
      {status && <p role={status.ok ? "status" : "alert"}>{status.text}</p>}
      <div className="flex gap-2">
        <button className="btn" onClick={onClose}>Close</button>
        <button className="btn btn-primary" onClick={save} disabled={!p || saving}>Save…</button>
      </div>
    </dialog>
  );
}
