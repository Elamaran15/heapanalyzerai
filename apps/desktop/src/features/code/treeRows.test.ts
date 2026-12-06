import { expect, test } from "vitest";
import { treeRows } from "./treeRows";

const file = (path: string, bytes_held: number | null = null) => ({ path, dir: false, bytes_held, thread_count: 0 });
const dir = (path: string) => ({ path, dir: true, bytes_held: null, thread_count: 0 });
const nodes = [
  dir("src"), dir("src/main"), dir("src/main/java"), dir("src/main/java/com"), dir("src/main/java/com/acme"),
  file("src/main/java/com/acme/Main.java", 32),
  dir("src/main/java/com/acme/driver"), file("src/main/java/com/acme/driver/AppDriver.java", 432),
  dir("src/main/java/com/acme/repo"), dir("src/main/java/com/acme/repo/flags"), file("src/main/java/com/acme/repo/flags/FlagRepository.java", 1000),
];
const show = (closed = new Set<string>()) => treeRows(nodes, closed).map((r) => `${"  ".repeat(r.depth)}${r.dir ? "▸ " : ""}${r.label}`);

test("a chain of single folders is one row, folders come first and files sit under their folder", () => {
  expect(show()).toEqual([
    "▸ src/main/java/com/acme",
    "  ▸ driver",
    "    AppDriver.java",
    "  ▸ repo/flags",
    "    FlagRepository.java",
    "  Main.java",
  ]);
});

test("a closed folder hides everything under it", () => {
  expect(show(new Set(["src/main/java/com/acme/driver"]))).toEqual([
    "▸ src/main/java/com/acme",
    "  ▸ driver",
    "  ▸ repo/flags",
    "    FlagRepository.java",
    "  Main.java",
  ]);
});

test("rows keep the full path and the bytes held", () => {
  const r = treeRows(nodes, new Set()).find((x) => x.label === "FlagRepository.java");
  expect(r).toMatchObject({ path: "src/main/java/com/acme/repo/flags/FlagRepository.java", bytes: 1000, dir: false });
});
