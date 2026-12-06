import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn().mockResolvedValue(null), Channel: class {} }));
import { invoke } from "@tauri-apps/api/core";
import { api } from "./api";

beforeEach(() => vi.mocked(invoke).mockClear());

describe("retention IPC arguments", () => {
  it("retentionPaths sends objectId and maxPaths", async () => {
    await api.retentionPaths(5, 3);
    expect(invoke).toHaveBeenCalledWith("retention_paths", { objectId: 5, maxPaths: 3 });
  });
  it("dominators sends parent, offset, limit", async () => {
    await api.dominators(null, 0, 50);
    expect(invoke).toHaveBeenCalledWith("dominators", { parent: null, offset: 0, limit: 50 });
  });
  it("retainedSizes sends ids", async () => {
    await api.retainedSizes([1, 2]);
    expect(invoke).toHaveBeenCalledWith("retained_sizes", { ids: [1, 2] });
  });
  it("findings sends no arguments", async () => {
    await api.findings();
    expect(invoke).toHaveBeenCalledWith("findings");
  });
});
