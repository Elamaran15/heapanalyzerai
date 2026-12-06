// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import type { Finding } from "../../ipc/types";
import { WhatWeFound } from "./WhatWeFound";

afterEach(cleanup);

const f = (id: string, severity: Finding["severity"], retained_bytes: number, title_plain: string) =>
  ({ id, detector: "d", severity, title_plain, title_expert: title_plain, evidence: [], retained_bytes, fix: {}, confidence: "likely", confidence_why: "" }) as unknown as Finding;
const all = [
  f("a", "medium", 10, "Small cache"),
  f("b", "high", 1_000, "<b>3,830</b> copies of a repository for 2,072 accounts"),
  f("c", "critical", 500, "One thread keeps a huge list"),
  f("d", "high", 0, "Many scopes for 2 databases"),
];

test("counts by severity, the three biggest problems with size and share, and a way to all of them", () => {
  const onOpen = vi.fn();
  const onAll = vi.fn();
  render(<WhatWeFound findings={all} heapBytes={2_000} onOpen={onOpen} onAll={onAll} />);
  const counts = screen.getByRole("list", { name: "Findings by severity" });
  expect(counts.textContent).toContain("Critical1");
  expect(counts.textContent).toContain("High2");
  expect(counts.textContent).toContain("Medium1");
  expect(counts.textContent).toContain("Total4");
  const top = within(screen.getByRole("list", { name: "Biggest problems" })).getAllByRole("button");
  expect(top.map((b) => b.textContent)).toEqual([
    expect.stringMatching(/High.*1000 B · 50%.*<b>3,830<\/b> copies/),
    expect.stringMatching(/Critical.*500 B · 25%.*huge list/),
    expect.stringMatching(/Medium.*10 B · 1%.*Small cache/),
  ]);
  // Heap text stays text.
  expect(screen.getByRole("list", { name: "Biggest problems" }).querySelector("b")).toBeNull();
  fireEvent.click(top[1]);
  expect(onOpen).toHaveBeenCalledWith(all[2]);
  fireEvent.click(screen.getByRole("button", { name: "View all 4 findings" }));
  expect(onAll).toHaveBeenCalled();
});

test("while findings load the section is already there, so the page does not jump", () => {
  render(<WhatWeFound findings={null} heapBytes={1} onOpen={() => {}} onAll={() => {}} />);
  expect(screen.getByRole("heading", { name: "What we found" })).toBeTruthy();
  expect(screen.getByRole("status").textContent).toBe("Looking for leak patterns…");
});

test("no findings says so plainly", () => {
  render(<WhatWeFound findings={[]} heapBytes={1} onOpen={() => {}} onAll={() => {}} />);
  expect(screen.getByText("No leak patterns found in this dump.")).toBeTruthy();
});
