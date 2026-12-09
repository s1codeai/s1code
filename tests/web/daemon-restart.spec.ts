import { expect, test, type WebSocket as PageSocket } from "@playwright/test";
import { call } from "./daemon";

type Info = { pid: number; restart_unavailable?: string };

const isDaemonSocket = (socket: PageSocket) => new URL(socket.url()).pathname === "/s1-dev/socket";

test("restarting the supervised daemon brings a new process back and the page reconnects by itself", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const connected = page.waitForEvent("websocket", isDaemonSocket);
  await page.goto("/");
  await connected;
  const before = await call<Info>(origin, "daemon.info");
  expect(before.result?.restart_unavailable).toBeUndefined();

  const reconnected = page.waitForEvent("websocket", isDaemonSocket);
  const restart = await call(origin, "daemon.restart");
  expect(restart.ok).toBe(true);
  await reconnected;

  const after = await call<Info>(origin, "daemon.info");
  expect(after.result?.pid).toBeGreaterThan(0);
  expect(after.result?.pid).not.toBe(before.result?.pid);
});

test("Restart daemon in Settings shows the new process once the page is back", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-environment").click();
  const before = await call<Info>(origin, "daemon.info");
  await page.getByTestId("env-details").click();
  const status = page.getByTestId("env-process");
  await expect(status).toContainText(`PID ${before.result?.pid}`);
  const restart = page.getByTestId("env-restart");
  await expect(restart).toBeEnabled();

  const reconnected = page.waitForEvent("websocket", isDaemonSocket);
  await restart.click();
  await reconnected;
  await expect(restart).toBeEnabled();
  const after = await call<Info>(origin, "daemon.info");
  expect(after.result?.pid).not.toBe(before.result?.pid);
  await expect(status).toContainText(`PID ${after.result?.pid}`);
});
