// Dev-only reference of the engine rules in crates/heap-core/src/threads.rs; it only builds the mock engine's answers.
import { isJdk } from "../../ipc/api";
import type { Fold, Frame } from "../../ipc/types";

export type Origin = "app" | "lib" | "jdk";

const inPkg = (c: string, p: string) => c === p || c.startsWith(p + ".");

export const origin = (f: Frame, appPackages: string[]): Origin =>
  isJdk(f.class_name) ? "jdk" : appPackages.some((p) => inPkg(f.class_name, p)) ? "app" : "lib";

// Labels per spec section 6.3; first match wins, so specific rules precede broad ones.
export const FOLD_RULES: [RegExp, string][] = [
  [/^(jdk\.internal\.misc\.Unsafe|java\.util\.concurrent\.locks\.LockSupport)\b/, "Thread parking"],
  [/^(java\.util\.concurrent\.(ThreadPoolExecutor|FutureTask|Executors)|java\.lang\.Thread$|org\.apache\.tomcat\.util\.threads\.)/, "Thread pool"],
  [/^java\.(io\.(InputStream|OutputStream|ByteArrayOutputStream)|util\.Arrays)\b/, "JDK stream copy"],
  [/^(sun\.nio\.ch\.|java\.net\.)/, "Socket read"],
  [/^org\.postgresql\./, "PostgreSQL driver"],
  [/^org\.springframework\.web\./, "Spring MVC request handling"],
];

// Rule priority, not frame order, picks the label so it is the same in both stack orders.
// A rule names the fold only when at least half its frames are code the rules know.
export const foldLabel = (cs: string[]) =>
  cs.filter((c) => FOLD_RULES.some(([re]) => re.test(c))).length * 2 < cs.length
    ? "Library code"
    : (FOLD_RULES.find(([re]) => cs.some((c) => re.test(c)))?.[1] ?? "Library code");

export const isOom = (f: Frame) => f.method === "<init>" && /(^|\.)OutOfMemoryError$/.test(f.class_name);

// Inclusive runs of non-app, non-OOM frames: what the engine reports as `folds` from thread_stack.
export function foldsOf(frames: Frame[], appPackages: string[]): Fold[] {
  const foldable = (f: Frame) => origin(f, appPackages) !== "app" && !isOom(f);
  const folds: Fold[] = [];
  for (let i = 0; i < frames.length; ) {
    if (!foldable(frames[i])) {
      i++;
      continue;
    }
    const start = i;
    while (i < frames.length && foldable(frames[i])) i++;
    folds.push({ start, end: i - 1, label: foldLabel(frames.slice(start, i).map((f) => f.class_name)) });
  }
  return folds;
}

// Common package prefix of the app's classes, grouped by their first two package segments.
// Classes under java./org./com.sun. etc. are skipped (shortcut: skips every org. class so an app on org.* is missed, upgrade when the Settings override lands).
export function appPackagesFrom(classNames: string[]): string[] {
  const groups = new Map<string, string[][]>();
  for (const c of classNames) {
    if (isJdk(c) || c.startsWith("org.")) continue;
    const pkg = c.split(".").slice(0, -1);
    if (!pkg.length) continue;
    const k = pkg.slice(0, 2).join(".");
    groups.set(k, [...(groups.get(k) ?? []), pkg]);
  }
  return [...groups.values()].map((pkgs) => {
    const first = pkgs[0];
    let n = first.length;
    for (const p of pkgs) while (n > 0 && p.slice(0, n).join(".") !== first.slice(0, n).join(".")) n--;
    return first.slice(0, n).join(".");
  });
}
