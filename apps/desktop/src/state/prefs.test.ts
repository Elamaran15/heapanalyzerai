import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { applyThemeNow, resolveTheme, usePrefs, useApplyTheme } from "./prefs";

let matches = false;
let listeners = new Set<() => void>();
const add = vi.fn((_: string, cb: () => void) => listeners.add(cb));
const remove = vi.fn((_: string, cb: () => void) => listeners.delete(cb));

beforeEach(() => {
  matches = false;
  listeners = new Set();
  add.mockClear();
  remove.mockClear();
  vi.stubGlobal("matchMedia", () => ({ get matches() { return matches; }, addEventListener: add, removeEventListener: remove }));
  usePrefs.setState({ theme: "system" });
  delete document.documentElement.dataset.theme;
});
afterEach(() => vi.unstubAllGlobals());

describe("theme", () => {
  it("resolveTheme", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("dark", false)).toBe("dark");
  });
  it("applyThemeNow sets the attribute before render", () => {
    matches = true;
    applyThemeNow();
    expect(document.documentElement.dataset.theme).toBe("dark");
  });
  it("follows prefs and live OS changes, and unsubscribes", () => {
    const { unmount } = renderHook(() => useApplyTheme());
    expect(document.documentElement.dataset.theme).toBe("light");
    act(() => {
      matches = true;
      listeners.forEach((l) => l());
    });
    expect(document.documentElement.dataset.theme).toBe("dark");
    act(() => usePrefs.getState().setTheme("light"));
    expect(document.documentElement.dataset.theme).toBe("light");
    act(() => {
      matches = false;
      listeners.forEach((l) => l());
      usePrefs.getState().setTheme("dark");
    });
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(add).toHaveBeenCalledTimes(1); // stable subscription across renders
    unmount();
    expect(remove).toHaveBeenCalledTimes(1);
  });
});
