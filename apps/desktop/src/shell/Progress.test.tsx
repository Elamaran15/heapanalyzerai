// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Progress, addProgress } from "./Progress";
import { parseOpenError } from "../ipc/api";

afterEach(cleanup);

test("shows a determinate bar from done/total", () => {
  render(<Progress seen={[{ stage: "indexing", done: 1, total: 4 }]} onCancel={() => {}} />);
  expect(screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("25");
});

test("labels new stages", () => {
  render(
    <Progress
      seen={[
        { stage: "checking", done: 0, total: 1 },
        { stage: "extracting", done: 0, total: 1 },
        { stage: "hashing", done: 0, total: 1 },
      ]}
      onCancel={() => {}}
    />,
  );
  for (const t of ["Checking file", "Extracting archive", "Hashing"]) expect(screen.getByText(new RegExp(t))).toBeTruthy();
});

test("the steps that make the story ready have plain names", () => {
  render(<Progress seen={[{ stage: "retention", done: 1, total: 2 }, { stage: "detectors", done: 0, total: 1 }]} onCancel={() => {}} />);
  expect(screen.getByText(/Working out what each object keeps alive/)).toBeTruthy();
  expect(screen.getByText(/Running leak detectors/)).toBeTruthy();
  expect(screen.getByText(/so far\. The story opens once the leak detectors have run/)).toBeTruthy();
});

test("Cancel calls onCancel", () => {
  const onCancel = vi.fn();
  render(<Progress seen={[]} onCancel={onCancel} />);
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(onCancel).toHaveBeenCalledTimes(1);
});

test("parseOpenError parses JSON and falls back", () => {
  const e = { kind: "too_big", title: "T", guidance: "G" };
  expect(parseOpenError(JSON.stringify(e))).toEqual(e);
  expect(parseOpenError("worker panicked")).toEqual({ kind: "io", title: "That did not work", guidance: "worker panicked" });
});

test("ticks of one stage collapse into one row", () => {
  let seen = addProgress([], { stage: "indexing", done: 1, total: 100 });
  seen = addProgress(seen, { stage: "indexing", done: 2, total: 100 });
  seen = addProgress(seen, { stage: "threads", done: 1, total: 1, early_signal: { kind: "crash_site", text: "t: oom" } });
  seen = addProgress(seen, { stage: "threads", done: 1, total: 1 });
  expect(seen.map((s) => [s.stage, s.done])).toEqual([["indexing", 2], ["threads", 1]]);
  expect(seen[1].early_signal?.text).toBe("t: oom");
});
