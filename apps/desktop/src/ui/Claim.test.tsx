// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Claim } from "./Claim";

afterEach(cleanup);
const base = { kind: "observed" as const, citations: [{ thread: 7, frame: 2 }] };

test("no citations: renders nothing and logs", () => {
  const err = vi.spyOn(console, "error").mockImplementation(() => {});
  const { container } = render(<Claim claim={{ ...base, text: "x", citations: [] }} go={() => {}} />);
  expect(container.innerHTML).toBe("");
  expect(err).toHaveBeenCalledTimes(1);
  expect(String(err.mock.calls[0])).toContain("(1 characters)");
  err.mockRestore();
});

test("a citation with no target does not count", () => {
  const err = vi.spyOn(console, "error").mockImplementation(() => {});
  const { container } = render(<Claim claim={{ ...base, text: "SECRET", citations: [{}] }} go={() => {}} />);
  expect(container.innerHTML).toBe("");
  expect(String(err.mock.calls[0])).toContain("(6 characters)");
  expect(String(err.mock.calls)).not.toContain("SECRET");
  err.mockRestore();
});

test("labels the kind and a citation navigates", () => {
  const go = vi.fn();
  render(<Claim claim={{ ...base, kind: "inferred", text: "**Big** list" }} go={go} />);
  expect(screen.getByText("Inferred")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "thread 7 frame 2" }));
  expect(go).toHaveBeenCalledWith({ thread: 7, frame: 2 });
});

test("links, images and HTML are stripped", () => {
  const text = "[click](http://evil) ![pic](http://x/y.png) <b>raw</b><script>1</script> <http://auto.x> [ref][r] [js](javascript:alert(1)) <iframe src=http://x></iframe>\n\n[r]: http://ref.x";
  const { container } = render(<Claim claim={{ ...base, text }} go={() => {}} />);
  expect(container.querySelector("a,img,b,iframe,script,style,form,[href],[src]")).toBeNull();
  expect(container.textContent).toContain("click");
  for (const t of ["auto.x", "ref", "js"]) expect(container.textContent).toContain(t);
});

test("a claim cited only by non-navigable chips still renders them", () => {
  render(<Claim claim={{ ...base, text: "kept", citations: [] }} go={() => {}} extra={<span>finding f1</span>} />);
  expect(screen.getByText("kept")).toBeTruthy();
  expect(screen.getByText("finding f1")).toBeTruthy();
});
