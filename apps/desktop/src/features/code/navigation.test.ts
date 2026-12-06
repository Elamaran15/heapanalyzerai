import { describe, expect, it } from "vitest";
import { outcome } from "./navigation";
import type { NavTargetHit } from "../../ipc/types";

const hit = (confidence: NavTargetHit["confidence"]): NavTargetHit => ({ path: "A.java", line: 1, confidence, label: "m", class_name: "A" });

describe("outcome", () => {
  it("is none for no hits", () => expect(outcome([])).toEqual({ none: true }));
  it("jumps for one exact hit", () => expect(outcome([hit("exact")])).toEqual({ jump: hit("exact") }));
  it("lists one likely hit", () => expect(outcome([hit("likely")])).toEqual({ list: [hit("likely")] }));
  it("lists two exact hits", () => expect(outcome([hit("exact"), hit("exact")])).toHaveProperty("list"));
});
