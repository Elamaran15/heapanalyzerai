import { expect, test } from "vitest";
import { codeThread, yourCodeThreads } from "./codeThread";

const t = (serial: number, app_frame_count: number, retained_bytes: number | null, first_app_frame: number | null = app_frame_count ? 3 : null) =>
  ({ serial, name: `t${serial}`, app_frame_count, retained_bytes, first_app_frame });

test("the crash thread when it runs your code", () => {
  expect(codeThread([t(1, 5, 10), t(28, 2, 1)], 28)?.serial).toBe(28);
});

test("a crash thread with none of your code gives way to your code's thread keeping the most alive", () => {
  expect(codeThread([t(28, 0, 5), t(1, 9, 200), t(7, 3, 900)], 28)?.serial).toBe(7);
});

test("no thread runs your code: the crash thread, else the first", () => {
  expect(codeThread([t(1, 0, 1), t(28, 0, 5)], 28)?.serial).toBe(28);
  expect(codeThread([t(1, 0, 1)], null)?.serial).toBe(1);
});

test("the picker lists threads running your code, most memory first, with the crash thread kept", () => {
  expect(yourCodeThreads([t(28, 0, 5), t(1, 9, 200), t(7, 3, null), t(9, 1, 900)], 28).map((x) => x.serial)).toEqual([9, 1, 7, 28]);
});
