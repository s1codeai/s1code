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
  await expect(page.getByTestId("settings-page-about").getByText(/^Quit (s1code|completely)$/)).toHaveCount(0);
  await copy.click();
  await expect(copy).toHaveAccessibleName("Copied");
  expect(errors).toEqual([]);
});

test("Web shows provider versions without offering a desktop install", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await page.goto("/");
  const update = id("sidebar-updates");
  await expect(update).toBeVisible();
  await expect(update).toHaveText("");
  await expect(update).toHaveAccessibleName(/Update/);
  const settings = await id("nav-settings").boundingBox();
  const glyph = await id("nav-settings").locator("img").boundingBox();
  const leading = await id("nav-new").locator("img").first().boundingBox();
  const trailing = await id("nav-add-project").boundingBox();
  const button = await update.boundingBox();
  const mark = await id("updates-button-mark").boundingBox();
  if (!settings || !glyph || !leading || !trailing || !button || !mark) throw new Error("Missing sidebar controls");
  expect(button.y).toBeCloseTo(settings.y);
  expect(button.width).toBeCloseTo(settings.width);
  expect(glyph.x + glyph.width / 2).toBeCloseTo(leading.x + leading.width / 2);
  expect(mark.x + mark.width / 2).toBeCloseTo(trailing.x + trailing.width / 2);
  expect(mark.y + mark.height / 2).toBeCloseTo(glyph.y + glyph.height / 2);
  await update.hover();
  const notice = id("updates-notice-popover");
  await expect(notice).toContainText("Fake Agent");
  await expect(notice).toContainText("1.0.0 → 1.1.0");
  await expect(notice).not.toContainText("s1code");
  await expect(id("updates-highlights")).toHaveCount(0);
  await expect(id("updates-notice-notes")).toHaveCount(0);
  await expect(id("updates-notice-start")).toBeEnabled({ timeout: 20000 });
  await expect(id("confirm-dialog")).toHaveCount(0);
  await update.click({ button: "right" });
  await expect(page.getByRole("menu")).toHaveCount(0);
  await id("nav-search").hover();
  await expect(notice).toHaveCount(0);
  await id("nav-settings").click();
  await id("settings-nav-providers").click();
  await expect(id("agents-update-all")).toBeEnabled();
});

test("pending updates show localized highlights on hover without changing the click action", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await page.addInitScript(() => {
    localStorage.setItem("nsh:dev.s1code.app:locale", "zh-CN");
    const notes = [
      "## 更新说明",
      "* 重连后保留草稿 by @example in https://github.com/example/app/pull/45",
      "* 记住窗口布局",
      "* 优化滚动",
      "* 恢复未读标记",
      "* 修复文件预览",
    ].join("\n");
    localStorage.setItem("nsh:dev.s1code.app:app-updater-fixture",
      JSON.stringify({ stable: { version: "9.1.0", notesByLocale: { "zh-CN": notes, en: "Other locale" } } }));
  });
  await page.goto("/");
  const update = id("sidebar-updates");
  const card = id("updates-notice-popover");
  const news = id("whats-new-dialog");
  await update.hover();
  await expect(card).toContainText("9.1.0");
  await expect(id("updates-highlights")).toContainText("重连后保留草稿");
  await expect(card).not.toContainText("@example");
  await expect(card).not.toContainText("恢复未读标记");
  await expect(id("updates-release-notes")).toHaveCount(0);
  await id("nav-search").hover();
  await expect(card).toBeHidden();
  await update.hover();
  await expect(card).toBeVisible();
  const chip = await id("updates-notice-notes").boundingBox();
  if (!chip) throw new Error("Missing the release notes chip");
  await page.mouse.move(chip.x + chip.width / 2, chip.y + chip.height / 2, { steps: 24 });
  await expect(card).toBeVisible();
  await id("updates-notice-notes").click();
  await expect(card).toBeHidden();
  await expect(news.getByTestId("updates-release-notes")).toContainText("修复文件预览");
  await expect(news.getByTestId("updates-release-notes")).toContainText("#45");
  await id("dialog-close").click();
  await expect(news).toBeHidden();
  await update.hover();
  await expect(card).toBeVisible();
  await update.click();
  await expect(id("updates-ready")).toBeVisible();
  await expect(id("confirm-dialog")).toHaveCount(0);
  await id("nav-settings").click();
  await id("settings-nav-about").click();
  const preview = id("updates-preview");
  await id("about-check-updates").hover();
  await expect(preview).toContainText("重连后保留草稿");
  await expect(preview).toContainText("已就绪");
  await id("about-update-details").click();
  await expect(id("updates-progress-popover")).toContainText("重连后保留草稿");
  await expect(preview).toBeHidden();
  await id("updates-notice-notes").click();
  await expect(news.getByTestId("updates-release-notes")).toContainText("修复文件预览");
  await expect(id("updates-progress-popover")).toBeHidden();
  await id("dialog-close").click();
  await expect(news).toBeHidden();
  await id("about-check-updates").click();
  const updated = id("updates-updated");
  await expect(updated).toContainText("已更新到 9.1.0");
  await expect(id("toast")).toHaveCount(0);
  await id("updates-whats-new").click();
  await expect(news).toContainText("修复文件预览");
  await expect(id("whats-new-version")).toHaveText("9.1.0");
  await expect(updated).toHaveCount(0);
  await id("dialog-close").click();
  await expect(news).toBeHidden();
});

test("a prepared update waits across settings and can be activated once from search", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await page.emulateMedia({ colorScheme: "dark" });
  await page.addInitScript(() => {
    localStorage.setItem("nsh:dev.s1code.app:app-updater-fixture", JSON.stringify({ stable: { version: "9.1.0" } }));
  });
  await page.clock.install();
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-nav-about").click();
  const action = id("about-check-updates");
  await expect(action).toHaveText("Update all");
  await action.click();
  await expect(action).toHaveText("Restart and update");
  await page.clock.fastForward(60_000);
  await expect(action).toHaveText("Restart and update");
  await expect(id("updates-floating")).toHaveCount(0);
  await id("settings-nav-environment").click();
  await expect(id("environments-update-all")).toHaveText("Restart and update");
  await expect(page.getByTestId(/^update-machine-/)).toHaveCount(0);
  await id("settings-back").click();
  await expect(id("sidebar-updates")).toHaveAccessibleName("Restart and update");
  await expect(id("sidebar-updates")).toHaveText("");
  await expect(id("sidebar-updates").locator("img").locator("..")).toHaveCSS("background-color", "rgb(255, 255, 255)");
  await id("nav-search").click();
  await id("search-command").getByRole("textbox").fill("Check for updates");
  await id("search-dialog").getByText("Restart and update", { exact: true }).click();
  await expect(id("updates-updated")).toHaveText("Updated to 9.1.0");
  await expect(id("toast")).toHaveCount(0);
  await expect(id("confirm-dialog")).toHaveCount(0);
  await expect(id("sidebar-updates")).toHaveCount(0);
  await page.clock.fastForward(6_000);
  await expect(id("updates-updated")).toHaveCount(0);
  await expect(id("sidebar-updates")).toBeVisible();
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
