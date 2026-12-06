// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const h = vi.hoisted(() => ({
  rows: [
    { class: "com.acme.Main", path: "src/main/java/com/acme/Main.java", reason: null },
    { class: "com.acme.ml.Calc", path: null, reason: "No file named Calc.java in your source folders." },
    { class: "com.acme.gen.Model", path: "target/generated-sources/openapi/com/acme/gen/Model.java", reason: null },
  ],
}));
vi.mock("../../ipc/api", () => ({ api: { sourceCoverage: async () => h.rows, listSources: async () => [] } }));
import { SourceCoverage } from "./SourceCoverage";

afterEach(cleanup);
const show = () => render(<QueryClientProvider client={new QueryClient()}><SourceCoverage dump="d" /></QueryClientProvider>);

test("says how many classes of your code were found, and why each missing one was not", async () => {
  show();
  expect(await screen.findByText("Your code on the stacks: 3 classes, 2 found")).toBeTruthy();
  const missing = screen.getByRole("list", { name: "Not found in your source folders" });
  expect(within(missing).getByText("Calc").getAttribute("title")).toBe("com.acme.ml.Calc");
  expect(missing.textContent).toContain("No file named Calc.java in your source folders.");
  expect(screen.getByText(/1 generated at build time/)).toBeTruthy();
});

test("another source folder can be added right here", async () => {
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Add another source folder" }));
  expect(screen.getByRole("button", { name: "Add another source folder" }).getAttribute("aria-expanded")).toBe("true");
});

test("everything found says so in one line", async () => {
  h.rows = [h.rows[0]];
  show();
  expect(await screen.findByText("Your code on the stacks: 1 class, all found")).toBeTruthy();
  expect(screen.queryByRole("list", { name: "Not found in your source folders" })).toBeNull();
});
