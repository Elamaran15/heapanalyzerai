import { useState } from "react";
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { api } from "../../ipc/api";
import { visibleText } from "../../ipc/escape";
import type { AppPackages } from "../../ipc/types";

const FROM: Record<AppPackages["source"], string> = {
  sources: "(from your sources)",
  guessed: "(guessed: connect sources or change this)",
  setting: "(set by you)",
};

/** What decides which frames are "your code" changed: every view that colours or picks frames must refetch. */
export function refreshAppPackages(qc: QueryClient) {
  for (const k of ["app-packages", "threads", "thread-stack", "thread-stacks"]) qc.invalidateQueries({ queryKey: [k] });
}

/** Which packages count as your code, where that came from, and a way to correct it. */
export function YourCode({ dump }: { dump: string }) {
  const qc = useQueryClient();
  const { data } = useQuery({ queryKey: ["app-packages", dump], queryFn: api.appPackages, retry: false });
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  if (!data) return null;
  const save = (packages: string[]) =>
    api.setAppPackages(packages).then(
      () => {
        setText(null);
        setError(null);
        refreshAppPackages(qc);
      },
      (e) => setError(visibleText(String(e)).text),
    );
  const list = data.packages.map((p) => visibleText(p).text).join(", ");
  return (
    <div className="your-code p-2">
      <p className="min-w-0 [overflow-wrap:anywhere]">
        Your code: {list || "none found"} <span className="muted">{FROM[data.source]}</span>{" "}
        {text == null && (
          <button className="btn btn-ghost" onClick={() => setText(data.packages.join(", "))}>Change</button>
        )}
      </p>
      {text != null && (
        <form className="flex flex-wrap gap-2 mt-1" onSubmit={(e) => { e.preventDefault(); void save(text.split(",").map((p) => p.trim()).filter(Boolean)); }}>
          <input className="mono min-w-0 flex-1" aria-label="Your code's packages" value={text} onChange={(e) => setText(e.target.value)} placeholder="com.acme.shop, com.acme.common" />
          <button className="btn" type="submit">Save</button>
          <button className="btn btn-ghost" type="button" onClick={() => void save([])}>Use automatic</button>
        </form>
      )}
      {error && <p role="alert" className="mt-1">{error}</p>}
    </div>
  );
}
