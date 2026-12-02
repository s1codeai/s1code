import { defineConfig } from "@playwright/test";

const port = 18836;
const baseURL = `http://127.0.0.1:${port}`;

export default defineConfig({
  testDir: ".",
  workers: 1,
  timeout: 45000,
  use: { baseURL, viewport: { width: 1200, height: 800 } },
  webServer: {
    command: `../../scripts/web.sh ${port}`,
    url: baseURL,
    timeout: process.env.CI ? 600000 : 180000,
    stdout: process.env.CI ? "pipe" : "ignore",
    gracefulShutdown: { signal: "SIGTERM", timeout: 10000 },
  },
});
