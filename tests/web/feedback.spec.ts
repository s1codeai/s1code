import { expect, test } from "@playwright/test";
import { selectSeededThread } from "./checkout";

const draftsKey = "nsh:dev.s1code.app:composer-drafts";

test("an unreadable thread reports the failure and can be opened again on the same connection", async ({ page }) => {
  let reject = true;
  let connections = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    connections++;
    const server = route.connectToServer();
    route.onMessage((data) => {
      const request = JSON.parse(String(data));
      if (request.op === "thread.subscribe" && reject) {
        reject = false;
        route.send(JSON.stringify({ id: request.id, ok: false, error: { code: "internal", params: { retryable: false } } }));
      } else server.send(data);
    });
  });
  await page.goto("/");
  await expect(page.getByTestId("thread-load-error")).toBeVisible();
  await page.getByTestId("nav-new").click();
  await expect(page.getByTestId("new-input")).toBeVisible();
  await selectSeededThread(page);
  await expect(page.getByTestId("conversation")).toContainText("The context menu owns");
  await expect(page.getByTestId("thread-load-error")).toHaveCount(0);
  expect(connections).toBe(1);
});

test("a rejected write warns and the next edit saves the full draft", async ({ page }) => {
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  const input = page.getByTestId("new-input");
  await input.click();
  await page.evaluate((key) => {
    const write = Storage.prototype.setItem;
    Storage.prototype.setItem = function (name, value) {
      if (name === key) {
        Storage.prototype.setItem = write;
        throw new DOMException("Storage full", "QuotaExceededError");
      }
      return write.call(this, name, value);
    };
  }, draftsKey);
  await page.keyboard.insertText("Keep this");
  await expect(page.getByTestId("toast-icon-error")).toBeVisible();
  await expect(input).toContainText("Keep this");
  await page.keyboard.insertText(" too");
  await page.waitForFunction((key) => JSON.parse(localStorage.getItem(key) ?? "{}")["new-thread"]?.text === "Keep this too", draftsKey);
  await page.reload();
  await page.getByTestId("draft-chat").click();
  await expect(input).toContainText("Keep this too");
});

test("one unreadable draft survives editing and reloading another", async ({ page }) => {
  const unreadable = { text: 17 };
  await page.addInitScript(({ key, entry }) => {
    if (localStorage.getItem(key) === null) {
      localStorage.setItem(key, JSON.stringify({ "new-thread": { text: "Readable" }, "remote/other": entry }));
    }
  }, { key: draftsKey, entry: unreadable });
  await page.goto("/");
  await expect(page.getByTestId("toast-icon-error")).toBeVisible();
  await page.getByTestId("nav-new").click();
  const input = page.getByTestId("new-input");
  await expect(input).toContainText("Readable");
  await input.click();
  await page.keyboard.press("End");
  await page.keyboard.insertText(" again");
  await expect(input).toContainText("Readable again");
  await page.waitForFunction((key) => JSON.parse(localStorage.getItem(key) ?? "{}")["new-thread"]?.text === "Readable again", draftsKey);
  const saved = await page.evaluate((key) => JSON.parse(localStorage.getItem(key) ?? "{}"), draftsKey);
  expect(saved["remote/other"]).toEqual(unreadable);
  await page.reload();
  await page.getByTestId("draft-chat").click();
  await expect(input).toContainText("Readable again");
});

test("editing after a truncated draft snapshot leaves the original storage intact", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 800 });
  await page.addInitScript((key) => localStorage.setItem(key, "{"), draftsKey);
  await page.goto("/");
  await expect(page.getByTestId("toast-icon-error")).toBeVisible();
  await expect(page.getByTestId("toast")).toBeInViewport({ ratio: 1 });
  await page.getByTestId("open-drawer").click();
  await page.getByTestId("nav-new").click();
  const input = page.getByTestId("new-input");
  await input.click();
  await page.keyboard.insertText("Session only");
  await expect(input).toContainText("Session only");
  expect(await page.evaluate((key) => localStorage.getItem(key), draftsKey)).toBe("{");
});

test("About copies diagnostics in place without a runtime error", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-about").click();
  const copy = page.getByTestId("about-copy");
  await expect(copy).toBeVisible();
  await expect(page.getByTestId("quit-app")).toHaveCount(0);
  await expect(page.getByTestId("quit-completely")).toHaveCount(0);
  await copy.click();
  await expect(copy).toHaveAccessibleName("Copied");
  expect(errors).toEqual([]);
});

test("Web shows provider versions without offering a desktop install", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await page.goto("/");
  const update = id("sidebar-updates");
  await expect(id("sidebar-updates-badge")).toBeVisible();
  await expect(update).toHaveText("");
  await expect(update).toHaveAccessibleName(/Update/);
  const sidebar = await id("sidebar").boundingBox();
  const settings = await id("nav-settings").boundingBox();
  const button = await update.boundingBox();
  if (!sidebar || !settings || !button) throw new Error("Missing sidebar controls");
  expect(button.y).toBeCloseTo(settings.y);
  expect(button.width).toBeCloseTo(settings.width);
  expect(sidebar.x + sidebar.width - button.x - button.width).toBeCloseTo(settings.x - sidebar.x);
  await update.click();
  const notice = id("updates-notice-popover");
  await expect(notice).toContainText("Fake Agent");
  await expect(notice).toContainText("1.0.0 → 1.1.0");
  await expect(notice).not.toContainText("s1code");
  await expect(id("updates-notice-start")).toBeEnabled({ timeout: 20000 });
  await expect(id("updates-dialog")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(notice).toHaveCount(0);
  await id("nav-settings").click();
  await id("settings-nav-providers").click();
  await expect(id("agents-update-all")).toBeEnabled();
});

test("a check with no offers can retry in About without adding a sidebar button", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  const resume = Promise.withResolvers<void>();
  let failed = false;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.result?.daemon_version) frame.result.update = {};
      route.send(JSON.stringify(frame));
    });
    route.onMessage(async (data) => {
      const { id, op } = JSON.parse(String(data));
      if (op === "daemon.release") route.send(JSON.stringify({ id, ok: true, result: null }));
      else if (op !== "agent.refresh") server.send(data);
      else if (!failed) {
        failed = true;
        route.send(JSON.stringify({ id, ok: false, error: { code: "disconnected" } }));
      } else {
        await resume.promise;
        route.send(JSON.stringify({ id, ok: true, result: [] }));
      }
    });
  });
  await page.goto("/");
  await expect(id("conversation")).toBeVisible();
  await id("nav-settings").click();
  await id("settings-nav-about").click();
  await id("about-check-updates").click();
  const notice = id("updates-notice-popover");
  await expect(notice).toContainText("Could not check provider updates.");
  await id("updates-recheck").click();
  await expect(notice).toContainText("Checking for updates");
  await page.keyboard.press("Escape");
  await expect(notice).toBeHidden();
  await id("settings-back").click();
  await expect(id("nav-settings")).toBeVisible();
  await expect(id("sidebar-updates")).toHaveCount(0);
  resume.resolve();
});
