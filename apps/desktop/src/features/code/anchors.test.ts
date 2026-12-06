import { describe, expect, it } from "vitest";
import { api } from "../../ipc/api";
import "../../dev/mockIpc";

describe("codeAnchor (mock IPC)", () => {
  it("resolves an inherited field to the declaring superclass", async () => {
    const r = await api.codeAnchor("com.example.shop.files.ChildDownloader", "buf");
    expect(r).toMatchObject({ anchor: { class_name: "com.example.shop.files.BaseDownloader", line: 4 } });
  });
  it("gives a reason for an unknown class", async () => {
    expect(await api.codeAnchor("java.util.HashMap")).toEqual({ unresolved: "no source for java.util.HashMap" });
  });
});
