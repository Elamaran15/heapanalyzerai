import { describe, expect, it } from "vitest";
import "../dev/mockIpc";
import { api } from "./api";

describe("privacy commands (mock IPC)", () => {
  it("starts offline and set_offline sticks", async () => {
    expect(await api.privacyStatus()).toEqual({ offline: true, purge_days: 30, mask_all: false });
    expect((await api.setOffline(false)).offline).toBe(false);
    expect((await api.privacyStatus()).offline).toBe(false);
  });
  it("reveals only the sensitive field", async () => {
    expect(await api.revealValue(0x7f01c0, "password")).toBe("hunter2");
    await expect(api.revealValue(0x7f01c0, "nope")).rejects.toMatch(/Nothing to reveal for 0x7f01c0/);
  });
  it("masks the password field", async () => {
    const { fields } = await api.objectFields(0x7f0210, 0, 50);
    const pw = fields.find((f) => f.name === "password")!;
    expect(pw.value.masked).toBe(true);
    expect(pw.value.preview?.text).toBe("[redacted: sensitive field]");
  });
  it("deleteAnalysis resolves", async () => {
    await expect(api.deleteAnalysis()).resolves.toBeNull();
  });
});
