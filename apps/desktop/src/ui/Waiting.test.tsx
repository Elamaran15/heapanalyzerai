// @vitest-environment jsdom
import { afterEach, expect, test } from "vitest";
import { act, cleanup, render, screen } from "@testing-library/react";
import { Waiting } from "./Waiting";
import { useBackgroundLoad } from "../state/background";

afterEach(() => {
  cleanup();
  useBackgroundLoad.getState().set(null);
});

test("says the wait is for the full heap while it loads in the background", () => {
  useBackgroundLoad.getState().set({ stage: "background", done: 28, total: 100 });
  render(<Waiting />);
  expect(screen.getByText("This needs the full heap, which is still loading (28%).")).toBeTruthy();
  act(() => useBackgroundLoad.getState().set(null));
  expect(screen.getByText("Loading…")).toBeTruthy();
});

test("a plain load says Loading…", () => {
  render(<Waiting />);
  expect(screen.getByText("Loading…")).toBeTruthy();
});

test("keeps the screen's own wording when no background load is running", () => {
  const { rerender } = render(<Waiting text="Tracing paths to GC roots…" />);
  expect(screen.getByText("Tracing paths to GC roots…")).toBeTruthy();
  act(() => useBackgroundLoad.getState().set({ stage: "background", done: 1, total: 2 }));
  rerender(<Waiting text="Tracing paths to GC roots…" />);
  expect(screen.getByText("This needs the full heap, which is still loading (50%).")).toBeTruthy();
});
