// Fails when a production dependency carries a licence outside the allowed list (project rule P3).
import { execSync } from "node:child_process";

const ALLOWED = new Set([
  "MIT",
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "0BSD",
  "MIT OR Apache-2.0",
  "Apache-2.0 OR MIT",
]);

// Fonts only: OFL-1.1 allows bundling a font in an app (not selling the font alone). Founder decision, 2026-11-19.
const FONT_ONLY = new Set(["OFL-1.1"]);
const isFont = (name) => name.startsWith("@fontsource/") || name.startsWith("@fontsource-variable/");

const out = execSync("pnpm licenses list --json --prod", { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
// Output is { "<licence expression>": [{ name, versions, ... }] }.
const byLicence = JSON.parse(out);

const bad = [];
for (const [licence, pkgs] of Object.entries(byLicence)) {
  // A compound expression passes when any OR-alternative is allowed: we may choose that one.
  const choices = licence.replace(/[()]/g, "").split(/\s+OR\s+/);
  if (ALLOWED.has(licence) || choices.some((c) => ALLOWED.has(c))) continue;
  for (const p of pkgs) if (!(FONT_ONLY.has(licence) && isFont(p.name))) bad.push(`${p.name}@${(p.versions ?? []).join(",")}: ${licence}`);
}

if (bad.length) {
  console.error("Disallowed licences:\n" + bad.join("\n"));
  process.exit(1);
}
console.log(`licence check passed (${Object.keys(byLicence).join(", ")})`);
