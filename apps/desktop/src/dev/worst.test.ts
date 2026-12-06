import { expect, it } from "vitest";
import { entries, fields, source, summary } from "./worst";

it("a map in the stress data opens as its entries, paged", () => {
  const p = entries(0xa030, 0, 3)!;
  expect([p.kind, p.total, p.entries.length]).toEqual(["map", 1284, 3]);
  const e = p.entries[0];
  expect(e.key?.preview?.text).toBe("SHP-2026-000000");
  expect(summary(e.value.ref!).class_name).toMatch(/\.Shipment$/);
  expect(entries(0xa030, 1283, 50)!.entries.map((x) => x.index)).toEqual([1283]);
});

it("a list opens as its elements, and its backing array lists them too", () => {
  expect(entries(0xa050, 0, 50)).toMatchObject({ kind: "list", total: 1, entries: [{ index: 0, key: null }] });
  expect(fields(0xa051, 0, 50).fields.map((f) => f.name)).toEqual(["[0]"]);
});

it("a plain object is not a collection", () => {
  expect(entries(0xa010, 0, 50)).toBeNull();
});

it("each app class in the stress stacks has source, and a frame's line calls the frame above it", () => {
  const text = source("com.example.logistics.platform.dispatch.routing.job.DispatchApp")!;
  const lines = text.split(String.fromCharCode(10));
  expect(lines[0]).toBe("package com.example.logistics.platform.dispatch.routing.job;");
  // Newest frame first: handleBatch (line 143) calls processShipments, which calls the library frame above it.
  expect(lines[143 - 1]).toContain("processShipments(context);");
  expect(lines[183 - 1]).toContain("invoke(context);");
  expect(source("java.lang.Thread")).toBeNull();
  expect(source("com.example.Unknown")).toBeNull();
});
