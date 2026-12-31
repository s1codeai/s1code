import { expect, test, type Page } from "@playwright/test";
import { closeAddMachine, openLinkWay } from "./pairing";
import { holdUsage } from "./usage";

async function open(page: Page, width: number) {
  await page.setViewportSize({ width, height: 680 });
  await page.goto("/");
  if (width < 600) await page.getByTestId("open-drawer").click();
  await page.getByTestId("nav-settings").click();
  await expect(page.getByTestId("settings-nav")).toBeVisible();
  return page.getByTestId("settings-search").getByRole("textbox");
}

for (const width of [1200, 620, 360]) {
  test("every settings section opens with a single title and an unobstructed way back at " + width, async ({ page }) => {
    await open(page, width);
    const nav = page.getByTestId("settings-nav");
    const pages = ["general", "appearance", "chat", "shortcuts", "agents", "permissions", "browser", "usage", "projects", "git", "diffs", "worktrees", "machines", "about"];
    for (const locale of ["en", "zh-CN"]) {
      for (const section of pages) {
        const entry = page.getByTestId("settings-nav-" + section);
        await entry.click();
        const content = page.getByTestId(section === "usage" ? "usage-page" : "settings-page-" + section);
        await expect(content).toBeInViewport();
        if (section === "general" && locale === "zh-CN") {
          await page.getByTestId("setting-locale").click();
          await page.getByTestId("setting-locale-zh-CN").click();
        }
        await expect(page.locator("html")).toHaveAttribute("lang", locale);
        if (width < 600) {
          const back = page.getByTestId("settings-narrow-back");
          await expect(back).toContainText(locale === "en" ? "Settings" : "设置");
          await expect(back).toBeInViewport({ ratio: 1 });
          await back.click();
          await expect(nav).toBeVisible();
          await expect(entry).toBeFocused();
        } else await expect(entry).toHaveAttribute("aria-selected", "true");
      }
    }
  });
}

test("settings search follows arrow keys without dropping the input and submits the highlighted result", async ({ page }) => {
  const search = await open(page, 1180);
  await page.keyboard.press("ControlOrMeta+f");
  await expect(search).toBeFocused();
  await search.fill("model");
  const results = page.getByTestId("settings-results").getByTestId(/^settings-result-/);
  await expect(results.first()).toHaveAttribute("aria-selected", "true");
  await search.press("ArrowDown");
  await expect(search).toBeFocused();
  await expect(results.nth(1)).toHaveAttribute("aria-selected", "true");
  await search.press("ArrowUp");
  await expect(results.first()).toHaveAttribute("aria-selected", "true");
  await search.fill("侧聊");
  await search.press("Enter");
  await expect(page.getByTestId("settings-row-settings.key.newSideChat")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+f");
  await search.fill("not-a-matching-setting");
  await search.press("Enter");
  await expect(page.getByTestId("settings-results")).toBeVisible();
  await search.press("Escape");
  await expect(search).toHaveValue("");
  await expect(page.getByTestId("settings-page-shortcuts")).toBeVisible();
});

test("Escape retraces search, settings and the workspace in a compact layout", async ({ page }) => {
  const search = await open(page, 390);
  await search.fill("侧聊");
  const target = page.getByTestId("settings-result-settings.key.newSideChat");
  await target.click();
  await expect(page.getByTestId("settings-row-settings.key.newSideChat")).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(target).toBeFocused();
  await expect(search).toHaveValue("侧聊");
  await page.keyboard.press("Escape");
  await expect(search).toHaveValue("");
  await expect(page.getByTestId("settings-nav-general")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("settings")).toHaveCount(0);
});

test("Add machine opens the same dialog from settings search and the palette", async ({ page }) => {
  const search = await open(page, 1120);
  await search.fill("添加机器");
  await search.press("Enter");
  const dialog = page.getByTestId("add-machine");
  await expect(dialog).toBeVisible();
  await closeAddMachine(page);
  await page.getByTestId("settings-back").click();
  await page.keyboard.press("ControlOrMeta+k");
  const input = page.getByTestId("search-command").getByRole("textbox");
  await input.fill("Add machine");
  await input.press("Enter");
  await expect(dialog).toBeVisible();
  await expect(await openLinkWay(page)).toBeFocused();
  await closeAddMachine(page);
});

test("keyboard selection leaves visible results in place, wraps and follows a shorter window", async ({ page }) => {
  const input = await open(page, 1100);
  await input.fill("a");
  const selected = page.locator('[data-testid^="settings-result-"][aria-selected="true"]');
  const results = page.getByTestId("settings-results");
  const first = page.getByTestId(/^settings-result-/).first();
  await expect(first).toHaveAttribute("aria-selected", "true");
  const anchor = await results.boundingBox();
  await input.press("ArrowDown");
  await expect(page.getByTestId(/^settings-result-/).nth(1)).toHaveAttribute("aria-selected", "true");
  await expect.poll(async () => (await results.boundingBox())?.y).toBe(anchor?.y);
  await input.press("ArrowUp");
  await expect(first).toHaveAttribute("aria-selected", "true");
  const key = await first.getAttribute("data-testid");
  const title = await first.getAttribute("aria-label");
  await input.press("ArrowUp");
  await expect(selected).not.toHaveAttribute("data-testid", key!);
  await expect(selected).toBeInViewport({ ratio: 1 });
  const last = await selected.getAttribute("data-testid");
  await page.setViewportSize({ width: 970, height: 480 });
  await expect(selected).toHaveAttribute("data-testid", last!);
  await expect(selected).toBeInViewport({ ratio: 1 });
  await input.press("ArrowDown");
  await expect(selected).toHaveAttribute("data-testid", key!);
  await expect(selected.getByText(title!, { exact: true })).toBeInViewport({ ratio: 1 });
  await expect(input).toBeFocused();
  await page.getByTestId("settings-clear-search").click();
  await expect(input).toHaveValue("");
  await expect(input).toBeFocused();
});

test("async settings and empty results keep keyboard focus after their content is loaded", async ({ page }) => {
  const input = await open(page, 1100);
  const id = (name: string) => page.getByTestId(name);
  for (const [query, key] of [
    ["Usage trend", "usage.trend"],
    ["Plan limits", "usage.group.limits"],
    ["Price overrides", "usage.group.prices"],
    ["Model output speed", "usage.modelSpeed"],
    ["可以使用这台电脑的设备", "sharing.clients"],
    ["s1code-app", "settings.githubApp.name"],
    ["Check for updates", "settings.about.product"],
  ]) {
    await input.fill(query);
    await id("settings-result-" + key).click();
    await expect(id("settings-results")).not.toBeVisible();
    const row = id("settings-row-" + key);
    if (key === "sharing.clients") await expect(id("sharing-no-access")).toBeVisible();
    const target = key === "settings.githubApp.name" ? row.or(id("settings-github-app")) : row;
    await expect(target).toBeVisible();
    await expect(target).toBeFocused();
    await expect(target).toBeInViewport();
  }
});

test("a setting found while its page loads keeps the focus once the answer replaces it", async ({ page }) => {
  const usage = await holdUsage(page);
  const input = await open(page, 1100);
  const row = page.getByTestId("settings-row-usage.trend");
  await input.fill("Usage trend");
  await page.getByTestId("settings-result-usage.trend").click();
  const read = await usage.next();
  await expect(row).toBeFocused();
  read.answer(0);
  await expect(row).toContainText("No usage recorded in this period.");
  await expect(row).toBeFocused();
});

test("adding a machine shows one account sign-in, a direct pairing action and the direction of access", async ({ page }) => {
  await open(page, 620);
  const id = (name: string) => page.getByTestId(name);
  await id("settings-nav-machines").click();
  await id("machines-add").click();
  await expect(id("add-machine")).toBeVisible();
  await expect(id("add-machine-way-ssh")).toHaveCount(0);
  await expect(id("add-machine-share")).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^Sign in/ })).toHaveCount(1);
  await expect(id("add-machine-sign-in")).toBeEnabled();
  await expect(await openLinkWay(page)).toBeFocused();
  await expect(id("add-machine-make-link")).toHaveCount(0);
  await closeAddMachine(page);
  await expect(id("env-remote-local")).not.toContainText("This Mac");
  await expect(id("sharing-no-access")).toContainText("open Settings › Machines in s1code on that computer");
});

test("a complete setting name does not match unrelated fragments from the section name and a keyword", async ({ page }) => {
  const input = await open(page, 375);
  await input.fill("Add machine");
  await expect(page.getByTestId("settings-result-machines.add")).toBeVisible();
  await expect(page.getByTestId("settings-result-settings.env.keepAwake")).toHaveCount(0);
  await input.fill("awake");
  await expect(page.getByTestId("settings-result-settings.env.keepAwake")).toBeVisible();
});

test("GitHub search focuses the signed-in account without reporting that the app is unsupported", async ({ page }) => {
  await page.routeWebSocket("**/s1-dev/socket?*", (socket) => {
    const server = socket.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      for (const provider of frame.result?.source_control_providers ?? []) {
        provider.app_sign_in = true;
        provider.auth = { status: "authenticated", account: "demo", host: "github.com", detail: "app-sign-in" };
      }
      socket.send(JSON.stringify(frame));
    });
  });
  const input = await open(page, 1100);
  await input.fill("GitHub");
  await page.getByTestId("settings-result-settings.git.github").click();
  const account = page.getByTestId("settings-github-app");
  await expect(account).toContainText("Signed in as demo");
  await expect(page.getByTestId("settings-page-git")).not.toContainText("not set up to sign in");
  await expect(account).toBeFocused();
  await expect(account).toBeInViewport();
});

for (const width of [620, 375]) {
  test("the focused machine setting stays visible when the access list arrives at " + width, async ({ page }) => {
    const release = Promise.withResolvers<void>();
    await page.routeWebSocket("**/s1-dev/socket?*", (socket) => {
      const server = socket.connectToServer();
      socket.onMessage(async (wire) => {
        const { op, id } = JSON.parse(String(wire));
        if (op !== "remote.access") return server.send(wire);
        await release.promise;
        const clients = Array.from({ length: 6 }, (_, index) => ({
          id: "client-" + index, name: "Reader " + index, paired_at: Date.now(), last_seen_at: Date.now(),
          current: false, connected: false, scopes: ["orchestration:read"],
        }));
        socket.send(JSON.stringify({ id, ok: true, result: { clients, links: [], scopes: ["access:read"] } }));
      });
    });
    const input = await open(page, width);
    await input.fill("Keep awake");
    await input.press("Enter");
    const row = page.getByTestId("settings-row-settings.env.keepAwake");
    try {
      await expect(row).toBeFocused();
      await expect(row).toBeInViewport({ ratio: 1 });
    } finally {
      release.resolve();
    }
    await expect(page.getByTestId("sharing-client-session:client-5")).toBeAttached();
    await expect(row).toBeInViewport({ ratio: 1 });
    await expect(row).toBeFocused();
  });
}

test("the usage note includes the cost basis when the sidebar leaves a compact column", async ({ page }) => {
  await open(page, 620);
  await page.getByTestId("settings-nav-usage").click();
  const note = page.getByTestId("usage-note");
  await expect(note).toBeInViewport();
  await expect(note).toContainText("Costs are estimates at API rates.");
});

for (const [locale, accountTitle, machineTitle] of [
  ["en", "Choose how to add this account", "Your own machines, from any network"],
  ["zh-CN", "选择添加账号的方式", "你自己的机器，任何网络都能连"],
]) {
  test("agent accounts and machine pairing use distinct instructions in " + locale, async ({ page }) => {
    await page.addInitScript((value) => localStorage.setItem("nsh:dev.s1code.app:locale", value), locale);
    await page.routeWebSocket("**/s1-dev/socket?*", (socket) => {
      socket.connectToServer().onMessage((wire) => {
        const frame = JSON.parse(String(wire));
        for (const agent of frame.result?.agents ?? frame.event?.agents ?? []) {
          if (agent.agent_id === "codex" && agent.health) agent.health.installed = true;
        }
        socket.send(JSON.stringify(frame));
      });
    });
    await open(page, 1100);
    const id = (name: string) => page.getByTestId(name);
    await id("settings-nav-agents").click();
    await id("provider-add").click();
    await id("provider-driver-codex").click();
    await expect(id("provider-account-form")).toContainText(accountTitle);
    await expect(id("provider-account-form")).not.toContainText(machineTitle);
    await id("settings-nav-machines").click();
    await id("machines-add").click();
    await expect(id("add-machine")).toContainText(machineTitle);
  });
}
