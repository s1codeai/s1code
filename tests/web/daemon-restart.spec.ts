import { expect, test, type Page, type WebSocket as PageSocket } from "@playwright/test";
import { call } from "./daemon";

type Info = { pid: number; restart_unavailable?: string };

const isDaemonSocket = (socket: PageSocket) => new URL(socket.url()).pathname === "/s1-dev/socket";

const nextLiveSocket = (page: Page) =>
  new Promise<void>((live) => {
    page.on("websocket", (socket) => {
      if (isDaemonSocket(socket)) socket.once("framereceived", () => live());
    });
  });

async function nextDaemonInfo(page: Page) {
  const socket = await page.waitForEvent("websocket", isDaemonSocket);
  await socket.waitForEvent("framesent", {
    predicate: ({ payload }) => JSON.parse(payload.toString()).op === "daemon.info",
  });
}

test("the app reads daemon capabilities before opening settings and refreshes them on reconnect", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const connected = nextDaemonInfo(page);
  await page.goto("/");
  await connected;
  const before = await call<Info>(origin, "daemon.info");
  expect(before.result?.restart_unavailable).toBeUndefined();

  const reconnected = nextDaemonInfo(page);
  const restart = await call(origin, "daemon.restart");
  expect(restart.ok).toBe(true);
  await reconnected;

  const after = await call<Info>(origin, "daemon.info");
  expect(after.result?.pid).toBeGreaterThan(0);
  expect(after.result?.pid).not.toBe(before.result?.pid);
});

test("Restart background service on This Mac brings the page back on a new process", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-machines").click();
  const before = await call<Info>(origin, "daemon.info");
  await page.getByTestId("env-remote-menu-local").click();
  const restart = page.getByTestId("env-restart");
  await expect(restart).toBeEnabled();

  const reconnected = nextLiveSocket(page);
  await restart.click();
  await reconnected;
  await expect(page.getByTestId("env-status")).toHaveText("Online");
  const after = await call<Info>(origin, "daemon.info");
  expect(after.result?.pid).not.toBe(before.result?.pid);
});
