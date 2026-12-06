import { describe, expect, it } from "vitest";
import { threadLabel } from "./threadLabel";

describe("threadLabel", () => {
  it("adds the serial so two threads with one name can be told apart", () => {
    expect(threadLabel({ name: "main", serial: 1 })).toBe("main #1");
  });
  it("shows hidden characters in a hostile name instead of obeying them", () => {
    expect(threadLabel({ name: "evil‮", serial: 7 })).toBe("evil\\u202E #7");
  });
});
