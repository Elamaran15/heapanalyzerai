import { cleanup, render, screen } from "@testing-library/react";
import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { refreshNote, refreshSourceViews, sourceStatus } from "./sourceRefresh";
import { EmptySource } from "./EmptySource";

afterEach(cleanup);

it("connecting or refreshing the source refetches every view that reads it", () => {
  const qc = new QueryClient();
  const spy = vi.spyOn(qc, "invalidateQueries");
  refreshSourceViews(qc);
  const keys = spy.mock.calls.map(([f]) => (f as { queryKey: string[] }).queryKey[0]);
  for (const k of ["source-files", "annotations", "search", "frame-detail", "thread-stack", "thread-stacks", "app-packages"]) expect(keys).toContain(k);
});

it("the status bar names the mode", () => {
  expect(sourceStatus(null)).toBe("Source: not connected");
  expect(sourceStatus({ java_files: 2938 })).toBe("Source: 2,938 files");
  expect(sourceStatus({ java_files: 1 })).toBe("Source: 1 file");
});

it("a refresh always answers, even when nothing changed", () => {
  expect(refreshNote(1, 18)).toBe("Source re-read: 18 files (was 1)");
  // Same count says nothing about edited files, so it never claims "no change".
  expect(refreshNote(18, 18)).toBe("Source re-read (18 files)");
  expect(refreshNote(2, 1)).toBe("Source re-read: 1 file (was 2)");
});

// The header above the editor already names the class, so the empty state does not print it again.
it("a class with no source says why once, without repeating its name", () => {
  render(<EmptySource className="a.b.Record$Builder" reason="No source for a.b.Record$Builder" />);
  expect(screen.queryAllByText(/No source for/)).toHaveLength(0);
  expect(screen.getByText("Not in your source folder: a library, or code generated at build time.")).toBeTruthy();
  expect(screen.queryByText("a.b.Record$Builder")).toBeNull();
});

it("a JDK class is part of the Java runtime, not generated code", () => {
  render(<EmptySource className="java.lang.Thread" reason="No source for java.lang.Thread" />);
  expect(screen.getByText("Part of the Java runtime, so it is not in your source folder.")).toBeTruthy();
});
