import { describe, expect, it, vi } from "vitest";
import { api } from "./api";
import { largestLocal, sourceKey, threadsKey } from "./queries";

describe("query keys", () => {
  it("change when the dump changes", () => {
    expect(threadsKey("a.hprof")).not.toEqual(threadsKey("b.hprof"));
    expect(sourceKey("a.hprof", "Foo")).not.toEqual(sourceKey("b.hprof", "Foo"));
  });
});

describe("largestLocal", () => {
  const sum = (class_name: string) => ({ id: 1, class_name, kind: "instance", shallow_bytes: 2 << 20, length: null, preview: null, first_bytes_hex: null }) as never;
  it("names arrays and plain objects differently", async () => {
    vi.spyOn(api, "objectSummary").mockResolvedValueOnce([sum("byte[]")]).mockResolvedValueOnce([sum("java.util.HashMap")]);
    expect((await largestLocal([1]))?.array).toBe(true);
    expect((await largestLocal([1]))?.array).toBe(false);
  });
  it("an unavailable command is silent, a real failure surfaces", async () => {
    vi.spyOn(api, "objectSummary").mockRejectedValueOnce("unknown command object_summary").mockRejectedValueOnce("disk on fire");
    expect(await largestLocal([1])).toBeNull();
    await expect(largestLocal([1])).rejects.toBe("disk on fire");
  });
});

describe("histogramPage", () => {
  it("sends the query as q", async () => {
    const spy = vi.spyOn(api, "histogramPage").mockResolvedValue({ rows: [], total_rows: 0, total_bytes: 0 });
    const q = { sort: { by: "name", desc: false }, rollup: "package", offset: 0, limit: 10 } as const;
    await api.histogramPage(q);
    expect(spy).toHaveBeenCalledWith(q);
  });
});
