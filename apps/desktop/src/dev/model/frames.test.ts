import { describe, expect, it } from "vitest";
import { threads } from "../mockIpc";
import type { Frame } from "../../ipc/types";
import { appPackagesFrom, foldLabel, foldsOf, origin } from "./frames";

const appPackages = ["com.example.shop"];
const fr = (class_name: string, method = "m"): Frame => ({ class_name, method, source_file: null, line: null, native: false, locals: [] });

describe("fold labels", () => {
  it("names a fold by a rule only when most of its frames are known code", () => {
    expect(foldLabel([...Array(21).fill("org.h2.expression.function.StringFunction2"), "java.lang.Thread"])).toBe("Library code");
    expect(foldLabel(["java.util.concurrent.ThreadPoolExecutor", "java.util.concurrent.ThreadPoolExecutor$Worker", "java.lang.Thread"])).toBe("Thread pool");
  });
  const labels = (frames: Frame[]) => foldsOf(frames, appPackages).map((f) => `${f.end - f.start + 1}:${f.label}`);
  it("folds a parked pool worker's JDK frames under one label", () => {
    expect(labels(threads.find((t) => t.name === "download-worker-1")!.frames)).toEqual(["7:Thread parking"]);
  });
  it.each([
    ["sun.nio.ch.SocketDispatcher", "Socket read"],
    ["org.postgresql.core.PGStream", "PostgreSQL driver"],
    ["org.springframework.web.servlet.DispatcherServlet", "Spring MVC request handling"],
    ["io.other.Thing", "Library code"],
  ])("%s -> %s", (c, label) => {
    expect(labels([fr(c)])).toEqual([`1:${label}`]);
  });
});

describe("origin", () => {
  it("classifies app, lib and jdk", () => {
    expect(origin(fr("org.postgresql.core.PGStream"), appPackages)).toBe("lib");
    expect(origin(fr("java.util.Arrays"), appPackages)).toBe("jdk");
    expect(origin(fr("com.example.shop.X"), appPackages)).toBe("app");
    expect(origin(fr("com.example.shopping.X"), appPackages)).toBe("lib");
  });
});

describe("appPackagesFrom", () => {
  it("returns common prefixes, skipping JDK and org.", () => {
    expect(appPackagesFrom(["com.example.shop.files.A", "com.example.shop.orders.B", "java.util.X", "org.foo.Y"])).toEqual(["com.example.shop"]);
  });
});
