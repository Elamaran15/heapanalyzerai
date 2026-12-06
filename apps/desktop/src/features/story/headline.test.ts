import { describe, expect, it } from "vitest";
import type { Origin } from "../../ipc/types";
import { overview, report } from "../../dev/mockIpc";
import { crashThreadSerial, findingTarget, headline, isBystander, nextSteps, pickHolder, withAppFrame } from "./headline";

describe("pickHolder", () => {
  it("skips class loaders: they hold every static field, so they never explain a leak", () => {
    const rows = [{ class_name: "jdk.internal.loader.ClassLoaders$AppClassLoader" }, { class_name: "java.net.URLClassLoader" }, { class_name: "com.acme.CatalogCache" }];
    expect(pickHolder(rows)?.class_name).toBe("com.acme.CatalogCache");
  });
  it("nothing but class loaders gives no holder", () => {
    expect(pickHolder([{ class_name: "jdk.internal.loader.ClassLoaders$PlatformClassLoader" }])).toBeUndefined();
    expect(pickHolder([])).toBeUndefined();
  });
  it("a class merely named after a loader stays", () => {
    expect(pickHolder([{ class_name: "com.acme.ClassLoaderStats" }])?.class_name).toBe("com.acme.ClassLoaderStats");
  });
});


const noCrash = { ...report, crash_site: null };

describe("headline", () => {
  it("names the thread, the method and the buffer (Expert)", () => {
    expect(headline(report, overview, "expert", { largeLocal: "512 MB", largeNoun: "buffer" })).toBe(
      "download-worker-3 ran out of memory while ArchiveDownloader.readFully was growing a 512 MB buffer.",
    );
  });
  it("does not call a non-array a buffer", () => {
    const h = headline(report, overview, "expert", { largeLocal: "512 MB", largeNoun: "object" });
    expect(h).toBe("download-worker-3 ran out of memory while ArchiveDownloader.readFully was holding a 512 MB object.");
    expect(headline(report, overview, "plain", { largeLocal: "512 MB", largeNoun: "object" })).not.toContain("buffer");
  });
  it("does not claim a buffer it has not seen", () => {
    expect(headline(report, overview, "expert")).toBe("download-worker-3 ran out of memory in ArchiveDownloader.readFully.");
  });
  it("Plain avoids method names and thread ids", () => {
    const h = headline(report, overview, "plain", { largeLocal: "512 MB" });
    expect(h).toContain("512 MB");
    expect(h).not.toContain("readFully");
  });
  it("no crash site: names the biggest holder, in both modes", () => {
    const topHolder = { cls: "com.example.pricing.PriceRuleRepository", pct: 38 };
    for (const mode of ["expert", "plain"] as const)
      expect(headline(noCrash, overview, mode, { topHolder })).toBe("No thread ran out of memory. The biggest holder is PriceRuleRepository, keeping 38% of the heap alive.");
  });
  it("no crash site: the largest finding leads, ahead of the biggest holder", () => {
    const topHolder = { cls: "java.lang.Class", pct: 37 };
    const topFinding = { title: "A static map in CatalogCache keeps 14.3 MB", pct: 37 };
    expect(headline(noCrash, overview, "plain", { topHolder, topFinding })).toBe(
      "No thread ran out of memory. The largest finding: A static map in CatalogCache keeps 14.3 MB (37% of the heap).",
    );
  });
  it("no crash site before memory analysis has finished", () => {
    expect(headline(noCrash, overview, "expert")).toBe("No thread ran out of memory when this dump was taken.");
  });
  it("no crash site: arrays and class mirrors keep a plain name", () => {
    expect(headline(noCrash, overview, "plain", { topHolder: { cls: "byte[]", pct: 9 } })).toContain("The biggest holder is byte[],");
    expect(headline(noCrash, overview, "plain", { topHolder: { cls: "java.lang.Class", pct: 9 } })).toContain("The biggest holder is Class,");
  });
});

describe("nextSteps", () => {
  it.each([["crash", report], ["no crash", noCrash]])("%s: every step has evidence", (_n, r) => {
    const steps = nextSteps(r, overview);
    expect(steps.length).toBeGreaterThan(0);
    for (const s of steps) {
      expect(s.evidence.trim()).not.toBe("");
      expect(s.source).toBe("dump");
    }
  });
  it("no crash suggests capturing on OutOfMemoryError", () => {
    expect(nextSteps(noCrash, overview)[0].text).toContain("-XX:+HeapDumpOnOutOfMemoryError");
  });
  it("no crash: the largest finding first (as the headline), then the holder, then the capture tip", () => {
    const steps = nextSteps(noCrash, overview, {
      topHolder: { cls: "com.example.pricing.PriceRuleRepository", size: "92.0 MB", id: 4096 },
      topFinding: { title: "HashMap in PriceRuleRepository holds 1,200 entries.", target: { file: "com.example.pricing.PriceRuleRepository" } },
    });
    expect(steps.map((s) => s.text)).toEqual([
      "Start with the largest finding: HashMap in PriceRuleRepository holds 1,200 entries.",
      "Then look at PriceRuleRepository: it keeps 92.0 MB alive.",
      expect.stringContaining("-XX:+HeapDumpOnOutOfMemoryError"),
    ]);
    expect(steps[0].evidence).toBe("The largest finding in this dump.");
    expect(steps[0].target).toEqual({ file: "com.example.pricing.PriceRuleRepository" });
    expect(steps[1].evidence).toBe("Largest retained size in the dump");
    expect(steps[1].target).toEqual({ object: 4096 });
    expect(nextSteps(noCrash, overview, { topHolder: { cls: "X", size: "1 MB", id: 1 } }).length).toBe(2);
  });
});

describe("crashThreadSerial", () => {
  it("uses the serial the engine names, so pool threads sharing a name are told apart", () => {
    const crash = { ...report.crash_site!, certainty: "likely" as const, thread_serial: 32 };
    expect(crashThreadSerial(crash)).toBe(32);
    expect(crashThreadSerial(null)).toBeNull();
    const twins = overview.map((o) => ({ ...o, name: "pool" , pool_key: o.serial === 32 ? "twin" : o.pool_key }));
    expect(headline({ ...report, crash_site: crash }, twins, "plain")).toContain("“twin”");
  });
});

describe("withAppFrame", () => {
  const crash = report.crash_site!;
  const at = (i: number) => crash.frames[i].class_name;
  it("starts from the first frame that is your code, as the thread stack labels it", () => {
    const lastApp = crash.frames.length - 1;
    const origins = crash.frames.map((_, i): Origin => (i === lastApp ? "app" : "lib"));
    const moved = withAppFrame(crash, origins)!;
    expect(moved.frame_index).toBe(lastApp);
    const steps = nextSteps({ ...report, crash_site: moved }, overview);
    expect(steps[0].text).toContain(at(lastApp).slice(at(lastApp).lastIndexOf(".") + 1));
  });
  it("keeps the engine's frame when no frame is your code, or the labels are not loaded yet", () => {
    expect(withAppFrame(crash, crash.frames.map(() => "lib" as const))!.frame_index).toBe(crash.frame_index);
    expect(withAppFrame(crash, undefined)!.frame_index).toBe(crash.frame_index);
    expect(withAppFrame(null, undefined)).toBeNull();
  });
});

describe("findingTarget", () => {
  const f = (evidence: unknown[]) => ({ evidence }) as unknown as Parameters<typeof findingTarget>[0];
  it("a cited field opens its outer class's file; else a cited object; else nothing", () => {
    expect(findingTarget(f([{ kind: "object", id: 9 }, { kind: "field", class_name: "a.Cache$Inner", field: "m", is_static: true }]))).toEqual({ file: "a.Cache" });
    expect(findingTarget(f([{ kind: "object", id: 9 }]))).toEqual({ object: 9 });
    expect(findingTarget(f([]))).toBeUndefined();
  });
});

describe("a crash thread that only tripped over the full heap", () => {
  const lib = ["jdk", "lib", "lib"] as Origin[];
  const runsYourCode = [{ ...overview[0], app_frame_count: 0 }, { ...overview[0], serial: 1, app_frame_count: 4 }];
  it("is a bystander only when some other thread runs your code and its own stack has none", () => {
    expect(isBystander(lib, runsYourCode)).toBe(true);
    expect(isBystander(["lib", "app"] as Origin[], runsYourCode)).toBe(false);
    // No thread runs your code: "your code" is unknown (no sources, no setting), so nothing is claimed.
    expect(isBystander(lib, runsYourCode.map((o) => ({ ...o, app_frame_count: 0 })))).toBe(false);
    expect(isBystander(undefined, runsYourCode)).toBe(false);
  });
  it("the headline points at what holds the memory, not at the library frame", () => {
    const h = headline(report, overview, "expert", { bystander: true, topFinding: { title: "A static map keeps 433 MB alive.", pct: 28 } });
    expect(h).toBe("download-worker-3 ran out of memory in library code (ArchiveDownloader.readFully), but the memory is held elsewhere: A static map keeps 433 MB alive (28% of the heap).");
  });
  it("next steps lead with the finding and your code's thread, and never call library code yours", () => {
    const steps = nextSteps(report, overview, {
      bystander: true,
      topFinding: { title: "A static map keeps 433 MB alive.", target: { file: "com.acme.Flags" } },
      yourThread: { label: "main #1", size: "201.8 MB", serial: 1, frame: 9 },
    });
    expect(steps[0]).toMatchObject({ text: "Start with the largest finding: A static map keeps 433 MB alive.", target: { file: "com.acme.Flags" } });
    expect(steps[1]).toMatchObject({ text: "Follow your code on main #1: it keeps 201.8 MB alive.", target: { thread: 1, frame: 9 } });
    expect(steps.at(-1)?.text).toBe("download-worker-3 only tripped over the full heap: none of its frames is your code, so the fix is not there.");
    expect(steps.map((s) => s.evidence).join(" ")).not.toContain("last line of your code");
  });
  it("a thread's size not known yet is not shown as 0 B", () => {
    const steps = nextSteps(report, overview, { bystander: true, yourThread: { label: "main #1", size: null, serial: 1, frame: 9 } });
    expect(steps[0].text).toBe("Follow your code on main #1.");
    expect(steps[0].evidence).toBe("Of the threads running your code, this one runs the most of it.");
  });
});
