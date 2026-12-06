import { Term } from "../../ui/Term";
import type { CrashSite, Origin } from "../../ipc/types";
import type { NavTarget } from "../../app/router";
import { visibleText } from "../../ipc/escape";
import { Cite } from "../../ui/Cite";
import { where } from "./headline";

// The crash path as a sequence: your code from the entry point down to the last line of your code, then the failure.
export function WhatHappened({ crash, serial, origins, big, noun, go }: { crash: CrashSite; serial: number | null; origins: Origin[] | undefined; big?: string; noun: string; go(t: NavTarget): void }) {
  const idx = crash.frames
    .flatMap((_, i) => (i === crash.frame_index || (i > crash.frame_index && origins?.[i] === "app") ? [i] : []))
    .reverse();
  const t = serial != null ? { thread: serial } : {};
  const name = (i: number) => visibleText(where(crash.frames[i])).text;
  const cite = (i: number) => {
    const f = crash.frames[i];
    return f.source_file ? (
      <Cite onClick={() => go({ ...t, frame: i, file: f.class_name, ...(f.line ? { line: f.line } : {}) })}>
        {visibleText(f.source_file).text}
        {f.line ? `:${f.line}` : ""}
      </Cite>
    ) : null;
  };
  return (
    <section className="sec">
      <h2>What happened</h2>
      <ol className="steps">
        {idx.map((i, n) => {
          const last = n === idx.length - 1;
          return (
            <li key={i} className={last ? "hot" : ""}>
              {last ? `${name(i)} was ${big ? `holding a ${big} ${noun}` : "running"} when memory ran out.` : `${name(i)} called ${name(idx[n + 1])}.`} {cite(i)}
            </li>
          );
        })}
        <li className="hot">
          <span>
            Memory ran out here: the JVM threw <Term id="oom">OutOfMemoryError</Term>.
          </span>{" "}
          <Cite onClick={() => go({ ...t, frame: 0 })}>stack frame 0</Cite>
        </li>
      </ol>
    </section>
  );
}
