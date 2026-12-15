import { defineConfig } from "@playwright/test";
import { preferredSlot } from "../../scripts/lib/dev-instance.mjs";

const port = 19000 + preferredSlot(new URL("../..", import.meta.url).pathname);
const baseURL = `http://127.0.0.1:${port}`;

export default defineConfig({
  testDir: ".",
  forbidOnly: !!process.env.CI,
  workers: 1,
  timeout: 45000,
  use: { baseURL, viewport: { width: 1200, height: 800 }, reducedMotion: "reduce" },
  webServer: {
    command: `../../scripts/web.sh ${port}`,
    url: baseURL,
    env: { S1_FAKE_HOST_PRESSURE: "" },
    timeout: process.env.CI ? 1500000 : 180000,
    stdout: process.env.CI ? "pipe" : "ignore",
    gracefulShutdown: { signal: "SIGTERM", timeout: 10000 },
  },
});
