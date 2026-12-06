// @vitest-environment jsdom
import { afterEach, expect, test } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import type { Assessment } from "../../ipc/types";
import { AssessmentBadge, shown } from "./AssessmentBadge";

afterEach(cleanup);
const observed = { text: "t", kind: "observed" as const, citations: [{ kind: "finding" as const, id: "f1" }] };
const inferred = { ...observed, kind: "inferred" as const };
const a = (label: Assessment["label"], direct = true): Assessment => ({
  finding_id: "f1",
  label,
  why: [direct ? observed : inferred],
  would_change: [],
  connection: "Anthropic API",
  model: "claude-opus-5-5",
  at: "2026-11-06T10:00:00Z",
});

test("shown(): likely real needs a claim the evidence states directly", () => {
  expect(shown(a("likely-real"))).toEqual({ label: "likely-real", note: null });
  expect(shown(a("likely-real", false))).toEqual({ label: "needs-more-info", note: "no direct evidence" });
  expect(shown(a("likely-by-design", false))).toEqual({ label: "likely-by-design", note: null });
});

test("likely real without direct evidence reads as needs more info, with provenance and no confidence", () => {
  const { container } = render(<AssessmentBadge detector="static-collection" assessment={a("likely-real", false)} />);
  expect(screen.getByText(/AI: needs more info/)).toBeTruthy();
  expect(screen.getByText(/no direct evidence/)).toBeTruthy();
  expect(container.textContent).not.toMatch(/confidence|High|Medium|Low/);
  expect(screen.getByText("AI-generated · Anthropic API · claude-opus-5-5")).toBeTruthy();
});

test("an override shows the user's label and what the AI said", () => {
  render(<AssessmentBadge detector="static-collection" assessment={a("likely-real")} override="likely-by-design" />);
  expect(screen.getByText("You: likely by design (AI said likely real)")).toBeTruthy();
  expect(screen.getByText(/AI-generated/)).toBeTruthy();
});

test("a crash-site finding is certain and never shows an AI badge", () => {
  const { container } = render(<AssessmentBadge detector="crash-site" assessment={a("likely-real")} />);
  expect(screen.getByText(/Crash site — certain/)).toBeTruthy();
  expect(container.textContent).not.toContain("AI");
});

test("compact badge: label, provenance in title and accessible text", () => {
  const { container } = render(<AssessmentBadge detector="static-collection" assessment={a("likely-real")} compact />);
  const badge = container.querySelector(".ai-badge")!;
  expect(badge.getAttribute("title")).toBe("AI-generated · Anthropic API · claude-opus-5-5");
  expect(badge.textContent).toContain("AI: likely real");
  expect(badge.textContent).not.toMatch(/confidence|High/);
  expect(container.querySelector(".sr-only")!.textContent).toContain("AI-generated · Anthropic API · claude-opus-5-5");
});

test("a failed finding says the AI step did not complete, with the reason as its title", () => {
  render(<AssessmentBadge detector="static-collection" failed="The answer was cut off (max tokens)." compact />);
  expect(screen.getByText("AI could not complete this step").getAttribute("title")).toBe("The answer was cut off (max tokens).");
  cleanup();
  render(<AssessmentBadge detector="static-collection" />);
  expect(screen.getByText("Not assessed")).toBeTruthy();
});
