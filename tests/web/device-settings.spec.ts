import { expect, test, type Page } from "@playwright/test";

const prefsKey = "nsh:dev.s1code.app:prefs";

async function failNextSave(page: Page, storedKey: string) {
  await page.evaluate((key) => {
    const save = Storage.prototype.setItem;
    Storage.prototype.setItem = function (name, value) {
      if (name === key) {
        Storage.prototype.setItem = save;
        document.documentElement.setAttribute("data-test-failed-write", key);
        throw new DOMException("Storage full", "QuotaExceededError");
      }
      return save.call(this, name, value);
    };
  }, storedKey);
}

async function blockPreferences(page: Page) {
  await page.addInitScript((key) => {
    localStorage.setItem(key, JSON.stringify({ notifyDone: true, timeFormat: "24h", onboarding_completed_at: "2026-01-01T00:00:00Z" }));
    localStorage.setItem("nsh:dev.s1code.app:locale", "zh-CN");
    localStorage.setItem("nsh:dev.s1code.app:theme", "dark");
    localStorage.setItem("nsh:dev.s1code.app:chat-width", "wide");
    const read = Storage.prototype.getItem;
    Storage.prototype.getItem = function (name) {
      if (name === key && !document.documentElement.hasAttribute("data-read-enabled")) {
        throw new DOMException("Storage inaccessible", "InvalidStateError");
      }
      return read.call(this, name);
    };
  }, prefsKey);
}

test("a failed preference save rolls back the switch and cannot leak into another setting", async ({ page }) => {
  await page.goto("/");
  const id = (key: string) => page.getByTestId(key);
  await id("nav-settings").click();
  const done = id("setting-notify-done");
  await expect(done).not.toBeChecked();
  await failNextSave(page, prefsKey);
  await done.click();
  await expect(page.locator("html")).toHaveAttribute("data-test-failed-write", prefsKey);
  await expect(done).not.toBeChecked();
  await id("setting-confirm-delete").click();
  await expect(id("setting-confirm-delete")).not.toBeChecked();
  await page.reload();
  await id("nav-settings").click();
  await expect(done).not.toBeChecked();
  await expect(id("setting-confirm-delete")).not.toBeChecked();
});

test("unreadable preferences can be retried without overwriting the old values", async ({ page }) => {
  await blockPreferences(page);
  await page.goto("/");
  await expect(page.getByTestId("storage-retry")).toBeVisible();
  await page.evaluate(() => document.documentElement.setAttribute("data-read-enabled", ""));
  await page.getByTestId("storage-retry").click();
  await page.getByTestId("nav-settings").click();
  await expect(page.getByTestId("setting-notify-done")).toBeChecked();
  await expect(page.getByTestId("setting-time-format")).toContainText("24");
  await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
  await page.getByTestId("settings-nav-appearance").click();
  for (const choice of ["theme-dark", "setting-chat-width-wide"]) {
    await expect(page.getByTestId(choice)).toHaveAttribute("aria-selected", "true");
  }
});

test("a damaged preference file remains available for recovery after entering the workspace", async ({ page }) => {
  await page.addInitScript((key) => localStorage.setItem(key, "{"), prefsKey);
  await page.goto("/");
  await expect(page.getByTestId("storage-retry")).toBeVisible();
  await page.getByTestId("storage-continue").click();
  await page.getByTestId("nav-settings").click();
  const toggle = page.getByTestId("setting-notify-done");
  await toggle.click();
  await expect(toggle).not.toBeChecked();
  await expect.poll(() => page.evaluate((key) => localStorage.getItem(key), prefsKey)).toBe("{");
});

test("appearance changes are rolled back when their device storage refuses the write", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await page.goto("/");
  await id("nav-settings").click();
  const lang = page.locator("html");
  await failNextSave(page, "nsh:dev.s1code.app:locale");
  await id("setting-locale").click();
  await id("setting-locale-zh-CN").click();
  await expect(lang).toHaveAttribute("data-test-failed-write", /:locale$/);
  await expect(lang).toHaveAttribute("lang", "en");
  await id("settings-nav-appearance").click();
  await failNextSave(page, "nsh:dev.s1code.app:theme");
  await id("theme-dark").click();
  await expect(lang).toHaveAttribute("data-test-failed-write", /:theme$/);
  await expect(id("theme-system")).toHaveAttribute("aria-selected", "true");
  await failNextSave(page, "nsh:dev.s1code.app:chat-width");
  await id("setting-chat-width-wide").click();
  await expect(lang).toHaveAttribute("data-test-failed-write", /:chat-width$/);
  await expect(id("setting-chat-width-default")).toHaveAttribute("aria-selected", "true");
});

test("following the system again brings back its language without a restart", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await page.goto("/");
  await id("nav-settings").click();
  const lang = page.locator("html");
  await expect(lang).toHaveAttribute("lang", "en");
  for (const [choice, shown] of [["zh-CN", "zh-CN"], ["system", "en"], ["en", "en"], ["zh-CN", "zh-CN"], ["system", "en"]]) {
    await id("setting-locale").click();
    await id("setting-locale-" + choice).click();
    await expect(lang).toHaveAttribute("lang", shown);
  }
});

test("two views follow device choices and editing a second field keeps the first", async ({ page }) => {
  await page.goto("/");
  const other = await page.context().newPage();
  try {
    await other.goto("/");
    for (const view of [page, other]) await view.getByTestId("nav-settings").click();
    await page.getByTestId("setting-notify-done").click();
    await expect(other.getByTestId("setting-notify-done")).toBeChecked();
    await other.getByTestId("setting-confirm-delete").click();
    await expect(page.getByTestId("setting-confirm-delete")).not.toBeChecked();
    await expect(page.getByTestId("setting-notify-done")).toBeChecked();
    await other.getByTestId("setting-locale").click();
    await other.getByTestId("setting-locale-zh-CN").click();
    await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
    for (const view of [page, other]) await view.getByTestId("settings-nav-appearance").click();
    await page.getByTestId("theme-dark").click();
    await expect(other.getByTestId("theme-dark")).toHaveAttribute("aria-selected", "true");
    await other.getByTestId("setting-chat-width-wide").click();
    await expect(page.getByTestId("setting-chat-width-wide")).toHaveAttribute("aria-selected", "true");
    await page.getByTestId("setting-code-font").click();
    await page.getByTestId("setting-code-font-other").click();
    const custom = page.getByTestId("setting-code-font-name").getByRole("textbox");
    await custom.fill("Preview Mono");
    await custom.press("Enter");
    await expect(other.getByTestId("setting-code-font-name").getByRole("textbox")).toHaveValue("Preview Mono");
    await expect(other.getByTestId("setting-code-font-name").getByRole("textbox")).not.toBeFocused();
    await other.getByTestId("setting-code-font").click();
    await other.getByTestId("setting-code-font-Menlo").click();
    await expect(page.getByTestId("setting-code-font-name")).toHaveCount(0);
    await expect(page.getByTestId("setting-code-font")).toContainText("Menlo");
    await page.reload();
    await page.getByTestId("nav-settings").click();
    await expect(page.getByTestId("setting-confirm-delete")).not.toBeChecked();
    await expect(page.getByTestId("setting-notify-done")).toBeChecked();
  } finally {
    await other.close();
  }
});

test("device controls survive a reload and remain private to that browser profile", async ({ page, browser, baseURL }) => {
  const id = (name: string) => page.getByTestId(name);
  const choose = async (name: string, option: string) => {
    await id(name).click();
    await id(name + "-" + option).click();
    await expect(id(name + "-" + option)).not.toBeVisible();
  };
  const select = async (name: string) => {
    await id(name).click();
    await expect(id(name)).toHaveAttribute("aria-selected", "true");
  };
  const controls = new Map([
    ["setting-navigation-review", false],
    ["setting-confirm-delete", false],
    ["setting-notify-approval", false],
    ["setting-notify-done", true],
  ]);
  const diffs = new Map([
    ["setting-diff-whitespace", false],
    ["setting-diff-wrap", false],
    ["setting-proactive-panels", true],
    ["setting-pr-links-in-app", false],
  ]);
  const check = async (choices: Map<string, boolean>, edit: boolean) => {
    for (const [name, checked] of choices) {
      if (edit) await id(name).click();
      await expect(id(name)).toBeChecked({ checked });
    }
  };
  await page.goto("/");
  await id("nav-settings").click();
  await choose("setting-time-format", "12h");
  await choose("setting-time-format", "24h");
  await check(controls, true);
  await id("settings-nav-appearance").click();
  await select("theme-light");
  await select("theme-dark");
  await select("setting-diff-colors-blueOrange");
  await select("setting-chat-width-narrow");
  await select("setting-chat-width-wide");
  await choose("setting-code-size", "18");
  await choose("setting-code-font", "Menlo");
  await choose("setting-code-font", "other");
  await id("setting-code-font-name").getByRole("textbox").fill("Test Mono");
  await id("setting-code-font-name").getByRole("textbox").press("Enter");
  await expect(id("appearance-preview")).toBeVisible();
  await id("settings-nav-diffs").click();
  await select("setting-diff-layout-split");
  await select("setting-diff-file-state-expanded");
  await check(diffs, true);
  await id("settings-nav-chat").click();
  await select("send-mod-enter");
  await id("settings-nav-general").click();
  await choose("setting-locale", "zh-CN");
  await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
  await id("settings-back").click();
  await expect(id("nav-review")).toHaveCount(0);
  await page.reload();
  await id("nav-settings").click();
  await check(controls, false);
  await expect(id("setting-time-format")).toContainText("24");
  await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
  await id("settings-nav-appearance").click();
  for (const name of ["theme-dark", "setting-diff-colors-blueOrange", "setting-chat-width-wide"]) {
    await expect(id(name)).toHaveAttribute("aria-selected", "true");
  }
  await expect(id("setting-code-size")).toContainText("18");
  await expect(id("setting-code-font-name").getByRole("textbox")).toHaveValue("Test Mono");
  await id("settings-nav-diffs").click();
  await expect(id("setting-diff-layout-split")).toHaveAttribute("aria-selected", "true");
  await expect(id("setting-diff-file-state-expanded")).toHaveAttribute("aria-selected", "true");
  await check(diffs, false);
  await id("settings-nav-chat").click();
  await expect(id("send-mod-enter")).toHaveAttribute("aria-selected", "true");
  const other = await browser.newPage({ baseURL });
  try {
    await other.goto("/");
    await other.getByTestId("nav-settings").click();
    await expect(other.locator("html")).toHaveAttribute("lang", "en");
    await expect(other.getByTestId("setting-confirm-delete")).toBeChecked();
    await expect(other.getByTestId("setting-notify-done")).not.toBeChecked();
    await other.getByTestId("settings-nav-appearance").click();
    await expect(other.getByTestId("theme-system")).toHaveAttribute("aria-selected", "true");
    await expect(other.getByTestId("setting-chat-width-default")).toHaveAttribute("aria-selected", "true");
  } finally {
    await other.close();
  }
});

test("retrying after entering the workspace restores preferences without replacing a new draft", async ({ page }) => {
  await blockPreferences(page);
  const id = (name: string) => page.getByTestId(name);
  await page.goto("/");
  await id("storage-continue").click();
  await id("nav-new").click();
  const composer = id("new-input").locator("textarea");
  await composer.fill("This draft was typed while storage was unavailable.");
  await id("nav-settings").click();
  const retry = id("settings-storage-retry");
  await expect(retry).toBeVisible();
  await page.evaluate(() => document.documentElement.setAttribute("data-read-enabled", ""));
  await retry.click();
  await expect(retry).toBeHidden();
  await expect(id("setting-notify-done")).toBeChecked();
  await id("settings-back").click();
  await expect(id("new-input")).toContainText("This draft was typed while storage was unavailable.");
});

test("the update channel rolls back when its preference cannot be saved", async ({ page }) => {
  await page.addInitScript(() => {
    localStorage.setItem("nsh:dev.s1code.app:app-updater-fixture", JSON.stringify({ canSwitchChannel: true }));
  });
  const id = (name: string) => page.getByTestId(name);
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-nav-about").click();
  const channel = id("about-update-channel");
  await expect(channel).toContainText("Stable");
  await failNextSave(page, prefsKey);
  await channel.click();
  await id("about-update-channel-nightly").click();
  await expect(page.locator("html")).toHaveAttribute("data-test-failed-write", prefsKey);
  await expect(channel).toContainText("Stable");
  await channel.click();
  await id("about-update-channel-nightly").click();
  await expect(channel).toContainText("Nightly");
  await page.reload();
  await id("nav-settings").click();
  await id("settings-nav-about").click();
  await expect(channel).toContainText("Nightly");
});
