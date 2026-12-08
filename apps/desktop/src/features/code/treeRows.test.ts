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
const show = (n = nodes, closed = new Set<string>()) => treeRows(n, closed).map((r) => `${"  ".repeat(r.depth)}${r.kind === "file" ? "" : `[${r.kind}] `}${r.label}`);

test("the source root is hidden, folders under it read as dotted packages, files sit under their package", () => {
  expect(show()).toEqual([
    "[package] com.acme",
    "  [package] driver",
    "    AppDriver.java",
    "  [package] repo.flags",
    "    FlagRepository.java",
    "  Main.java",
  ]);
});

test("a closed package hides everything under it", () => {
  expect(show(nodes, new Set(["src/main/java/com/acme/driver"]))).toEqual([
    "[package] com.acme",
    "  [package] driver",
    "  [package] repo.flags",
    "    FlagRepository.java",
    "  Main.java",
  ]);
});

test("each service folder is a module and its packages start at the source root", () => {
  const multi = [
    file("ordersvc/src/main/java/com/acme/orders/OrderService.java", 2048),
    file("ordersvc/src/main/java/com/acme/orders/web/OrderController.java", 64),
    file("billing/src/main/java/com/acme/billing/Invoice.java", 10),
  ];
  expect(show(multi)).toEqual([
    "[module] billing",
    "  [package] com.acme.billing",
    "    Invoice.java",
    "[module] ordersvc",
    "  [package] com.acme.orders",
    "    [package] web",
    "      OrderController.java",
    "    OrderService.java",
  ]);
});

test("main and test sources of one module each get a source-root row", () => {
  const both = [file("svc/src/main/java/com/acme/A.java"), file("svc/src/test/java/com/acme/ATest.java")];
  expect(show(both)).toEqual([
    "[module] svc",
    "  [root] main",
    "    [package] com.acme",
    "      A.java",
    "  [root] test",
    "    [package] com.acme",
    "      ATest.java",
  ]);
});

test("folders outside a Java source root stay plain folders", () => {
  expect(show([file("scripts/tools/gen.java")])).toEqual(["[folder] scripts/tools", "  gen.java"]);
});

test("rows keep the full path, the full package name and the bytes held", () => {
  const rows = treeRows(nodes, new Set());
  expect(rows.find((x) => x.label === "FlagRepository.java")).toMatchObject({ path: "src/main/java/com/acme/repo/flags/FlagRepository.java", bytes: 1000, dir: false });
  expect(rows.find((x) => x.label === "repo.flags")).toMatchObject({ path: "src/main/java/com/acme/repo/flags", title: "com.acme.repo.flags" });
});
