import { expect, test } from "vitest";
import { sanitizeDismissed } from "./findings";

test("stored finding status of the wrong shape is dropped, not trusted", () => {
  for (const bad of [null, "x", 3, [], { "a.hprof": null }, { "a.hprof": "abc" }, { "a.hprof": {} }, { "a.hprof": [1] }]) {
    expect(Object.values(sanitizeDismissed(bad)).every(Array.isArray)).toBe(true);
  }
  expect(sanitizeDismissed({ "a.hprof": "abc", "b.hprof": ["f1"] })).toEqual({ "b.hprof": ["f1"] });
});
