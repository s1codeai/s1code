import { expect, test, type Locator, type Page, type WebSocket, type WebSocketRoute } from "@playwright/test";
import { call } from "./daemon";
import { clickAndWaitForHistory } from "./scenarios";
import { holdUsage } from "./usage";

const appConnection = (page: Page) => page.waitForEvent("websocket", (socket) => socket.url().includes("/s1-dev/socket"));

test("narrow theme segments divide their hit areas at the gap midpoints", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 820 });
  await page.goto("/");
  await page.getByTestId("open-drawer").click();
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-general").click();
  const control = page.getByTestId("setting-theme");
  await expect(control.getByTestId("theme-dark")).toBeVisible();
  const owners = await control.evaluate((element) => {
    const segments = Array.from(element.querySelectorAll("[data-testid^='theme-']"));
    const target = (x: number, y: number) => document.elementFromPoint(x, y)?.closest("[data-testid]")?.getAttribute("data-testid");
    return segments.slice(1).map((next, index) => {
      const previous = segments[index];
      const left = previous.getBoundingClientRect();
      const right = next.getBoundingClientRect();
      const midpoint = (left.right + right.left) / 2;
      const y = left.y + left.height / 2;
      const leftHitEnd = left.right - parseFloat(getComputedStyle(previous, "::before").right);
      const rightHitStart = right.left + parseFloat(getComputedStyle(next, "::before").left);
      return [target(left.right - 1, y), target(right.left + 1, y),
        Math.abs(leftHitEnd - midpoint) < 0.1, Math.abs(rightHitStart - midpoint) < 0.1];
    });
  });
  expect(owners).toEqual([
    ["theme-system", "theme-light", true, true],
    ["theme-light", "theme-dark", true, true],
  ]);
});

test("provider rows highlight the whole row and every control keeps the arrow", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  const providers = page.getByTestId("settings-nav-providers");
  await expect(providers).not.toHaveCSS("cursor", "pointer");
  await providers.click();
  const row = page.getByTestId("provider-row-fake");
  const toggle = page.getByTestId("provider-toggle-fake");
  await expect(toggle).toBeVisible();
  const [box, inner] = await Promise.all([row.boundingBox(), toggle.boundingBox()]);
  if (!box || !inner) throw new Error("missing provider row geometry");
  expect(inner.x).toBeGreaterThanOrEqual(box.x);
  expect(inner.x + inner.width).toBeLessThanOrEqual(box.x + box.width);
  expect(inner.y).toBeGreaterThanOrEqual(box.y);
  expect(inner.y + inner.height).toBeLessThanOrEqual(box.y + box.height);
  await toggle.hover();
  await expect(toggle).not.toHaveCSS("cursor", "pointer");
  await expect(row).not.toHaveCSS("cursor", "pointer");
  await expect(row).not.toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
  await page.getByTestId("settings-nav-general").click();
  const trigger = page.getByTestId("setting-navigation-entries");
  await expect(trigger).not.toHaveCSS("cursor", "pointer");
  await trigger.click();
  const review = page.getByTestId("setting-navigation-review");
  await expect(review).not.toHaveCSS("cursor", "pointer");
  await page.keyboard.press("Escape");
  await expect(review).toBeHidden();
});

test("a press scales buttons, leaves menu triggers still and stretches the switch thumb", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-providers").click();
  const transformOf = (target: Locator) => target.evaluate((node) => getComputedStyle(node).transform);
  const thumbOf = (target: Locator) => target.evaluate((node) =>
    Array.from(node.querySelectorAll("*"), (child) => getComputedStyle(child).transform).find((value) => value !== "none") ?? "none");
  const holdAndLeave = async (target: Locator, read: () => Promise<string>, expected: RegExp) => {
    const box = await target.boundingBox();
    if (!box) throw new Error("missing control geometry");
    await target.hover();
    await page.mouse.down();
    await expect.poll(read).toMatch(expected);
    await page.mouse.move(box.x - 60, box.y - 60);
    await page.mouse.up();
  };
  const add = page.getByTestId("provider-add");
  await holdAndLeave(add, () => transformOf(add), /^matrix\(0\.97, 0, 0, 0\.97/);
  const toggle = page.getByTestId("provider-toggle-fake");
  await holdAndLeave(toggle, () => thumbOf(toggle), /^matrix\(1\.1, 0, 0, 1,/);
  await page.getByTestId("settings-nav-general").click();
  const trigger = page.getByTestId("setting-navigation-entries");
  await trigger.hover();
  await page.mouse.down();
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  expect(await transformOf(trigger)).toBe("none");
  await page.mouse.up();
  await expect(page.getByTestId("setting-navigation-review")).toBeVisible();
  await page.keyboard.press("Escape");
});

test("a collapsed provider section retains its unsaved fields", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-providers").click();
  await page.getByTestId("provider-row-fake").click();
  const disclosure = page.getByTestId("provider-environment");
  await disclosure.click();
  await page.getByRole("button", { name: "Add variable", exact: true }).click();
  const draft = page.getByRole("textbox", { name: "Variable name" });
  await draft.fill("LOCAL_DRAFT");
  await disclosure.click();
  await expect(draft).toBeHidden();
  await expect(disclosure).toHaveAttribute("aria-expanded", "false");
  await disclosure.click();
  await expect(disclosure).toHaveAttribute("aria-expanded", "true");
  await expect(draft).toHaveValue("LOCAL_DRAFT");
});

test("Project sparse checkout settings persist and can be cleared", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const snapshot = await call<{ projects: { project_id: string; name: string }[] }>(origin, "env.subscribe");
  const project = snapshot.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const id = (key: string) => page.getByTestId(key);
  const openSparse = async () => {
    await id("nav-settings").click();
    await id("settings-nav-workspaces").click();
    await id(`workspace-${project.project_id}-more`).click();
    await id("workspace-menu-sparse-patterns").click();
  };
  const field = id("setting-worktree-sparse-patterns").getByRole("textbox");
  try {
    await page.goto("/");
    await openSparse();
    await expect(field).toHaveValue("");
    await field.fill("./.s1/sparse");
    await field.press("Enter");
    await expect(field).toHaveValue(".s1/sparse");
    const reconnect = appConnection(page);
    await page.reload();
    await openSparse();
    await expect(field).toHaveValue(".s1/sparse");
    const cleared = (await reconnect).waitForEvent("framereceived", ({ payload }) => {
      const { event } = JSON.parse(String(payload));
      return event?.type === "project_upserted" && event.project.project_id === project.project_id
        && event.project.worktree_sparse_patterns_path == null;
    });
    await field.fill("");
    await field.press("Enter");
    await expect(id(`settings-row-settings.workspace.sparsePatterns-local/${project.project_id}-reset`)).toHaveCount(0);
    await cleared;
    const updated = await call<{ projects: { project_id: string; worktree_sparse_patterns_path?: string }[] }>(origin, "env.subscribe");
    expect(updated.result?.projects.find(({ project_id }) => project_id === project.project_id)?.worktree_sparse_patterns_path).toBeUndefined();
  } finally {
    expect((await call(origin, "project.update", { project_id: project.project_id, worktree_sparse_patterns_path: null })).ok).toBe(true);
  }
});

test("sidebar Done rules persist independently of each other and of the view", async ({ page, baseURL }) => {
  const id = (key: string) => page.getByTestId(key);
  const menu = id("sidebar-auto-done");
  const merge = id("sidebar-auto-merge");
  const week = id("sidebar-auto-days-7");
  const never = id("sidebar-auto-never");
  const change = async (socket: WebSocket, key: string, onMerge: boolean, afterDays?: number) => {
    await Promise.all([
      socket.waitForEvent("framereceived", ({ payload }) => {
        const { event } = JSON.parse(String(payload));
        return event?.type === "settings_changed"
          && Boolean(event.settings.sidebar_auto_settle_on_merge) === onMerge
          && event.settings.sidebar_auto_settle_after_days === afterDays;
      }),
      id(key).click(),
    ]);
  };
  try {
    const connected = appConnection(page);
    await page.goto("/");
    await id("sidebar-options").click();
    await expect(menu).toContainText("Off");
    await menu.hover();
    await expect(never).toHaveAttribute("aria-checked", "true");
    await change(await connected, "sidebar-auto-merge", true);
    await expect(merge).toHaveAttribute("aria-checked", "true");
    await expect(never).toHaveAttribute("aria-checked", "true");
    await change(await connected, "sidebar-auto-days-7", true, 7);
    await expect(week).toHaveAttribute("aria-checked", "true");
    await expect(menu).toContainText("Merge or 7d");
    await id("sidebar-status").hover();
    await id("sidebar-status-draft").click();
    await expect(id("sidebar-status")).toContainText("6 of 7");
    await clickAndWaitForHistory(id("sidebar-filters-reset"));
    await expect(menu).toBeHidden();
    const reconnected = appConnection(page);
    await page.reload();
    await id("sidebar-options").click();
    await expect(id("sidebar-status")).toContainText("All");
    await expect(menu).toContainText("Merge or 7d");
    await menu.hover();
    await expect(merge).toHaveAttribute("aria-checked", "true");
    await expect(week).toHaveAttribute("aria-checked", "true");
    await change(await reconnected, "sidebar-auto-merge", false, 7);
    await expect(menu).toContainText("After 7 days");
    await change(await reconnected, "sidebar-auto-never", false);
    await expect(menu).toContainText("Off");
  } finally {
    expect((await call(baseURL!, "settings.update", { sidebar_auto_settle_on_merge: false, sidebar_auto_settle_after_days: null })).ok).toBe(true);
  }
});

test("Worktree submodule mode is searchable and persists across reloads", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const id = (key: string) => page.getByTestId(key);
  const openSetting = async () => {
    await id("nav-search").click();
    await id("search-command").getByRole("textbox").fill("Submodules");
    await id("search-dialog").getByText("Submodules", { exact: true }).click();
  };
  const setting = id("setting-worktree-submodules");
  const choose = async (socket: WebSocket, mode: "topLevel" | "none") => {
    await setting.click();
    const value = mode === "topLevel" ? "top-level" : "none";
    await Promise.all([
      socket.waitForEvent("framereceived", ({ payload }) => {
        const { event } = JSON.parse(String(payload));
        return event?.type === "settings_changed" && event.settings.worktree_submodules === value;
      }),
      clickAndWaitForHistory(id(`setting-worktree-submodules-${mode}`)),
    ]);
  };
  try {
    const connected = appConnection(page);
    await page.goto("/");
    await openSetting();
    await expect(setting).toContainText("Recursive");
    await choose(await connected, "topLevel");
    await expect(setting).toContainText("Top level only");
    const reconnected = appConnection(page);
    await page.reload();
    await openSetting();
    await expect(setting).toContainText("Top level only");
    await choose(await reconnected, "none");
    await expect(setting).toContainText("Skip");
  } finally {
    expect((await call(origin, "settings.update", { worktree_submodules: "recursive" })).ok).toBe(true);
  }
});

test("Worktree branch naming preserves each project override across reloads", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const snapshot = await call<{ projects: { project_id: string; name: string }[] }>(origin, "env.subscribe");
  const workspace = snapshot.result?.projects.find(({ name }) => name === "repo");
  if (!workspace) throw new Error("missing workspace");
  const id = (key: string) => page.getByTestId(key);
  const openNaming = async () => {
    await id("nav-search").click();
    await id("search-command").getByRole("textbox").fill("Worktree branch naming");
    await id("search-dialog").getByText("Worktree branch naming", { exact: true }).click();
  };
  const chooseWorkspace = async () => {
    await id("setting-branch-naming-scope").click();
    await id(`setting-branch-naming-scope-${workspace.project_id}`).click();
  };
  const mode = id("setting-branch-naming-mode");
  const prefix = id("setting-branch-name-prefix").locator("input");
  const instructions = id("setting-branch-name-instructions").getByRole("textbox");
  const detail = "Use the issue ID.\nKeep its original case.";
  try {
    await page.goto("/");
    await openNaming();
    await expect(prefix).toHaveValue("s1code");
    await prefix.fill("Team/");
    await prefix.press("Enter");
    await expect(prefix).toHaveValue("Team/");
    await chooseWorkspace();
    await expect(mode).toContainText("Default · Static prefix");
    await mode.click();
    await id("setting-branch-naming-mode-custom").click();
    await instructions.fill(detail);
    await instructions.press("Tab");
    await expect(instructions).toHaveValue(detail);

    await page.reload();
    await openNaming();
    await expect(prefix).toHaveValue("Team/");
    await chooseWorkspace();
    await expect(mode).toContainText("Custom instructions");
    await expect(instructions).toHaveValue(detail);
    await mode.click();
    await id("setting-branch-naming-mode-default").click();
    await expect(prefix).toHaveValue("Team/");
  } finally {
    await call(origin, "settings.update", { branch_naming: { project_id: workspace.project_id, mode: null, instructions: null } });
    await call(origin, "settings.update", { branch_naming: { prefix: null } });
  }
});

test("global search opens the Git fetch interval setting and saves changes", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  const openFetchSetting = async () => {
    await id("nav-search").click();
    await id("search-command").getByRole("textbox").fill("Git fetch interval");
    await id("search-dialog").getByText("Git fetch interval", { exact: true }).click();
    await expect(id("settings-page-source-control")).toBeVisible();
  };
  await page.goto("/");
  await openFetchSetting();
  const input = id("setting-git-fetch-interval").locator("input");
  await expect(input).toHaveValue("30");
  await input.fill("0");
  await input.press("Enter");
  await expect(id("git-fetch-off")).toBeVisible();
  await page.reload();
  await openFetchSetting();
  await expect(input).toHaveValue("0");
  await input.fill("30");
  await input.press("Enter");
  await expect(id("git-fetch-off")).toBeHidden();
});

test("repository defaults override and inherit across a reload", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const snapshot = await call<{ projects: { project_id: string; name: string }[] }>(origin, "env.subscribe");
  const project = snapshot.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const id = (key: string) => page.getByTestId(key);
  const select = (key: string) => id(key).filter({ visible: true }).last();
  const method = select("setting-default-merge-method");
  const scope = select("setting-repository-scope");
  const credits = select("setting-project-remove-agent-credits");
  const connected = appConnection(page);
  const openSettings = async () => {
    await id("nav-settings").click();
    await id("settings-nav-source-control").click();
    await expect(method).toBeVisible();
  };
  try {
    await page.goto("/");
    await openSettings();
    await expect(method).toContainText("Last selected");
    await method.click();
    await id("setting-default-merge-method-squash").click();
    await expect(method).toContainText("Squash and merge");
    await id("setting-remove-agent-credits").click();
    await scope.click();
    await id(`setting-repository-scope-${project.project_id}`).click();
    await expect(method).toContainText("Default · Squash and merge");
    await expect(credits).toContainText("Default · On");
    await method.click();
    await id("setting-default-merge-method-lastSelected").click();
    await expect(method).toHaveText("Last selected");
    await credits.click();
    const saved = (await connected).waitForEvent("framereceived", ({ payload }) => {
      const { event } = JSON.parse(String(payload));
      return event?.type === "settings_changed"
        && event.settings.project_settings_overrides?.[project.project_id]?.remove_agent_credits_on_merge === false;
    });
    await clickAndWaitForHistory(id("setting-project-remove-agent-credits-off"));
    await expect(credits).toHaveText("Off");
    await saved;
    await page.reload();
    await openSettings();
    await scope.click();
    await id(`setting-repository-scope-${project.project_id}`).click();
    await expect(method).toHaveText("Last selected");
    await expect(credits).toHaveText("Off");
    await method.click();
    await id("setting-default-merge-method-inherit").click();
    await credits.click();
    await id("setting-project-remove-agent-credits-inherit").click();
    await expect(method).toContainText("Default · Squash and merge");
    await expect(credits).toContainText("Default · On");
  } finally {
    for (const projectId of [undefined, project.project_id]) {
      expect((await call(origin, "settings.update", {
        repository_defaults: { project_id: projectId, default_merge_method: null, remove_agent_credits_on_merge: null },
      })).ok).toBe(true);
    }
  }
});

test("Git results stay in view when a pasted query matches many chats", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const snapshot = await call<{ projects: { project_id: string; name: string }[] }>(origin, "env.subscribe");
  const project = snapshot.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const chats: string[] = [];
  try {
    for (let index = 1; index <= 16; index++) {
      const created = await call<{ thread_id: string }>(origin, "thread.create", {
        project_id: project.project_id, agent_id: "fake", title: `git github branch commit collision ${index}`,
      });
      if (!created.result) throw new Error("could not seed a search collision");
      chats.push(created.result.thread_id);
    }
    await page.goto("/");
    await expect(page.getByTestId("sidebar").getByRole("button", { name: "git github branch commit collision 16" })).toBeVisible();
    await page.getByTestId("nav-search").click();
    await page.getByTestId("search-command").getByRole("textbox").fill("git");
    const results = page.getByTestId("search-dialog");
    await expect(results.getByRole("heading", { name: "Git settings" })).toBeInViewport();
    await expect(results.getByRole("option", { name: "Git fetch interval" })).toBeInViewport();
    await expect(results.getByRole("heading", { name: "Git commands" })).toBeInViewport();
    await expect(results.getByRole("option", { name: "Clone repository" })).toBeInViewport();
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("settings-page-source-control")).toBeVisible();
  } finally {
    for (const threadId of chats) {
      expect((await call(origin, "thread.delete", { thread_id: threadId })).ok).toBe(true);
    }
  }
});

test("source control loads and rescans through the Web connection", async ({ page }) => {
  const socketReady = page.waitForEvent("websocket", (socket) => socket.url().includes("/s1-dev/socket?"));
  await page.goto("/");
  const socket = await socketReady;
  const discoveryRequest = () => socket.waitForEvent("framesent", {
    predicate: (frame) => frame.payload.toString().includes('"server.discoverSourceControl"'),
  });
  const id = (key: string) => page.getByTestId(key);
  await id("nav-search").click();
  await id("search-command").getByRole("textbox").fill("Source control");
  const first = discoveryRequest();
  await id("search-dialog").getByText("Source control", { exact: true }).click();
  await first;
  await expect(id("settings-source-control-git")).toBeVisible();
  await expect(id("settings-source-control-github")).toBeVisible();
  await id("settings-source-control-github").click();
  await expect(id("github-app-sign-in")).toBeVisible();
  const rescan = discoveryRequest();
  await id("settings-source-control-scan").click();
  await rescan;
  await expect(id("settings-source-control-scan")).toBeEnabled();
});

test("compact settings keep the search focused and return to the originating result or section", async ({ page }) => {
  await page.setViewportSize({ width: 440, height: 600 });
  await page.goto("/");
  const id = (key: string) => page.getByTestId(key);
  await id("open-drawer").click();
  await id("nav-settings").click();

  const search = id("settings-search").getByRole("textbox");
  await search.press("t");
  await expect(search).toBeFocused();
  await search.pressSequentially("erminal");
  const terminal = id("settings-result-settings.key.toggleTerminal");
  await terminal.press("Enter");
  const row = id("settings-row-settings.key.toggleTerminal");
  await expect(row).toBeFocused();
  await expect(row).toBeInViewport();
  await id("settings-narrow-back").click();
  await expect(terminal).toBeFocused();

  await search.fill("侧聊");
  await id("settings-result-settings.key.newSideChat").click();
  await expect(id("settings-row-settings.key.newSideChat")).toBeFocused();
  await id("settings-narrow-back").click();
  await search.fill("");

  const general = id("settings-nav-general");
  const shortcuts = id("settings-nav-shortcuts");
  const about = id("settings-nav-about");
  await general.focus();
  await general.press("ArrowDown");
  await expect(shortcuts).toBeFocused();
  await shortcuts.press("End");
  await expect(about).toBeFocused();
  await about.press("Home");
  await expect(general).toBeFocused();
  await shortcuts.press("ArrowUp");
  await expect(general).toBeFocused();
  const providers = id("settings-nav-providers");
  await providers.press("Enter");
  await expect(id("settings-page-providers")).toBeVisible();
  await id("settings-narrow-back").click();
  await expect(providers).toBeFocused();
});

test("commit writing is reachable from the palette and preserves custom instructions across reconnect", async ({ page }) => {
  let socket: WebSocketRoute | undefined;
  await page.routeWebSocket(/\/s1-dev\/socket\?/, (route) => {
    socket = route.connectToServer();
  });
  const id = (key: string) => page.getByTestId(key);
  await page.goto("/");
  await id("nav-search").click();
  const search = id("search-command").getByRole("textbox");
  await search.fill("commit writing");
  const sourceControl = id("search-dialog").getByText("Commit, pull request, and branch writing", { exact: true });
  await expect(sourceControl).toHaveCount(1);
  await sourceControl.click();
  await expect(id("settings-source-control-git")).toBeVisible();
  const style = id("setting-commit-style").filter({ visible: true }).last();
  await expect(style).toContainText("Repository conventions");
  await style.click();
  await id("setting-commit-style-custom").click();
  const instructions = id("setting-commit-custom-instructions").getByRole("textbox");
  await instructions.fill("Keep the subject short.\nUse the imperative mood.");
  await instructions.press("Tab");
  await style.click();
  await id("setting-commit-style-conventionalCommits").click();
  await expect(instructions).toBeHidden();

  const reconnecting = page.waitForRequest("**/s1-dev/ticket");
  if (!socket) throw new Error("Expected a client connection to the daemon");
  await socket.close();
  await reconnecting;
  await expect(style).toContainText("Conventional Commits");
  await expect(style).toBeEnabled();
  await style.click();
  await id("setting-commit-style-custom").click();
  await expect(instructions).toHaveValue("Keep the subject short.\nUse the imperative mood.");
  await id("settings-row-settings.commit.style-reset").click();
  await expect(style).toContainText("Repository conventions");
});

test("follow-up settings reset across clients and provider search focuses the matching rows", async ({ page }) => {
  const other = await page.context().newPage();
  let socket: WebSocketRoute | undefined;
  await other.routeWebSocket(/\/s1-dev\/socket\?/, (route) => {
    socket = route.connectToServer();
  });
  const resume = Promise.withResolvers<void>();
  try {
    await Promise.all([page.goto("/"), other.goto("/")]);
    for (const client of [page, other]) {
      await client.getByTestId("nav-settings").click();
      await client.getByTestId("settings-nav-chat").click();
    }
    const id = (key: string) => page.getByTestId(key);
    const otherFollowUp = other.getByTestId("setting-follow-up").filter({ visible: true }).last();
    await id("setting-follow-up").filter({ visible: true }).last().click();
    await id("setting-follow-up-steer").click();
    await expect(otherFollowUp).toContainText("Steer");
    await expect(id("setting-follow-up-failed")).toHaveCount(0);
    await other.route("**/s1-dev/ticket", async (route) => {
      await resume.promise;
      await route.continue();
    });
    const reconnecting = other.waitForRequest("**/s1-dev/ticket");
    if (!socket) throw new Error("Expected the second client to connect to the daemon");
    await socket.close();
    await reconnecting;
    const resetLabel = "Reset Messages while working to default";
    const reset = page.getByRole("button", { name: resetLabel, exact: true });
    await reset.hover();
    await expect(page.getByText(resetLabel, { exact: true })).toBeVisible();
    await reset.press("Enter");
    await expect(id("settings-row-settings.followUp")).toBeFocused();
    await expect(id("settings-row-settings.followUp-reset")).toBeHidden();
    await expect(otherFollowUp).toContainText("Steer");
    resume.resolve();
    await expect(otherFollowUp).toContainText("Queue");

    const search = id("settings-search").getByRole("textbox");
    for (const [text, key] of [["launch arguments", "settings.agent.launchArgs-fake"], ["默认模型", "settings.model.default-fake"]]) {
      await search.fill(text);
      await id(`settings-result-${key}`).click();
      const row = id(`settings-row-${key}`);
      await expect(row).toBeFocused();
      await expect(row).toBeInViewport();
      await expect(id("provider-detail-fake")).toBeVisible();
    }
    await search.fill("check interval");
    await id("settings-result-settings.healthInterval").click();
    await expect(id("settings-row-settings.healthInterval")).toBeFocused();
    await expect(id("settings-row-settings.healthInterval")).toContainText("Check interval");
  } finally {
    resume.resolve();
    await other.close();
  }
});

test("a newly added provider checklist resumes from health after reconnect", async ({ page }) => {
  let socket: WebSocketRoute | undefined;
  await page.routeWebSocket(/\/s1-dev\/socket\?/, (route) => {
    socket = route.connectToServer();
  });
  const id = (key: string) => page.getByTestId(key);
  const resume = Promise.withResolvers<void>();
  try {
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-providers").click();
    await id("provider-add").click();
    await id("provider-registry-custom").click();
    await id("provider-wizard-name").getByRole("textbox").fill("ACP Reconnect");
    await id("provider-wizard-binaryPath").getByRole("textbox").fill("/usr/bin/false");
    await id("provider-wizard-create").click();
    const checklist = id("provider-setup-check");
    await expect(checklist).toContainText("Not found");

    await page.route("**/s1-dev/ticket", async (route) => {
      await resume.promise;
      await route.continue();
    });
    const reconnecting = page.waitForRequest("**/s1-dev/ticket");
    if (!socket) throw new Error("Expected a client connection to the daemon");
    await socket.close();
    await reconnecting;
    await expect(checklist).toContainText("Checking install and sign-in…");
    resume.resolve();
    await expect(checklist).toContainText("Not found");
    await id("provider-wizard-finish").click();
    await expect(id("provider-detail-acp_reconnect")).toBeVisible();
    await id("settings-back").click();
    await page.keyboard.press("ControlOrMeta+k");
    const search = id("search-command").getByRole("textbox");
    await search.fill("acp_reconnect");
    await search.press("Enter");
    await expect(id("provider-detail-acp_reconnect")).toBeVisible();
  } finally {
    resume.resolve();
  }
});

test("an ACP Registry provider stays selected when the connection returns", async ({ page }) => {
  let socket: WebSocketRoute | undefined;
  await page.routeWebSocket(/\/s1-dev\/socket\?/, (route) => {
    socket = route.connectToServer();
  });
  await page.goto("/");
  const id = (key: string) => page.getByTestId(key);
  await id("nav-settings").click();
  await id("settings-nav-providers").click();
  await id("provider-add").click();
  await id("provider-registry-search").locator("input").fill("cline");
  await id("provider-registry-agent-cline").click();
  await expect(id("provider-registry-confirmation")).toContainText("Install Cline?");
  await id("provider-registry-install").click();
  await expect(id("provider-wizard-name").locator("input")).toHaveValue("Cline");
  await id("provider-wizard-create").click();
  await expect(id("provider-setup-check")).toContainText("Found");

  if (!socket) throw new Error("Expected the provider wizard to connect to the daemon");
  const reconnected = page.waitForResponse("**/s1-dev/ticket");
  await socket.close();
  await reconnected;
  await expect(id("provider-setup-check")).toContainText("Found");
  await id("provider-wizard-finish").click();
  await expect(id("provider-detail-acp_cline")).toBeVisible();

  const search = id("settings-search").getByRole("textbox");
  await search.fill("launch arguments");
  await id("settings-result-settings.agent.launchArgs-acp_cline").click();
  await expect(id("settings-row-settings.agent.launchArgs-acp_cline")).toBeFocused();
});

test("the document language follows the chosen language at startup and when it changes", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("nsh:dev.s1code.app:locale", "zh-CN"));
  await page.goto("/");
  await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("setting-locale").click();
  await page.getByTestId("setting-locale-en").click();
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
  await page.getByTestId("setting-locale").click();
  await page.getByTestId("setting-locale-zh-CN").click();
  await expect(page.locator("html")).toHaveAttribute("lang", "zh-CN");
});

test("usage switches metrics, refreshes limits and keeps the selected period", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-nav-usage").click();
  await expect(id("usage-tab-summary")).toHaveAttribute("aria-selected", "true");
  await expect(id("usage-summary-limits")).toBeVisible();
  await expect(id("usage-period")).toBeHidden();
  const overview = id("usage-summary");
  await expect(overview.getByTestId("usage-total")).toBeVisible({ timeout: 25_000 });
  await expect(overview.getByTestId("usage-calendar")).toBeVisible();
  await expect(overview.getByTestId("usage-summary-limits")).toHaveCount(0);
  const heatmap = await id("usage-calendar").boundingBox();
  const limits = await id("usage-summary-limits").boundingBox();
  if (!heatmap || !limits) throw new Error("Missing usage section bounds");
  expect(heatmap.y + heatmap.height).toBeLessThanOrEqual(limits.y);
  for (const metric of ["requests", "cost", "tokens"]) {
    await id(`usage-heat-${metric}`).click();
    await expect(id(`usage-heat-${metric}`)).toHaveAttribute("aria-selected", "true");
    await expect(id("usage-calendar-grid")).toBeVisible();
  }
  await id("usage-view-limits").click();
  await expect(id("usage-limits")).toBeVisible();
  await id("usage-tab-tokens").click();
  await expect(id("usage-tab-tokens")).toHaveAttribute("aria-selected", "true");
  await id("usage-period-30").click();
  await expect(id("usage-period-30")).toHaveAttribute("aria-selected", "true");
  await id("usage-tab-limits").click();
  await expect(id("usage-limits")).toBeVisible();
  await expect(id("usage-period")).toBeHidden();
  await id("usage-refresh").click();
  await expect(id("usage-refresh")).toBeEnabled();
  await id("usage-tab-cost").click();
  await expect(id("usage-total-cost")).toBeVisible({ timeout: 25_000 });
  await expect(id("usage-prices")).toBeVisible();
  await expect(id("usage-period-30")).toHaveAttribute("aria-selected", "true");
  await id("usage-tab-tokens").click();
  await expect(id("usage-total-tokens")).toBeVisible();
  await expect(id("usage-prices")).toBeHidden();
  await expect(id("usage-limits")).toBeHidden();
  await id("usage-tab-limits").click();
  await expect(id("usage-limits")).toBeVisible();
  await id("settings-nav-general").click();
  await expect(id("setting-locale")).toBeVisible();
  await id("settings-nav-usage").click();
  await expect(id("usage-tab-limits")).toHaveAttribute("aria-selected", "true");
});

test("usage fills its skeleton in place and keeps its figures while it reads again", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  const usage = await holdUsage(page);
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-nav-usage").click();
  const first = await usage.next();
  await expect(id("usage-loading")).toBeVisible();
  const skeleton = await id("usage-summary").boundingBox();
  first.answer(12);
  await expect(id("usage-summary-today")).toContainText("12M");
  await expect(id("usage-loading")).toHaveCount(0);
  expect(await id("usage-summary").boundingBox()).toEqual(skeleton);

  await id("usage-refresh").click();
  const refresh = await usage.next();
  await expect(id("usage-summary-today")).toContainText("12M");
  refresh.answer(14);
  await expect(id("usage-summary-today")).toContainText("14M");

  await id("usage-tab-cost").click();
  await expect(id("usage-total-cost")).toHaveText("$14.00");
  await id("usage-period-30").click();
  const month = await usage.next();
  await expect(id("usage-total-cost")).toHaveText("$14.00");
  month.answer(90);
  await expect(id("usage-total-cost")).toHaveText("$90.00");
  await id("usage-period-7").click();
  const week = await usage.next();
  await expect(id("usage-total-cost")).toHaveText("$14.00");
  week.answer(15);
  await expect(id("usage-total-cost")).toHaveText("$15.00");
  expect(usage.reads()).toBe(4);
});

test("switching usage tabs puts every card in its place in one frame", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  const id = (key: string) => page.getByTestId(key);
  const usage = await holdUsage(page);
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-nav-usage").click();
  (await usage.next()).answer(12);
  await id("usage-tab-cost").click();
  await expect(id("usage-total-cost")).toHaveText("$12.00");
  for (const tab of ["tokens", "cost"]) {
    const places = page.evaluate((shown) => new Promise<string[]>((resolve) => {
      const find = (key: string) => document.querySelector(`[data-testid="${key}"]`);
      const frames: string[] = [];
      const read = () => {
        if (find(shown)) frames.push(["usage-tokens", "usage-trend", "usage-breakdown"].map((card) => {
          const box = find(card)!.getBoundingClientRect();
          return `${Math.round(box.top)}+${Math.round(box.height)}`;
        }).join(" "));
        if (frames.length === 30) resolve([...new Set(frames)]);
        else requestAnimationFrame(read);
      };
      read();
    }), `usage-total-${tab}`);
    await id(`usage-tab-${tab}`).click();
    expect(await places).toHaveLength(1);
  }
});

test("the usage trend draws the same bars after its breakdown changes and returns", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  const usage = await holdUsage(page);
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-nav-usage").click();
  (await usage.next()).answer(12);
  await id("usage-tab-tokens").click();
  await expect(id("usage-total-tokens")).toHaveText("12M");
  const chart = id("usage-days");
  const drawn = async (expected: Buffer) => (await chart.screenshot()).equals(expected);
  let agents = await chart.screenshot();
  await expect.poll(async () => {
    const before = agents;
    agents = await chart.screenshot();
    return agents.equals(before);
  }).toBe(true);
  await id("usage-trend-breakdown-model").click();
  await expect.poll(() => drawn(agents)).toBe(false);
  await id("usage-trend-breakdown-agent").click();
  await expect.poll(() => drawn(agents)).toBe(true);
});
