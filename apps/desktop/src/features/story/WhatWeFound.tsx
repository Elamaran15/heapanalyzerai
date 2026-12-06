import { bytes } from "../../ipc/api";
import "../findings/findings.css";
import { visibleText } from "../../ipc/escape";
import type { Finding } from "../../ipc/types";
import { SEVERITIES, SEVERITY_GLYPH, SEVERITY_LABEL } from "../findings/model";

/**
 * The findings at a glance, before the crash details: how many by severity, then the three biggest by memory held.
 * `null` while they load: the section is there at once, so the page does not jump when they arrive.
 */
export function WhatWeFound({ findings, heapBytes, onOpen, onAll }: { findings: Finding[] | null; heapBytes: number; onOpen(f: Finding): void; onAll(): void }) {
  const top = [...(findings ?? [])].sort((a, b) => b.retained_bytes - a.retained_bytes).slice(0, 3);
  return (
    <section className="sec wwf">
      <h2>What we found</h2>
      {findings == null ? (
        <p className="faint" role="status">Looking for leak patterns…</p>
      ) : findings.length === 0 ? (
        <p className="faint">No leak patterns found in this dump.</p>
      ) : (
        <>
          <ul className="wwf-counts" aria-label="Findings by severity">
            {SEVERITIES.map((s) => {
              const n = findings.filter((f) => f.severity === s).length;
              return n > 0 && (
                <li key={s} className={`sev-${s}`}>
                  <span className="faint">{SEVERITY_LABEL[s]}</span>
                  <strong>{n}</strong>
                </li>
              );
            })}
            <li>
              <span className="faint">Total</span>
              <strong>{findings.length}</strong>
            </li>
          </ul>
          <h3 className="faint">Biggest problems</h3>
          <ul className="wwf-top" aria-label="Biggest problems">
            {top.map((f) => (
              <li key={f.id}>
                <button className="wwf-item" onClick={() => onOpen(f)}>
                  <span className={`sev sev-${f.severity}`}>
                    <span aria-hidden="true">{SEVERITY_GLYPH[f.severity]}</span> {SEVERITY_LABEL[f.severity]}
                  </span>
                  {f.retained_bytes > 0 && (
                    <span className="wwf-size tabular-nums">
                      {bytes(f.retained_bytes)} · {Math.round((100 * f.retained_bytes) / (heapBytes || 1))}%
                    </span>
                  )}
                  <span className="wwf-title">{visibleText(f.title_plain).text}</span>
                </button>
              </li>
            ))}
          </ul>
          <button className="btn btn-primary" onClick={onAll}>View all {findings.length} findings</button>
        </>
      )}
    </section>
  );
}
