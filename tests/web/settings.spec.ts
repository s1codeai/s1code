import { expect, test, type Locator, type Page, type WebSocket, type WebSocketRoute } from "@playwright/test";
import { call } from "./daemon";
import { clickAndWaitForHistory } from "./scenarios";
import { holdUsage } from "./usage";

const appConnection = (page: Page) => page.waitForEvent("websocket", (socket) => socket.url().includes("/s1-dev/socket"));

test("narrow segments divide their hit areas at the gap midpoints", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 820 });
  await page.goto("/");
  await page.getByTestId("open-drawer").click();
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-appearance").click();
  const control = page.getByTestId("setting-chat-width");
  await expect(control.getByTestId("setting-chat-width-wide")).toBeVisible();
  const owners = await control.evaluate((element) => {
    const segments = Array.from(element.querySelectorAll("[data-testid^='setting-chat-width-']"));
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
    ["setting-chat-width-narrow", "setting-chat-width-default", true, true],
    ["setting-chat-width-default", "setting-chat-width-wide", true, true],
  ]);
});

test("agent rows highlight the whole row and every control keeps the arrow", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  const providers = page.getByTestId("settings-nav-agents");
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
  const trigger = page.getByTestId("setting-locale");
  await expect(trigger).not.toHaveCSS("cursor", "pointer");
  await trigger.click();
  const option = page.getByTestId("setting-locale-en");
  await expect(option).not.toHaveCSS("cursor", "pointer");
  await page.keyboard.press("Escape");
  await expect(option).toBeHidden();
});

test("a press scales buttons, leaves menu triggers still and stretches the switch thumb", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-agents").click();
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
  const toggle = page.getByTestId("provider-toggle-fake");
  await holdAndLeave(toggle, () => thumbOf(toggle), /^matrix\(1\.1, 0, 0, 1,/);
  await page.getByTestId("settings-nav-projects").click();
  const add = page.getByTestId("workspace-add");
  await holdAndLeave(add, () => transformOf(add), /^matrix\(0\.97, 0, 0, 0\.97/);
  await page.getByTestId("settings-nav-general").click();
  const trigger = page.getByTestId("setting-locale");
  await trigger.hover();
  await page.mouse.down();
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  await expect.poll(() => transformOf(trigger)).toBe("none");
  await page.mouse.up();
  await expect(page.getByTestId("setting-locale-en")).toBeVisible();
  await page.keyboard.press("Escape");
});

test("Project sparse checkout settings persist and can be cleared", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const snapshot = await call<{ projects: { project_id: string; name: string }[] }>(origin, "env.subscribe");
  const project = snapshot.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const id = (key: string) => page.getByTestId(key);
  const openSparse = async () => {
    await id("nav-settings").click();
    await id("settings-nav-projects").click();
    await id(`workspace-${project.project_id}`).click();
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
    await expect(menu).toContainText("Merge · 7 days");
    await id("sidebar-status").hover();
    await id("sidebar-status-draft").click();
    await expect(id("sidebar-status")).toContainText("6 of 7");
    await clickAndWaitForHistory(id("sidebar-filters-reset"));
    await expect(menu).toBeHidden();
    const reconnected = appConnection(page);
    await page.reload();
    await id("sidebar-options").click();
    await expect(id("sidebar-status")).toContainText("All");
    await expect(menu).toContainText("Merge · 7 days");
    await menu.hover();
    await expect(merge).toHaveAttribute("aria-checked", "true");
    await expect(week).toHaveAttribute("aria-checked", "true");
    await change(await reconnected, "sidebar-auto-merge", false, 7);
    await expect(menu).toContainText("7 days");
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

test("branch names keep a project's own rule across reloads", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const snapshot = await call<{ projects: { project_id: string; name: string }[] }>(origin, "env.subscribe");
  const project = snapshot.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const id = (key: string) => page.getByTestId(key);
  const openNaming = async () => {
    await id("nav-search").click();
    await id("search-command").getByRole("textbox").fill("branch names");
    await id("search-dialog").getByText("Branch names", { exact: true }).first().click();
    await expect(id("settings-page-worktrees")).toBeVisible();
  };
  const openProject = async () => {
    await id("settings-nav-projects").click();
    await id(`workspace-${project.project_id}`).click();
    await expect(id("settings-page-project")).toBeVisible();
  };
  const prefix = id("setting-branch-name-prefix").locator("input");
  const instructions = id("setting-branch-name-instructions").getByRole("textbox");
  const own = id("project-setting-branchNaming");
  const detail = "Use the issue ID.\nKeep its original case.";
  try {
    await page.goto("/");
    await openNaming();
    await expect(prefix).toHaveValue("s1code");
    await prefix.fill("Team/");
    await prefix.press("Enter");
    await expect(prefix).toHaveValue("Team/");
    await openProject();
    await expect(own).toHaveCount(0);
    await id("project-setting-add").click();
    await clickAndWaitForHistory(id("project-setting-add-branchNaming"));
    await expect(own).toContainText("Prefix");
    await own.click();
    await clickAndWaitForHistory(id("project-setting-branchNaming-custom"));
    await instructions.fill(detail);
    await instructions.press("Tab");
    await expect(instructions).toHaveValue(detail);

    await page.reload();
    await openNaming();
    await expect(prefix).toHaveValue("Team/");
    await openProject();
    await expect(own).toContainText("Custom");
    await expect(instructions).toHaveValue(detail);
    await id("project-setting-branchNaming-remove").click();
    await expect(own).toHaveCount(0);
  } finally {
    expect.soft((await call(origin, "settings.update", { branch_naming: { project_id: project.project_id, mode: null, instructions: null } })).ok).toBe(true);
    expect.soft((await call(origin, "settings.update", { branch_naming: { prefix: null } })).ok).toBe(true);
  }
});

test("global search opens the background fetch setting and saves changes", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  const openFetchSetting = async () => {
    await id("nav-search").click();
    await id("search-command").getByRole("textbox").fill("fetch in the background");
    await id("search-dialog").getByText("Fetch in the background", { exact: true }).click();
    await expect(id("settings-page-git")).toBeVisible();
  };
  const interval = id("setting-git-fetch-interval");
  const choose = async (seconds: number, label: string) => {
    await interval.click();
    await clickAndWaitForHistory(id(`setting-git-fetch-interval-${seconds}`));
    await expect(interval).toHaveText(label);
  };
  await page.goto("/");
  await openFetchSetting();
  await expect(interval).toHaveText("Every 30 seconds");
  await choose(0, "Off");
  await page.reload();
  await openFetchSetting();
  await expect(interval).toHaveText("Off");
  await choose(30, "Every 30 seconds");
});

test("a project overrides the Git defaults and gives them back across a reload", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const snapshot = await call<{ projects: { project_id: string; name: string }[] }>(origin, "env.subscribe");
  const project = snapshot.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const id = (key: string) => page.getByTestId(key);
  const method = id("setting-default-merge-method");
  const ownMethod = id("project-setting-mergeMethod");
  const ownCredits = id("project-setting-agentCredits");
  const connected = appConnection(page);
  const openProject = async () => {
    await id("settings-nav-projects").click();
    await id(`workspace-${project.project_id}`).click();
    await expect(id("settings-page-project")).toBeVisible();
  };
  const add = async (key: string) => {
    await id("project-setting-add").click();
    await clickAndWaitForHistory(id(`project-setting-add-${key}`));
  };
  try {
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-git").click();
    await expect(method).toHaveText("Last selected");
    await method.click();
    await clickAndWaitForHistory(id("setting-default-merge-method-squash"));
    await expect(method).toHaveText("Squash and merge");
    await id("setting-remove-agent-credits").click();
    await expect(id("setting-remove-agent-credits")).toBeChecked();
    await openProject();
    await add("mergeMethod");
    await expect(ownMethod).toHaveText("Squash and merge");
    await add("agentCredits");
    await expect(ownCredits).toHaveText("On");
    await ownMethod.click();
    await clickAndWaitForHistory(id("project-setting-mergeMethod-lastSelected"));
    await expect(ownMethod).toHaveText("Last selected");
    const saved = (await connected).waitForEvent("framereceived", ({ payload }) => {
      const { event } = JSON.parse(String(payload));
      return event?.type === "settings_changed"
        && event.settings.project_settings_overrides?.[project.project_id]?.remove_agent_credits_on_merge === false;
    });
    await ownCredits.click();
    await clickAndWaitForHistory(id("project-setting-agentCredits-off"));
    await expect(ownCredits).toHaveText("Off");
    await saved;
    await page.reload();
    await id("nav-settings").click();
    await openProject();
    await expect(ownMethod).toHaveText("Last selected");
    await expect(ownCredits).toHaveText("Off");
    await id("project-setting-mergeMethod-remove").click();
    await id("project-setting-agentCredits-remove").click();
    await expect(ownMethod).toHaveCount(0);
    await expect(ownCredits).toHaveCount(0);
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
    await expect(results.getByRole("option", { name: "Fetch in the background" })).toBeInViewport();
    await expect(results.getByRole("heading", { name: "Git commands" })).toBeInViewport();
    await expect(results.getByRole("option", { name: "Clone repository" })).toBeInViewport();
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("settings-page-git")).toBeVisible();
  } finally {
    for (const threadId of chats) {
      expect((await call(origin, "thread.delete", { thread_id: threadId })).ok).toBe(true);
    }
  }
});

test("Git accounts load through the Web connection", async ({ page }) => {
  const socketReady = page.waitForEvent("websocket", (socket) => socket.url().includes("/s1-dev/socket?"));
  await page.goto("/");
  const socket = await socketReady;
  const id = (key: string) => page.getByTestId(key);
  await id("nav-search").click();
  await id("search-command").getByRole("textbox").fill("source control");
  const discovery = socket.waitForEvent("framesent", {
    predicate: (frame) => frame.payload.toString().includes('"server.discoverSourceControl"'),
  });
  await id("search-dialog").getByText("Git", { exact: true }).click();
  await discovery;
  await expect(id("settings-source-control-github")).toBeVisible();
  await expect(id("github-app-sign-in")).toBeVisible();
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
  const appearance = id("settings-nav-appearance");
  const about = id("settings-nav-about");
  await general.focus();
  await general.press("ArrowDown");
  await expect(appearance).toBeFocused();
  await appearance.press("End");
  await expect(about).toBeFocused();
  await about.press("Home");
  await expect(general).toBeFocused();
  await appearance.press("ArrowUp");
  await expect(general).toBeFocused();
  const agents = id("settings-nav-agents");
  await agents.press("Enter");
  await expect(id("settings-page-agents")).toBeVisible();
  await id("settings-narrow-back").click();
  await expect(agents).toBeFocused();
});

test("a settings row takes focus only as a search target and gives it up on the next press", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-nav-chat").click();
  const row = id("settings-row-settings.start");
  await row.click({ position: { x: 40, y: 20 } });
  await expect(row).not.toBeFocused();
  await expect(row).not.toHaveAttribute("tabindex");

  await id("settings-search").getByRole("textbox").fill("continue chats");
  await id("settings-result-settings.continueAfterRestart").click();
  const target = id("settings-row-settings.continueAfterRestart");
  await expect(target).toBeFocused();
  await id("settings-page-chat").getByText("Chats", { exact: true }).last().click();
  await expect(target).not.toBeFocused();
  await target.click({ position: { x: 40, y: 20 } });
  await expect(target).not.toBeFocused();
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
  const result = id("search-dialog").getByText("Commit style", { exact: true });
  await expect(result).toHaveCount(1);
  await result.click();
  await expect(id("settings-page-git")).toBeVisible();
  const style = (mode: string) => id(`setting-commit-style-${mode}`);
  await expect(style("repoConventions")).toHaveAttribute("aria-selected", "true");
  await style("custom").click();
  const instructions = id("setting-commit-custom-instructions").getByRole("textbox");
  await instructions.fill("Keep the subject short.\nUse the imperative mood.");
  await instructions.press("Tab");
  await style("conventionalCommits").click();
  await expect(instructions).toBeHidden();

  const reconnecting = page.waitForRequest("**/s1-dev/ticket");
  if (!socket) throw new Error("Expected a client connection to the daemon");
  await socket.close();
  await reconnecting;
  await expect(style("conventionalCommits")).toHaveAttribute("aria-selected", "true");
  await expect(style("custom")).toBeEnabled();
  await style("custom").click();
  await expect(instructions).toHaveValue("Keep the subject short.\nUse the imperative mood.");
  await style("repoConventions").click();
  await expect(style("repoConventions")).toHaveAttribute("aria-selected", "true");
  await expect(instructions).toBeHidden();
});

test("half-typed commit instructions outlast a change from another client", async ({ page, baseURL }) => {
  const id = (key: string) => page.getByTestId(key);
  const update = async (params: object) => expect((await call(baseURL!, "settings.update", params)).ok).toBe(true);
  const reset = (mode: string) => update({ source_control_writing_style: { mode, custom_instructions: "" }, review_guides_enabled: false });
  await reset("custom");
  try {
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-git").click();
    const instructions = id("setting-commit-custom-instructions").getByRole("textbox");
    await instructions.fill("Half typed");
    await update({ review_guides_enabled: true });
    await expect(id("setting-review-guides")).toBeChecked();
    await expect(instructions).toHaveValue("Half typed");
    await expect(instructions).toBeFocused();
  } finally {
    await page.goto("about:blank");
    await reset("repo_conventions");
  }
});

test("follow-up settings travel across clients and agent search focuses the matching rows", async ({ page }) => {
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
    const theirs = (mode: string) => other.getByTestId(`setting-follow-up-${mode}`);
    await id("setting-follow-up-steer").click();
    await expect(theirs("steer")).toHaveAttribute("aria-selected", "true");
    await expect(id("setting-follow-up-failed")).toHaveCount(0);
    await other.route("**/s1-dev/ticket", async (route) => {
      await resume.promise;
      await route.continue();
    });
    const reconnecting = other.waitForRequest("**/s1-dev/ticket");
    if (!socket) throw new Error("Expected the second client to connect to the daemon");
    await socket.close();
    await reconnecting;
    await id("setting-follow-up-queue").click();
    await expect(id("setting-follow-up-queue")).toHaveAttribute("aria-selected", "true");
    await expect(theirs("steer")).toHaveAttribute("aria-selected", "true");
    resume.resolve();
    await expect(theirs("queue")).toHaveAttribute("aria-selected", "true");

    const search = id("settings-search").getByRole("textbox");
    for (const [text, key, opened] of [
      ["launch arguments", "settings.agent.launchArgs-fake", "agent-command-fake"],
      ["默认模型", "settings.model.default-fake", "provider-detail-fake"],
    ]) {
      await search.fill(text);
      await id(`settings-result-${key}`).click();
      const row = id(`settings-row-${key}`);
      await expect(row).toBeFocused();
      await expect(row).toBeInViewport();
      await expect(id(opened)).toBeVisible();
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

test("an agent update keeps the focused launch arguments row and the text being typed", async ({ page, baseURL }) => {
  const id = (key: string) => page.getByTestId(key);
  let updates = 0;
  await page.routeWebSocket(/\/s1-dev\/socket\?/, (route) => {
    route.connectToServer().onMessage((data) => {
      if (JSON.parse(String(data)).event?.agents) updates += 1;
      route.send(data);
    });
  });
  const updateAgents = async () => {
    const before = updates;
    expect((await call(baseURL ?? "", "agent.refresh", { setup: true })).ok).toBe(true);
    await expect.poll(() => updates).toBeGreaterThan(before);
    await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  };
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-search").getByRole("textbox").fill("launch arguments");
  await id("settings-result-settings.agent.launchArgs-fake").click();
  const row = id("settings-row-settings.agent.launchArgs-fake");
  await expect(row).toBeFocused();
  await updateAgents();
  await expect(row).toBeFocused();
  const field = row.getByRole("textbox");
  await field.click();
  await field.pressSequentially("--verb");
  await updateAgents();
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("--verb");
  await field.fill("");
});

test("a newly added agent is checked again after a reconnect", async ({ page }) => {
  let socket: WebSocketRoute | undefined;
  await page.routeWebSocket(/\/s1-dev\/socket\?/, (route) => {
    socket = route.connectToServer();
  });
  const id = (key: string) => page.getByTestId(key);
  const resume = Promise.withResolvers<void>();
  try {
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-agents").click();
    await id("provider-add").click();
    await id("provider-registry-custom").click();
    await id("provider-wizard-name").getByRole("textbox").fill("ACP Reconnect");
    await id("provider-wizard-binaryPath").getByRole("textbox").fill("/usr/bin/false");
    await id("provider-wizard-create").click();
    const account = id("provider-account");
    await expect(id("provider-detail-acp_reconnect")).toBeVisible();
    await expect(account).toContainText("Not found");

    await page.route("**/s1-dev/ticket", async (route) => {
      await resume.promise;
      await route.continue();
    });
    const reconnecting = page.waitForRequest("**/s1-dev/ticket");
    if (!socket) throw new Error("Expected a client connection to the daemon");
    await socket.close();
    await reconnecting;
    resume.resolve();
    await expect(account).toContainText("Not found");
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

test("an ACP Registry agent stays open when the connection returns", async ({ page }) => {
  let socket: WebSocketRoute | undefined;
  await page.routeWebSocket(/\/s1-dev\/socket\?/, (route) => {
    socket = route.connectToServer();
  });
  await page.goto("/");
  const id = (key: string) => page.getByTestId(key);
  await id("nav-settings").click();
  await id("settings-nav-agents").click();
  await id("provider-add").click();
  await id("provider-registry-search").locator("input").fill("cline");
  await id("provider-registry-agent-cline").click();
  await expect(id("provider-registry-confirmation")).toContainText("Install Cline?");
  await id("provider-registry-install").click();
  await expect(id("provider-detail-acp_cline")).toBeVisible();

  if (!socket) throw new Error("Expected the agent page to connect to the daemon");
  const reconnected = page.waitForResponse("**/s1-dev/ticket");
  await socket.close();
  await reconnected;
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
  await expect.poll(() => id("usage-summary").boundingBox()).toEqual(skeleton);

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
