// @vitest-environment jsdom
import { afterEach, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AppPackages } from "../../ipc/types";

const h = vi.hoisted(() => ({ now: { packages: ["com.acme.shop", "com.acme.common"], source: "sources" } as AppPackages }));
vi.mock("../../ipc/api", async (orig) => ({
  ...(await orig<typeof import("../../ipc/api")>()),
  api: {
    appPackages: vi.fn(async () => h.now),
    setAppPackages: vi.fn(async (p: string[]) => {
      if (p.includes("1abc")) throw "\"1abc\" is not a Java package name, for example com.acme.shop.";
      return { packages: p, source: p.length ? "setting" : "guessed" };
    }),
  },
}));
import { api } from "../../ipc/api";
import { YourCode } from "./YourCode";

afterEach(cleanup);
const show = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <YourCode dump="d" />
    </QueryClientProvider>,
  );

test.each([
  ["sources", "(from your sources)"],
  ["guessed", "(guessed: connect sources or change this)"],
  ["setting", "(set by you)"],
] as const)("says where the list came from: %s", async (source, label) => {
  h.now = { packages: ["com.acme.shop", "com.acme.common"], source };
  show();
  expect(await screen.findByText(label)).toBeTruthy();
  expect(screen.getByText(/Your code: com\.acme\.shop, com\.acme\.common/)).toBeTruthy();
});

test("Change edits the list; Save trims it into packages", async () => {
  h.now = { packages: ["com.acme.shop", "com.acme.common"], source: "sources" };
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Change" }));
  const box = screen.getByRole("textbox", { name: "Your code's packages" }) as HTMLInputElement;
  expect(box.value).toBe("com.acme.shop, com.acme.common");
  fireEvent.change(box, { target: { value: " com.acme, org.acme " } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(api.setAppPackages).toHaveBeenCalledWith(["com.acme", "org.acme"]);
});

test("Use automatic clears the setting", async () => {
  h.now = { packages: ["net.mine"], source: "setting" };
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Change" }));
  fireEvent.click(screen.getByRole("button", { name: "Use automatic" }));
  expect(api.setAppPackages).toHaveBeenCalledWith([]);
});

test("a refused save shows why and keeps the box open", async () => {
  show();
  fireEvent.click(await screen.findByRole("button", { name: "Change" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Your code's packages" }), { target: { value: "1abc" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect((await screen.findByRole("alert")).textContent).toContain("is not a Java package name");
  expect(screen.getByRole("textbox", { name: "Your code's packages" })).toBeTruthy();
});
