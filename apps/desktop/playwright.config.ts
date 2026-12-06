import { defineConfig } from "@playwright/test";

// One worker: the target machine has 8 GB RAM. Runs against `pnpm dev`, which uses src/dev/mockIpc.ts.
export default defineConfig({
  testDir: "e2e",
  workers: 1,
  // Cold Vite start optimises dependencies on first load, which can outlast the 5 s default.
  expect: { timeout: 20_000 },
  use: { baseURL: "http://localhost:1420" },
  webServer: { command: "pnpm dev", url: "http://localhost:1420", reuseExistingServer: true, timeout: 120_000 },
});
