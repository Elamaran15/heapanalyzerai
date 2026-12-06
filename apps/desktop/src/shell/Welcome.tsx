import { useState } from "react";
import { Check, Copy, FileUp } from "lucide-react";
import { bytes, type DumpCard } from "../ipc/api";
import { visibleText } from "../ipc/escape";
import { Sources } from "./Sources";

// Everything here except sizes and the RAM verdict comes from the dump, so it goes through visibleText.
export function DumpCardPanel({ card }: { card: DumpCard }) {
  const v = (s: string) => visibleText(s).text;
  const rows: [string, string | null][] = [
    ["File", v(card.file_name)],
    ["Size", bytes(card.file_size)],
    ["Format", v(card.format)],
    ["ID size", `${card.id_size} bytes`],
    ["Captured", card.captured_at_ms > 0 ? new Date(card.captured_at_ms).toLocaleString() : "Unknown"],
    ["PID", card.pid == null ? null : String(card.pid)],
    ["JVM", card.jvm_version && v(card.jvm_version)],
    ["Main class", card.main_class && v(card.main_class)],
  ];
  return (
    <section className="sec" aria-label="Dump details">
      <h2>About this dump</h2>
      <dl className="dump-facts">
        {rows.filter((r) => r[1]).map(([k, val]) => (
          <div key={k} className="contents">
            <dt>{k}</dt>
            <dd className="mono">{val}</dd>
          </div>
        ))}
      </dl>
      {card.ram.verdict === "tight" && (
        <p className="mt-2" style={{ color: "var(--danger)" }}>
          Tight on memory: needs about {bytes(card.ram.need)}, {bytes(card.ram.available)} free right now. Close other programs if it fails.
        </p>
      )}
      {card.warnings.map((w, i) => (
        <p key={i} className="mt-2">{v(w)}</p>
      ))}
    </section>
  );
}

const CAPTURE: [string, string][] = [
  ["From a running JVM", "jcmd <pid> GC.heap_dump /path/heap.hprof"],
  ["Automatically on OutOfMemoryError", "-XX:+HeapDumpOnOutOfMemoryError -XX:HeapDumpPath=/dumps"],
];

export function CopyLine({ label, text }: { label: string; text: string }) {
  const [copied, setCopied] = useState(false);
  const copy = () =>
    navigator.clipboard.writeText(text).then(() => {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    }, () => {});
  return (
    <div className="copy-line">
      <span className="copy-label">{label}</span>
      <code>{text}</code>
      <button className="btn btn-ghost btn-icon" onClick={copy} aria-label={copied ? "Copied" : `Copy: ${label}`} title={copied ? "Copied" : "Copy"}>
        {copied ? <Check size={14} aria-hidden="true" /> : <Copy size={14} aria-hidden="true" />}
      </button>
    </div>
  );
}

export function Welcome({ onOpen, dragging = false }: { onOpen: () => void; dragging?: boolean }) {
  return (
    <div className="welcome">
      <h1 className="welcome-title">Find out why your Java app ran out of memory</h1>
      <p className="welcome-lede">Open a heap dump to see what filled the memory and which code was running. Your dump stays on this computer.</p>
      <div className="drop" data-testid="drop-zone" data-dragging={dragging || undefined}>
        <span className="drop-icon" aria-hidden="true">
          <FileUp size={26} strokeWidth={1.5} />
        </span>
        <p className="drop-title">{dragging ? "Release to open" : "Drop a heap dump here"}</p>
        <p className="drop-hint">.hprof or .hprof.gz, any size your RAM allows</p>
        <button className="btn btn-primary btn-lg" onClick={onOpen}>
          Open heap dump
        </button>
      </div>
      <Sources />
      <section className="card" aria-label="How to capture a dump">
        <h2 className="card-title">No dump yet?</h2>
        <p className="card-text">Capture one from a running JVM, or make the JVM write one when it runs out of memory.</p>
        {CAPTURE.map(([label, text]) => (
          <CopyLine key={label} label={label} text={text} />
        ))}
      </section>
    </div>
  );
}
