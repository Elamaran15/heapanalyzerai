// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";

const rows = [
  { id: "a", kind: "folder", label: "alpha", files: 3, skipped: 0 },
  { id: "b", kind: "git", label: "beta", files: 5, skipped: 2 },
  { id: "c", kind: "archive", label: "gamma", files: 1, skipped: 0 },
];
vi.mock("../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../ipc/api")>()),
  api: { listSources: vi.fn(async () => rows), moveSource: vi.fn(async () => rows), removeSource: vi.fn(async () => []), cancelAnalysis: vi.fn() },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
import { api } from "../ipc/api";
import { Sources } from "./Sources";

afterEach(cleanup);

test("reorder buttons call move_source; ends are disabled", async () => {
  render(<Sources />);
  await screen.findByText("alpha");
  expect((screen.getByLabelText("Move alpha up") as HTMLButtonElement).disabled).toBe(true);
  expect((screen.getByLabelText("Move gamma down") as HTMLButtonElement).disabled).toBe(true);
  fireEvent.click(screen.getByLabelText("Move beta up"));
  expect(api.moveSource).toHaveBeenCalledWith("b", true);
  fireEvent.click(screen.getByLabelText("Move beta down"));
  expect(api.moveSource).toHaveBeenCalledWith("b", false);
  fireEvent.click(screen.getByLabelText("Remove beta"));
  expect(api.removeSource).toHaveBeenCalledWith("b");
});
