// @vitest-environment jsdom
import { afterEach, expect, test } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StatusBar } from "./StatusBar";
import type { Progress } from "../ipc/types";

afterEach(cleanup);

const bar = (background: Progress | null) => (
  <QueryClientProvider client={new QueryClient()}>
    <StatusBar items={[]} background={background} />
  </QueryClientProvider>
);

test("shows the background load until the full heap is in", () => {
  const { rerender } = render(bar({ stage: "background", done: 40, total: 100 }));
  expect(screen.getByText("Loading the full heap in the background… 40%")).toBeTruthy();
  rerender(bar({ stage: "done", done: 1, total: 1 }));
  expect(screen.queryByText(/Loading the full heap/)).toBeNull();
});

test("says so when the full heap could not be loaded", () => {
  render(bar({ stage: "background_failed", done: 0, total: 1 }));
  expect(screen.getByText("Couldn't load the full heap. Reopen the dump to try again.")).toBeTruthy();
});
