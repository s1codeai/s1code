import { mkdtemp, rmdir, unlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { activeCheckout, activeThread, git, openSeededThread } from "./checkout";
import { call } from "./daemon";
import { chooseScenario } from "./scenarios";

test("Refresh in the Diff panel picks up a commit made outside the app", async ({ page, baseURL }) => {
  await page.goto("/");
  const root = await activeCheckout(page, baseURL ?? "");
  git(root, "push", "--quiet", "--set-upstream", "origin", "HEAD");
  await page.reload();

  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-changes").click();
  await expect(page.getByTestId("diff-panel")).toBeVisible();
  await page.getByTestId("changes-git-action-menu").click();
  await expect(page.getByTestId("changes-git-action-push-only")).toBeDisabled();
  await expect(page.getByTestId("changes-git-action-create-pr")).toBeDisabled();
  await page.keyboard.press("Escape");

  git(root, "commit", "--quiet", "--allow-empty", "-m", "Commit made outside s1code");
  await page.getByTestId("diff-refresh").click();
  await page.getByTestId("changes-git-action-menu").click();
  await expect(page.getByTestId("changes-git-action-push-only")).toBeEnabled();
  await page.keyboard.press("Escape");
  git(root, "push", "--quiet", "origin", "HEAD");
});

test("changing diff scope keeps the previous patch through a failed refresh", async ({ page, baseURL }) => {
  const failure = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let hold = true;
    const pending: string[] = [];
    route.onMessage((data) => {
      const request = JSON.parse(String(data));
      if (hold && request.op === "git.diff" && request.params.scope === "uncommitted") {
        pending.push(request.id);
        failure.resolve(() => {
          hold = false;
          for (const id of pending) route.send(JSON.stringify({ id, ok: false, error: { code: "internal" } }));
        });
      } else {
        server.send(data);
      }
    });
  });
  await page.goto("/");
  const root = await activeCheckout(page, baseURL ?? "");
  const fixture = await mkdtemp(join(root, "s1-diff-scope-"));
  const path = join(fixture, "change.txt");
  await writeFile(path, "A new line for the scope regression.\n", { flag: "wx" });
  const id = (name: string) => page.getByTestId(name);
  try {
    await id("toggle-workbench").click();
    await id("launch-changes").click();
    await expect(id("workbench-diff")).toBeVisible();
    await id("diff-scope-trigger").click();
    await id("diff-scope-uncommitted").click();
    const fail = await failure.promise;
    await expect(id("workbench-diff")).toBeVisible();
    await expect(id("diff-loading")).toHaveCount(0);
    fail();
    await expect(id("diff-refresh")).toHaveAccessibleDescription("Couldn’t refresh");
    await expect(id("workbench-diff")).toBeVisible();
    await id("diff-refresh").click();
    await expect(id("diff-refresh")).toHaveAccessibleDescription("");
    await expect(id("workbench-diff")).toBeVisible();
  } finally {
    await unlink(path);
    await rmdir(fixture);
  }
});

test("diff options default to an expanded small diff and gate split on pane width", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const id = (name: string) => page.getByTestId(name);
  const apply = async (diff: object) => expect((await call(origin, "settings.update", { diff })).ok).toBe(true);
  await page.goto("/");
  const root = await activeCheckout(page, origin);
  const fixture = await mkdtemp(join(root, "s1-diff-options-"));
  const path = join(fixture, "option.txt");
  await writeFile(path, "Diff options fixture\n", { flag: "wx" });
  const line = id("workbench-diff").getByText("Diff options fixture", { exact: true });
  try {
    await apply({ layout: "stacked", files_collapsed: true });
    await id("nav-settings").click();
    await id("settings-search").getByRole("textbox").fill("files");
    await id("settings-result-settings.diffs.files").click();
    await expect(id("setting-diff-file-state-automatic")).toHaveAttribute("aria-selected", "true");
    await id("settings-back").click();
    await id("toggle-workbench").click();
    await id("launch-changes").click();
    await expect(line).toBeVisible();
    const header = id(`diff-file-${path.slice(root.length + 1)}`);
    await expect.poll(async () => (await header.boundingBox())?.height).toBe(28);
    await id("diff-options-trigger").click();
    await expect(id("diff-layout-split")).toBeDisabled();
    await expect(id("diff-layout-split")).toHaveAccessibleName("Split needs 720 px");
    await page.keyboard.press("Escape");
    await apply({ layout: "split", files_collapsed: false });
    await expect(line).toBeVisible();
    await id("diff-options-trigger").click();
    await expect(id("diff-layout-stacked")).toHaveAttribute("aria-checked", "true");
    await page.keyboard.press("Escape");
    const codeWidth = (await id("workbench-diff").boundingBox())?.width;
    await id("diff-tree-toggle").click();
    await expect(id("diff-tree-overlay")).toBeVisible();
    await expect.poll(async () => (await id("workbench-diff").boundingBox())?.width).toBe(codeWidth);
    await id("maximize-workbench").click();
    await expect(id("diff-tree-overlay")).toHaveCount(0);
    await expect(id("diff-tree")).toBeVisible();
    await id("diff-options-trigger").click();
    await expect(id("diff-layout-split")).toHaveAttribute("aria-checked", "true");
    await id("diff-layout-stacked").click();
    await expect(id("diff-layout-stacked")).toHaveAttribute("aria-checked", "true");
    const saved = () => page.evaluate(() => JSON.parse(localStorage.getItem("nsh:dev.s1code.app:prefs") ?? "{}").diff);
    await expect.poll(saved).toMatchObject({ layout: "stacked", filesCollapsed: false });
  } finally {
    await apply({ layout: "stacked", files_collapsed: true });
    await unlink(path);
    await rmdir(fixture);
  }
});

test("Pull reports refusal and success on the action button at a fixed width", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  let refuse = true;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op !== "git.pull" || !refuse) return server.send(data);
      refuse = false;
      route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } }));
    });
  });
  await page.goto("/");
  const root = await activeCheckout(page, origin);
  git(root, "add", "--", ".");
  git(root, "commit", "--quiet", "--allow-empty", "-m", "Commit the seeded fixture");
  git(root, "push", "--quiet", "--set-upstream", "origin", "main");
  const advanced = git(root, "commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "Remote change");
  git(root, "push", "--quiet", "origin", `${advanced}:refs/heads/main`);
  await page.reload();
  await page.getByTestId("details-changes").click();
  await page.getByTestId("toggle-workbench").click();
  const primary = page.getByTestId("changes-git-action-primary");
  await expect(primary).toHaveAccessibleName("Pull");
  const width = (await primary.boundingBox())?.width;
  await primary.click();
  await expect(primary).toHaveAccessibleDescription("This machine is busy. Try again in a moment.");
  await expect.poll(async () => (await primary.boundingBox())?.width).toBe(width);
  await primary.click();
  await expect(primary).toHaveAccessibleName("Pulled");
  await expect(page.getByTestId("changes-git-refused")).toHaveCount(0);
  await expect(page.getByTestId("changes-git-result")).toHaveCount(0);
  await expect.poll(async () => (await primary.boundingBox())?.width).toBe(width);

  const settings = await call(origin, "settings.update", { automatic_git_fetch_interval: 0 });
  expect(settings.ok).toBe(true);
  try {
    const stale = git(root, "commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "Stale remote-tracking commit");
    git(root, "update-ref", "refs/remotes/origin/main", stale);
    await page.reload();
    await expect(primary).toHaveAccessibleName("Pull");
    await primary.click();
    await expect(primary).toHaveAccessibleName("Already up to date");
  } finally {
    const restored = await call(origin, "settings.update", { automatic_git_fetch_interval: 30000 });
    expect(restored.ok).toBe(true);
  }
});

test("Restoring local branch drift and switching intentionally through the picker", async ({ page, baseURL }) => {
  await openSeededThread(page);
  const { root, worktree } = await activeThread(page, baseURL ?? "");
  expect(worktree).toBeFalsy();
  const trigger = page.getByTestId("composer-branch-picker");
  await expect(trigger).toContainText("main");
  git(root, "switch", "-c", "web-picker-branch");
  await expect(trigger).toContainText("web-picker-branch");
  await page.getByTestId("composer-input").click();
  await page.keyboard.insertText("Continue on the original branch");
  await expect(page.getByTestId("branch-drift")).toHaveText("Switch back to main");
  await page.getByTestId("branch-drift").click();
  await expect(trigger).toContainText("main");
  await expect(page.getByTestId("branch-drift")).toHaveCount(0);

  await trigger.click();
  const picker = page.getByTestId("branch-picker-popover");
  const refreshEntry = page.getByTestId("branch-picker-refresh");
  const main = page.getByTestId("branch-picker-ref-main");
  const branch = page.getByTestId("branch-picker-ref-web-picker-branch");
  await expect(main).toBeVisible();
  await expect(branch).toBeVisible();
  await expect(refreshEntry).toBeVisible();
  await expect(picker.getByRole("option", { name: "Refresh refs", exact: true })).toBeEnabled();
  const { refresh, mainRow } = await picker.evaluate((popover) => {
    const measure = (id: string) => {
      const row = popover.querySelector(`[data-testid="${id}"]`);
      if (!row) throw new Error(`Missing branch picker row: ${id}`);
      const { y, height } = row.getBoundingClientRect();
      return { y, height };
    };
    return { refresh: measure("branch-picker-refresh"), mainRow: measure("branch-picker-ref-main") };
  });
  expect(refresh.height).toBe(mainRow.height);
  expect(refresh.y).toBeGreaterThanOrEqual(mainRow.y + mainRow.height + 11);
  const refreshX = await refreshEntry.getByText("Refresh refs").evaluate((label) => label.getBoundingClientRect().x);
  const branchX = await main.getByText("main", { exact: true }).evaluate((label) => label.getBoundingClientRect().x);
  expect(refreshX).toBe(branchX);
  const [box, anchor] = await Promise.all([picker.boundingBox(), trigger.boundingBox()]);
  expect(Math.round(anchor!.y - box!.y - box!.height)).toBe(9);
  await branch.click();
  await expect(trigger).toContainText("web-picker-branch");
  await expect(page.getByTestId("branch-drift")).toHaveCount(0);
  await trigger.click();
  await page.getByTestId("branch-picker-ref-main").click();
  await expect(trigger).toContainText("main");
});

test("Automatic pull respects the project override and reports the fast-forward", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  await openSeededThread(page);
  const { root, project } = await activeThread(page, origin);
  if (!project) throw new Error("missing workspace project");
  git(root, "add", "--", ".");
  git(root, "commit", "--quiet", "--allow-empty", "-m", "Prepare automatic pull fixture");
  git(root, "push", "--quiet", "--set-upstream", "origin", "main");
  git(root, "remote", "set-head", "origin", "main");
  const id = (key: string) => page.getByTestId(key);
  try {
    await id("nav-search").click();
    await id("search-command").getByRole("textbox").fill("Automatically pull");
    await id("search-dialog").getByText("Automatically pull", { exact: true }).click();
    await expect(id("settings-auto-pull")).not.toBeChecked();
    await id("settings-auto-pull").click();
    await expect(id("settings-auto-pull")).toBeChecked();
    await id("settings-back").click();

    const workspace = id("sidebar").getByRole("button", { name: "repo", exact: true });
    const menu = id("workspace-menu-auto-pull");
    await workspace.click({ button: "right" });
    await menu.hover();
    await expect(id("workspace-auto-pull-default")).toHaveText("Use default (On)");
    await id("workspace-auto-pull-off").click();
    await expect(menu).toBeHidden();
    await workspace.click({ button: "right" });
    await expect(menu).toContainText("Off");
    const advanced = git(root, "commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "Automatic pull change");
    git(root, "push", "--quiet", "origin", `${advanced}:refs/heads/main`);

    await menu.hover();
    await id("workspace-auto-pull-default").click();
    await expect.poll(() => git(root, "rev-parse", "HEAD")).toBe(advanced);
  } finally {
    const restored = await call(origin, "settings.update", {
      default_auto_pull: false, project_auto_pull: { project_id: project.project_id, enabled: null },
    });
    expect(restored.ok).toBe(true);
  }
});

test("the commit graph refreshes from Git refs before and after a daemon reconnect", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  await page.goto("/");
  const root = await activeCheckout(page, origin);
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-history").click();
  const graph = page.getByTestId("history-panel");
  await expect(graph).toBeVisible();
  await expect(graph.getByTestId("history-scroll")).toBeVisible();

  const advance = (message: string) => {
    const previous = git(root, "rev-parse", "HEAD");
    const next = git(root, "commit-tree", "HEAD^{tree}", "-p", previous, "-m", message);
    git(root, "update-ref", "HEAD", next, previous);
    return message;
  };
  const row = (message: string) => graph.getByRole("button", { name: `Commit details for ${message}`, exact: true });
  const before = advance("Update the graph from outside s1code");
  await expect(row(before)).toBeVisible();

  const reconnected = page.waitForEvent("websocket", (socket) => new URL(socket.url()).pathname === "/s1-dev/socket");
  expect((await call(origin, "daemon.restart")).ok).toBe(true);
  await reconnected;
  await expect(row(before)).toBeVisible();
  const after = advance("Update the graph after reconnect");
  await expect(row(after)).toBeVisible();
});

test("a reopened file stays readable during revalidation and picks up external edits", async ({ page }) => {
  const refresh = Promise.withResolvers<() => void>();
  let reads = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op === "workspace.entries") {
        const entries = [{ name: "warm.txt", path: "warm.txt", kind: "file" }];
        return route.send(JSON.stringify({ id, ok: true, result: { root: "/repo", dir: "", entries } }));
      }
      if (op !== "workspace.file.read" || params.path !== "warm.txt") return server.send(data);
      const reply = (text: string, etag?: string) => {
        const body = { text, path: params.path, size_bytes: text.length };
        route.send(JSON.stringify({ id, ok: true, result: etag ? { etag, body } : body }));
      };
      if (++reads === 1) {
        expect(params.if_none_match).toBe("");
        reply("original text", "version-one");
      } else if (reads === 2) {
        expect(params.if_none_match).toBe("version-one");
        refresh.resolve(() => reply("changed text", "version-two"));
      } else if (reads === 3) {
        expect(params.if_none_match).toBe("version-two");
        route.send(JSON.stringify({ id, ok: false, error: { code: "disconnected" } }));
      } else if (reads === 4) reply("recovered text");
      else route.send(JSON.stringify({ id, ok: false, error: { code: "not_found" } }));
    });
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await page.keyboard.press("ControlOrMeta+Shift+f");
  await expect(id("files-panel")).toBeVisible();
  await id("file-tree-warm.txt").click();
  await expect(id("file-text")).toContainText("original text");
  await id("files-back").click();
  await expect(id("file-text")).toHaveCount(0);
  await id("files-forward").click();
  const finish = await refresh.promise;
  await expect(id("file-text")).toContainText("original text");
  finish();
  await expect(id("file-text")).toContainText("changed text");
  expect(reads).toBe(2);
  await id("files-refresh").click();
  await expect(id("file-refresh-failed")).toBeVisible();
  await expect(id("file-text")).toContainText("changed text");
  await id("file-refresh-retry").click();
  await expect(id("file-text")).toContainText("recovered text");
  await expect(id("file-refresh-failed")).toHaveCount(0);
  await id("files-refresh").click();
  await expect(id("file-read-error")).toBeVisible();
  await expect(id("file-text")).toHaveCount(0);
});

test("a branch list in Changes works while commits are still on the way", async ({ page }) => {
  const waiting = Promise.withResolvers<void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op === "git.commits") return waiting.resolve();
      if (op === "git.refs") return route.send(JSON.stringify({ id, ok: true, result: {
        default_base: "main", branches: [{ name: "independent-branch", remote: false }],
      } }));
      server.send(data);
    });
  });
  await openSeededThread(page);
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-changes").click();
  await page.getByTestId("diff-scope-trigger").click();
  await waiting.promise;
  await page.keyboard.press("Escape");
  await page.getByTestId("diff-base-trigger").click();
  await expect(page.getByText("independent-branch", { exact: true })).toBeVisible();
});

test("changing the draft model and opening the palette reuse the same project refs", async ({ page }) => {
  const reads: string[] = [];
  const committed = Promise.withResolvers<void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let picked: string | undefined;
    route.onMessage((data) => {
      const { op, params, id } = JSON.parse(String(data));
      if (op === "project.worktree.refs") reads.push(params.project_id);
      if (op === "settings.update" && params.remember_model?.model_id === "markdown") picked = id;
      server.send(data);
    });
    server.onMessage((data) => {
      route.send(data);
      if (picked && JSON.parse(String(data)).id === picked) committed.resolve();
    });
  });
  await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  await expect(page.getByTestId("new-worktree-toggle")).toBeVisible();
  const first = reads.length;
  await chooseScenario(page, "markdown");
  await committed.promise;
  await page.keyboard.press("ControlOrMeta+k");
  await expect(page.getByTestId("search-dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("search-dialog")).toHaveCount(0);
  await expect(page.getByTestId("new-agent-menu")).toContainText("markdown");
  expect(reads.length).toBe(first);
});

test("search in a complete branch picker needs no more round trips", async ({ page }) => {
  const queries: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "vcs.listRefs") return server.send(data);
      queries.push(params.query ?? "");
      if (params.query) return;
      const refs = ["main", "Test-Branch"].map((name) => ({ name, current: name === "main", is_default: name === "main", is_remote: false }));
      route.send(JSON.stringify({ id, ok: true, result: { is_repo: true, has_primary_remote: true, total_count: refs.length, refs } }));
    });
  });
  await openSeededThread(page);
  await page.getByTestId("composer-branch-picker").click();
  const branch = page.getByTestId("branch-picker-ref-Test-Branch");
  const main = page.getByTestId("branch-picker-ref-main");
  const query = page.getByTestId("branch-picker-commands").locator("input");
  await expect(main).toBeVisible();
  await query.fill("test b");
  await expect(branch).toBeVisible();
  await expect(main).toHaveCount(0);
  await query.fill("main");
  await expect(main).toBeVisible();
  await expect(branch).toHaveCount(0);
  await expect(page.getByTestId("branch-picker-create")).toHaveCount(0);
  await query.fill("");
  await expect(branch).toBeVisible();
  expect(queries).toEqual([""]);
  await page.getByTestId("branch-picker-refresh").click();
  await expect(page.getByTestId("branch-picker-refresh")).toBeVisible();
  expect(queries).toEqual(["", ""]);
});

test("a branch stays selectable during refresh and a refusal keeps the current checkout", async ({ page }) => {
  const held = Promise.withResolvers<() => void>();
  const refused = Promise.withResolvers<() => void>();
  const choices: string[] = [];
  let hold = false;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op === "thread.select_branch") {
        choices.push(params.ref_name);
        refused.resolve(() => route.send(JSON.stringify({ id, ok: false, error: { code: "invalid_params", params: { reason: "ref_not_found" } } })));
        return;
      }
      if (op !== "vcs.listRefs") return server.send(data);
      const result = (names: string[]) => route.send(JSON.stringify({ id, ok: true, result: {
        is_repo: true, has_primary_remote: true, total_count: names.length,
        refs: names.map((name) => ({ name, current: name === "main", is_default: name === "main", is_remote: false })),
      } }));
      if (hold) held.resolve(() => result(["main", "updated"]));
      else result(["main", "old"]);
    });
  });
  await openSeededThread(page);
  await page.getByTestId("composer-branch-picker").click();
  const old = page.getByTestId("branch-picker-ref-old");
  await expect(old).toBeVisible();
  hold = true;
  await page.getByTestId("branch-picker-refresh").click();
  const finish = await held.promise;
  await expect(old).toBeVisible();
  await old.click();
  await expect(old.getByTestId("branch-picker-switching")).toBeVisible();
  (await refused.promise)();
  await expect(page.getByText("This ref no longer exists.", { exact: true })).toBeVisible();
  await expect(old.getByTestId("branch-picker-switching")).toHaveCount(0);
  expect(choices).toEqual(["old"]);
  await expect(page.getByTestId("composer-branch-picker")).toContainText("main");
  finish();
  await expect(page.getByTestId("branch-picker-ref-updated")).toBeVisible();
  await expect(old).toHaveCount(0);
});

test("Branches seen before stay listed while a slow connection loads them again", async ({ page }) => {
  const held = Promise.withResolvers<() => void>();
  let hold = false;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op !== "vcs.listRefs") return server.send(data);
      const result = (names: string[]) => route.send(JSON.stringify({ id, ok: true, result: {
        is_repo: true, has_primary_remote: true, total_count: names.length,
        refs: names.map((name) => ({ name, current: name === "main", is_default: name === "main", is_remote: false })),
      } }));
      if (hold) held.resolve(() => result(["main", "seen", "updated"]));
      else result(["main", "seen"]);
    });
  });
  await openSeededThread(page);
  const trigger = page.getByTestId("composer-branch-picker");
  const picker = page.getByTestId("branch-picker-popover");
  const seen = page.getByTestId("branch-picker-ref-seen");
  await trigger.click();
  await expect(seen).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  hold = true;
  await trigger.click();
  const finish = await held.promise;
  await expect(seen).toBeVisible();
  await expect(picker.getByTestId("palette-loading")).toBeVisible();
  finish();
  await expect(page.getByTestId("branch-picker-ref-updated")).toBeVisible();
  await expect(picker.getByTestId("palette-loading")).toHaveCount(0);
});

test("Diff reuses cached scopes and keeps large files and collapse state during a failed refresh", async ({ page }) => {
  const first = Promise.withResolvers<() => void>();
  const refresh = Promise.withResolvers<() => void>();
  const back = Promise.withResolvers<() => void>();
  const makePatch = (path: string, label: string) =>
    `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n@@ -1 +1 @@\n-before\n+${label}\n`;
  const file = (path: string, too_large = false) => ({ path, status: "modified", additions: 1, deletions: 1, too_large });
  const base = { base_ref: "main", files: [file("src/base.txt"), file("src/large.txt", true)], patch: makePatch("src/base.txt", "Base comparison") };
  const uncommitted = { files: [file("src/work.txt")], patch: makePatch("src/work.txt", "Working tree comparison") };
  const expanded = { files: [file("src/large.txt")], patch: makePatch("src/large.txt", "Manually loaded body") };
  let stage: "first" | "refresh" | "scope" | "back" = "first";
  let refreshReads = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "git.diff" || params.stat_only) return server.send(data);
      const reply = (result: object) => route.send(JSON.stringify({ id, ok: true, result }));
      if (params.path) return reply(expanded);
      if (params.scope === "uncommitted") return reply(uncommitted);
      if (stage === "first") return first.resolve(() => reply(base));
      if (stage === "refresh") {
        refreshReads++;
        return refresh.resolve(() => route.send(JSON.stringify({ id, ok: false, error: { code: "request_timeout" } })));
      }
      if (stage === "back") return back.resolve(() => reply(base));
      reply(base);
    });
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("toggle-workbench").click();
  await id("launch-changes").click();
  const finish = await first.promise;
  await expect(id("diff-loading")).toBeVisible();
  await expect(id("changes-git-action-primary")).toBeDisabled();
  finish();
  const large = page.getByText("Manually loaded body", { exact: true });
  const baseToggle = id("diff-file-toggle-src/base.txt");
  await expect(baseToggle).toHaveAccessibleName("Collapse file");
  const besideName = async () => {
    const [row, name] = await Promise.all([id("diff-file-src/base.txt").boundingBox(), id("diff-file-open-src/base.txt").boundingBox()]);
    await page.mouse.click(name!.x + name!.width + 24, row!.y + row!.height / 2);
  };
  await besideName();
  await expect(baseToggle).toHaveAccessibleName("Expand file");
  await besideName();
  await expect(baseToggle).toHaveAccessibleName("Collapse file");
  await expect(id("tab-changes")).toBeVisible();
  await baseToggle.click();
  await expect(baseToggle).toHaveAccessibleName("Expand file");
  const largeToggle = id("diff-file-toggle-src/large.txt").filter({ visible: true });
  await expect(largeToggle).toHaveAccessibleName("Expand file");
  await expect(id("diff-large-src/large.txt")).toHaveCount(0);
  await largeToggle.click();
  await expect(large).toBeVisible();

  stage = "refresh";
  await id("diff-refresh").click();
  const fail = await refresh.promise;
  await expect(large).toBeVisible();
  fail();
  await expect(id("diff-refresh")).toHaveAccessibleDescription("Couldn’t refresh");
  expect(refreshReads).toBe(1);
  await expect(baseToggle).toHaveAccessibleName("Expand file");
  await expect(large).toBeVisible();

  stage = "scope";
  await id("diff-scope-trigger").click();
  await id("diff-scope-uncommitted").click();
  await expect(id("diff-file-src/work.txt")).toBeVisible();
  await expect(id("workbench-diff")).toContainText("Working tree comparison");
  stage = "back";
  await id("diff-scope-trigger").click();
  await id("diff-scope-base").click();
  const revalidate = await back.promise;
  await expect(baseToggle).toHaveAccessibleName("Expand file");
  await expect(large).toBeVisible();
  revalidate();
  await expect(id("diff-refresh")).toHaveAccessibleDescription("");
});

test("a file row opens the file from its name and fits a narrow panel", async ({ page }) => {
  const long = "crates/deeply/nested/folder/for/the/parser/src/lib.rs";
  const paths = [long, "src/removed.txt", "src/three.txt", "src/four.txt"];
  const removed = "diff --git a/src/removed.txt b/src/removed.txt\ndeleted file mode 100644\n--- a/src/removed.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n";
  const change = (path: string) => `diff --git a/${path} b/${path}\n--- a/${path}\n+++ b/${path}\n@@ -1 +1 @@\n-before\n+after ${path}\n`;
  await page.addInitScript(() => localStorage.setItem("nsh:dev.s1code.app:workbench-width", "360"));
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op !== "git.diff" || params.stat_only) return server.send(data);
      route.send(JSON.stringify({ id, ok: true, result: {
        base_ref: "main",
        files: paths.map((path) => path === "src/removed.txt"
          ? { path, status: "deleted", additions: 0, deletions: 1 }
          : { path, status: "modified", additions: path === long ? 18827 : 1, deletions: path === long ? 709 : 1 }),
        patch: paths.map((path) => path === "src/removed.txt" ? removed : change(path)).join(""),
      } }));
    });
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name).filter({ visible: true });
  await id("toggle-workbench").click();
  await id("launch-changes").click();
  const row = id(`diff-file-${long}`);
  await expect(row).toBeVisible();
  const box = async (name: string) => {
    const bounds = await id(name).boundingBox();
    if (!bounds) throw new Error(`${name} is not on screen`);
    return bounds;
  };
  const panel = await box("diff-panel");
  expect(panel.width).toBe(360);
  const menu = await box("changes-git-action-menu");
  expect(menu.x + menu.width).toBeLessThanOrEqual(panel.x + panel.width);
  await expect(id("diff-totals")).toHaveCount(0);
  const name = await box(`diff-file-open-${long}`);
  const mark = await box(`diff-file-toggle-${long}`);
  expect(name.x).toBeGreaterThanOrEqual(mark.x + mark.width - 4);
  await row.hover({ position: { x: 20, y: 14 } });
  const copy = await box(`diff-file-copy-${long}`);
  expect(name.x + name.width).toBeLessThanOrEqual(copy.x);

  await expect(id("diff-file-open-src/removed.txt")).toHaveCount(0);
  await id("diff-file-src/removed.txt").getByText("removed.txt", { exact: true }).click();
  await expect(id("diff-file-toggle-src/removed.txt")).toHaveAccessibleName("Collapse file");
  await expect(id("workbench-diff").getByText("gone", { exact: true })).toBeVisible();
  await id("diff-file-open-src/four.txt").click();
  await expect(page.getByTestId("tab-file-src/four.txt")).toBeVisible();
});
