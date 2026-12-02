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
    timeout: 180000,
    gracefulShutdown: { signal: "SIGTERM", timeout: 10000 },
  },
});
