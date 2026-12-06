import { describe, expect, it } from "vitest";
import type { FieldView, ObjectSummary } from "../../ipc/types";
import { describeValue, shortType } from "./describe";

const sum = (class_name: string, extra: Partial<ObjectSummary> = {}): ObjectSummary => ({ id: 1, class_name, kind: "instance", shallow_bytes: 24, length: null, preview: null, first_bytes_hex: null, ...extra });
const prim = (name: string, display: string): FieldView => ({ name, type: "int", value: { kind: "primitive", display, ref: null, masked: false, reasons: [], preview: null } });
const text = (t: string, masked = false) => ({ text: t, truncated: false, masked, reasons: masked ? (["password"] as const).slice() : [], untrusted: true as const });

describe("shortType", () => {
  it("keeps the last segment of a class name", () => {
    expect(shortType("com.example.app.Order")).toBe("Order");
  });
  it("cuts the generated part of a lambda class name", () => {
    expect(shortType("a.b.Scope$$Lambda$2048+0x00000008")).toBe("Scope$$Lambda");
  });
  it("keeps array brackets", () => {
    expect(shortType("java.lang.Object[]")).toBe("Object[]");
  });
});

describe("describeValue", () => {
  it("quotes text from the engine preview", () => {
    expect(describeValue(sum("java.lang.String", { preview: text("batch-0000") }))).toEqual({ text: '"batch-0000"', masked: false });
  });
  it("carries the masked flag of a sensitive preview", () => {
    expect(describeValue(sum("java.lang.String", { preview: text("hunter2", true) })).masked).toBe(true);
  });
  it("shows a boxed number's value", () => {
    expect(describeValue(sum("java.lang.Long"), [prim("value", "4242")]).text).toBe("4242");
  });
  it("shows an enum constant's name", () => {
    const name: FieldView = { name: "name", type: "java.lang.String", value: { kind: "ref", display: "@0xa105", ref: 0xa105, masked: false, reasons: [], preview: text("ROUTE_PLANNING") } };
    expect(describeValue(sum("com.example.app.Mode"), [name, prim("ordinal", "4")]).text).toBe("ROUTE_PLANNING");
  });
  it("shows a collection's size", () => {
    expect(describeValue(sum("java.util.ArrayList"), [prim("size", "5")]).text).toBe("ArrayList[5]");
    expect(describeValue(sum("java.util.HashMap"), [prim("size", "1284")]).text).toBe("HashMap[1,284]");
  });
  it("shows an array's length", () => {
    expect(describeValue(sum("byte[]", { kind: "primitive_array", length: 36 })).text).toBe("byte[36]");
  });
  it("falls back to the short type name", () => {
    expect(describeValue(sum("com.example.app.DeliveryDao")).text).toBe("DeliveryDao");
  });
});
