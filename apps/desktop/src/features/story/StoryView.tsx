import type { ReactNode } from "react";
import { Term } from "../../ui/Term";
import type { NavTarget } from "../../app/router";
import { bytes } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import { useDominatorPages, useFindings, useLargestLocal, useThreadStack, useThreads } from "../../ipc/queries";
import type { Finding, Report } from "../../ipc/types";
import { WhatWeFound } from "./WhatWeFound";
import { usePrefs } from "../../state/prefs";
import { Cite } from "../../ui/Cite";
import { Tag } from "../../ui/Tag";
import { crashThreadSerial, findingTarget, headline, isBystander, nextSteps, pickHolder, where, withAppFrame } from "./headline";
import { threadLabel } from "../threads/threadLabel";
import { MemoryGlance } from "./MemoryGlance";
import { NextSteps } from "./NextSteps";
import { ThreadsGlance } from "./ThreadsGlance";
import { WhatHappened } from "./WhatHappened";
import { AiSummary } from "../ai/Chat";
import "./story.css";

export function StoryView({ report, go, aside, onFinding, onAllFindings }: { report: Report; go(t: NavTarget): void; aside?: ReactNode; onFinding?(f: Finding): void; onAllFindings?(): void }) {
  const mode = usePrefs((s) => s.mode);
  const dump = report.summary.path;
  const overview = useThreads(dump).data ?? [];
  const crashSerial = crashThreadSerial(report.crash_site);
  const origins = useThreadStack(dump, crashSerial).data?.frames.map((f) => f.origin);
  // "Your code" on the crashed stack follows your setting and sources, not just "first frame outside the JDK".
  const c = withAppFrame(report.crash_site, origins);
  const story = c === report.crash_site ? report : { ...report, crash_site: c };
  const frame = c?.frames[c.frame_index];
  const sized = useLargestLocal(dump, frame?.locals ?? []);
  // A crash thread running none of your code only tripped over the full heap: tell what holds the memory instead.
  const bystander = !!c && isBystander(origins, overview);
  const local = bystander ? undefined : sized.data;
  const noun = local?.array ? "buffer" : "object";
  const big = local ? bytes(local.bytes).replace(".0 ", " ") : undefined;
  const pct = local ? Math.round((100 * local.bytes) / (report.summary.shallow_bytes || 1)) : null;
  // No crash thread: name what keeps the most memory alive instead (rows only once memory analysis has run).
  const top = pickHolder(useDominatorPages(c && !bystander ? null : dump, [{ parent: null, page: 0 }], 10)[0]?.data?.rows ?? []);
  // Always loaded: "What we found" leads the story; headline and steps use the biggest only without a culprit thread.
  const found = useFindings(dump);
  const findings = found.data?.findings ?? [];
  const biggest = [...findings].sort((a, b) => b.retained_bytes - a.retained_bytes)[0];
  const total = report.summary.shallow_bytes || 1;
  const topHolder = top ? { cls: top.class_name, pct: Math.round((100 * top.retained_bytes) / total), size: bytes(top.retained_bytes), id: top.id } : undefined;
  const mine = overview
    .filter((o) => o.app_frame_count > 0 && o.first_app_frame != null)
    .sort((a, b) => (b.retained_bytes ?? -1) - (a.retained_bytes ?? -1) || b.app_frame_count - a.app_frame_count)[0];
  const yourThread = bystander && mine ? { label: threadLabel(mine), size: mine.retained_bytes != null ? bytes(mine.retained_bytes) : null, serial: mine.serial, frame: mine.first_app_frame! } : undefined;
  const memory = <MemoryGlance report={report} note={big && frame ? `${big} of it is one object, held by ${visibleText(where(frame)).text}.` : undefined} />;
  const steps = <NextSteps steps={nextSteps(story, overview, { bystander, yourThread, topHolder, topFinding: biggest && { title: biggest.title_plain, target: findingTarget(biggest) } })} go={go} />;
  return (
    <article className="story">
      {c && (
        <div className="verdict">
          <Tag kind="fact">Crash site: {c.certainty}</Tag>
          {/* shortcut: severity follows crash certainty only; replace with a real rule when more signals exist. */}
          <Tag kind="rule">Severity: {c.certainty === "certain" ? "high" : "medium"}</Tag>
        </div>
      )}
      {sized.isError && <p role="alert" className="faint">Could not size the biggest object on the crashed stack: {visibleText(String(sized.error)).text}</p>}
      <h1 className="headline">{visibleText(headline(story, overview, mode, { bystander, largeLocal: big, largeNoun: noun, topHolder, topFinding: biggest && { title: biggest.title_plain, pct: Math.round((100 * biggest.retained_bytes) / total) } })).text}</h1>
      {local && pct != null && (
        <p className="lede">
          One object of {big} holds {pct}% of all memory in this <Term id="heap-dump">dump</Term>.
          {mode === "expert" && <Cite onClick={() => go({ object: local.id })}>{`0x${local.id.toString(16)}`}</Cite>}
        </p>
      )}
      {onFinding && onAllFindings && !found.isError && <WhatWeFound findings={found.data ? findings : null} heapBytes={total} onOpen={onFinding} onAll={onAllFindings} />}
      <div className="story-grid">
        <div>
          {c ? (
            <>
              <WhatHappened crash={c} serial={crashSerial} origins={origins} big={big} noun={noun} go={go} />
              {steps}
            </>
          ) : (
            <>
              {memory}
              {steps}
            </>
          )}
        </div>
        <div>
          {c && memory}
          <ThreadsGlance overview={overview} go={go} />
          {aside}
        </div>
      </div>
      <AiSummary dump={dump} go={go} />
    </article>
  );
}
