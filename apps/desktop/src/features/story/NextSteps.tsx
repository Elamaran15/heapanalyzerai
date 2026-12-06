import { visibleText } from "../../ipc/escape";
import { Tag } from "../../ui/Tag";
import type { NavTarget } from "../../app/router";
import type { NextStep } from "./headline";

export function NextSteps({ steps, go }: { steps: NextStep[]; go?: (t: NavTarget) => void }) {
  return (
    <section className="sec">
      <h2>Suggested next steps</h2>
      <ul className="next">
        {steps.map((s) => (
          <li key={s.text}>
            <Tag kind={s.source === "ai" ? "ai" : "fact"}>{s.source === "ai" ? "AI suggestion" : "Suggestion from the dump"}</Tag>
            {s.target && go ? (
              <button className="fd-link text-left" onClick={() => go(s.target!)}>{visibleText(s.text).text}</button>
            ) : (
              <span>{visibleText(s.text).text}</span>
            )}
            <span className="faint">Evidence: {visibleText(s.evidence).text}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
