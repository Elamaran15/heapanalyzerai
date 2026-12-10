// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AiAnalysis } from "../../ipc/types";

const h = vi.hoisted(() => ({
  md: vi.fn(async () => "# Heap analysis: app.hprof\n\n## 1. \\<b\\> holder"),
  save: vi.fn(async () => "heap-ai-analysis.md" as string | null),
}));
vi.mock("../../ipc/api", () => ({ api: { aiAnalysisMarkdown: h.md, aiAnalysisSave: h.save } }));
import { AiReport } from "./AiReport";

afterEach(cleanup);

const code = { kind: "code" as const, file: "svc/src/main/java/com/x/Cache.java", line: 20 };
const claim = (text: string, citations: AiAnalysis["summary"][0]["citations"] = [code]) => ({ text, kind: "observed" as const, citations });
const analysis: AiAnalysis = {
  summary: [claim("The cache holds most of the heap.")],
  issues: [{
    title: "<b>Static map</b> never shrinks",
    finding_id: "leak:1",
    severity: "high",
    where: [claim("Entries are added at line 20.")],
    why: [claim("Nothing removes them.")],
    flow: [claim("Thread 3 calls put.", [{ kind: "frame", serial: 3, index: 0 }]), claim("put adds to the map.")],
    fix: [claim("Bound the map with an LRU.")],
  }],
  connection: "Claude Code", model: "m", at: "2026-11-30T10:00:00Z", playbook: "oom-3",
};

function show(go = vi.fn()) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(<QueryClientProvider client={qc}><AiReport analysis={analysis} go={go} /></QueryClientProvider>);
  return go;
}

test("each issue shows where, why, code flow and fix, with heap text as text, and is listed beside the detail", () => {
  show();
  const issue = screen.getByRole("article", { name: /Static map/ });
  expect(issue.querySelector("b")).toBeNull();
  expect(within(issue).getByText(/engine finding leak:1/)).toBeTruthy();
  const heads = within(issue).getAllByRole("heading", { level: 4 }).map((e) => e.textContent);
  expect(heads).toEqual(["Where it occurs", "Why it occurs", "Code flow", "How to fix"]);
  expect(within(issue).getAllByRole("listitem").length).toBeGreaterThanOrEqual(2);
  expect(within(screen.getByRole("navigation", { name: "Issues" })).getByRole("link").textContent).toContain("<b>Static map</b> never shrinks");
});

test("a citation opens its view", () => {
  const go = show();
  fireEvent.click(screen.getAllByRole("button", { name: /Cache\.java:20/ })[0]);
  // The Code screen reads `file` as a class and `path` as the file to open.
  expect(go).toHaveBeenCalledWith({ file: "com.x.Cache", line: 20, path: "svc/src/main/java/com/x/Cache.java" });
});

test("the Markdown view shows the exact text, and Download saves it", async () => {
  show();
  fireEvent.click(screen.getByRole("button", { name: "Markdown" }));
  await waitFor(() => expect(screen.getByLabelText("Markdown report").textContent).toContain("# Heap analysis: app.hprof"));
  fireEvent.click(screen.getByText("Download .md"));
  await waitFor(() => expect(screen.getByText("Saved heap-ai-analysis.md")).toBeTruthy());
  h.save.mockRejectedValueOnce("The audit log could not be written, so nothing was saved: x");
  fireEvent.click(screen.getByText("Download .md"));
  expect((await screen.findByRole("alert")).textContent).toContain("nothing was saved");
});
