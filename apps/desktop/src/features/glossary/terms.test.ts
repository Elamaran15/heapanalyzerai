import { expect, test } from "vitest";
import { GLOSSARY } from "./terms";

test("covers the terms a non-coder meets first", () => {
  for (const id of ["heap", "gc-root", "retained-size", "dominator", "shallow-size", "oom", "thread-state", "frame", "local-variable", "class-loader"]) expect(GLOSSARY).toHaveProperty(id);
});

test("every entry has a name and both wordings, and the wordings differ", () => {
  for (const [id, e] of Object.entries(GLOSSARY)) {
    expect(e.term.trim(), id).not.toBe("");
    expect(e.plain.trim(), id).not.toBe("");
    expect(e.expert.trim(), id).not.toBe("");
    expect(e.plain, id).not.toBe(e.expert);
  }
});

test("names are unique", () => {
  const names = Object.values(GLOSSARY).map((e) => e.term.toLowerCase());
  expect(new Set(names).size).toBe(names.length);
});
