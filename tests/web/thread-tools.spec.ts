import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test, type Page, type WebSocketRoute } from "@playwright/test";
import { activeThread, openSeededThread, seededThread } from "./checkout";
import { call } from "./daemon";

test("an expanded workspace, an opened tool and the tools toggle retain the idle icon tone", async ({ page }) => {
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  const workspace = id("sidebar").getByRole("button", { name: "repo", exact: true });
  const icon = (control: ReturnType<typeof id>) => control.locator("img").first().locator("..");
  await expect(workspace).toHaveAttribute("aria-expanded", "true");
  const idle = await icon(id("nav-search")).evaluate((el) => getComputedStyle(el).backgroundColor);
  const expanded = await icon(workspace).evaluate((el) => getComputedStyle(el).backgroundColor);
  await id("details-changes").click();
  await expect(id("changes-summary")).toBeVisible();
  const opened = await icon(id("details-changes")).evaluate((el) => getComputedStyle(el).backgroundColor);
  await id("details-changes").click();
  await id("tools-expand").click();
  await expect(id("tools-collapse")).toHaveAttribute("aria-expanded", "true");
  await page.mouse.move(4, 4);
  const collapsed = await icon(id("tools-collapse")).evaluate((el) => getComputedStyle(el).backgroundColor);
  expect({ folder: expanded, tool: opened, toggle: collapsed }).toEqual({ folder: idle, tool: idle, toggle: idle });
});

test("the subagent summary fits two lines and opens the full task from either surface", async ({ page }) => {
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  const summary = id("crew-summary");
  const task = summary.getByRole("button", { name: /Verify sidebar interactions/ });
  await id("details-crew").click();
  await expect(task).toContainText("Verify sidebar interactions");
  await expect(task).toContainText("Done");
  await expect(task).toHaveAccessibleName(/Layout checks passed/);
  await expect.poll(() => summary.evaluate((el) => el.getBoundingClientRect().height)).toBeLessThanOrEqual(60);
  await task.click();
  await expect(id("side-chat-title")).toHaveText("Verify sidebar interactions");
  await id("close-workbench").click();
  await expect(id("side-chat")).toHaveCount(0);
  await id("tools-expand").click();
  await expect(id("tools-panel")).toBeVisible();
  const row = id("tools-panel").getByRole("button", { name: "Verify sidebar interactions", exact: true });
  await expect(row).toContainText("Done");
  await expect.poll(() => row.evaluate((el) => el.getBoundingClientRect().height)).toBe(28);
  await row.click();
  await expect(id("side-chat-title")).toHaveText("Verify sidebar interactions");
});

test("thread tools stay beside the right panel until their button is pressed or it fills the screen", async ({ page }) => {
  await page.goto("/");
  const id = (name: string) => page.getByTestId(name);
  await expect(id("details-card")).toBeVisible();
  await expect(id("details-card")).toHaveCSS("width", "28px");
  await expect(id("toggle-details")).toHaveCount(0);
  await id("details-changes").hover();
  await expect(page.getByTestId("hint-text")).toHaveText(/^Changes( · .+)?$/);
  await expect(id("details-panel")).toHaveCount(0);
  await id("details-changes").click();
  await expect(id("changes-summary")).toBeVisible();
  await id("details-links").click();
  await expect(id("details-linked-summary")).toBeVisible();
  await expect(id("changes-summary")).toHaveCount(0);
  await expect(id("workbench")).toHaveCount(0);
  await id("details-links").click();
  await expect(id("details-panel")).toHaveCount(0);
  const rail = await id("details-card").boundingBox();
  await id("details-context").click();
  await expect(id("context-summary")).toBeVisible();
  await expect.poll(() => id("details-card").boundingBox()).toEqual(rail);
  await id("details-location").click();
  await expect(id("environment-summary")).toBeVisible();
  await id("thread-title").click();
  await expect(id("environment-summary")).toHaveCount(0);
  await id("details-files").click();
  await expect(id("files-panel")).toBeVisible();
  await expect(id("details-card")).toBeVisible();
  await expect(id("toggle-details")).toHaveAccessibleName("Hide chat tools");
  const bounds = await id("workbench").boundingBox();
  await id("details-changes").click();
  await expect(id("changes-summary")).toBeVisible();
  await expect.poll(() => id("workbench").boundingBox()).toEqual(bounds);
  await id("tab-files").click();
  await expect(id("changes-summary")).toHaveCount(0);
  await expect(id("details-card")).toBeVisible();
  await id("maximize-workbench").click();
  await expect(id("thread-title")).toBeHidden();
  await expect(id("details-card").or(id("toggle-details").filter({ visible: true }))).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+Shift+KeyB");
  await id("maximize-workbench").click();
  await expect(id("details-card")).toBeVisible();
  await id("toggle-details").click();
  await expect(id("details-card")).toHaveCount(0);
  await expect(id("toggle-details")).toHaveAccessibleName("Show chat tools");
  await id("close-workbench").click();
  await expect(id("details-card")).toBeVisible();
  await expect(id("toggle-details")).toHaveCount(0);
  await id("toggle-workbench").click();
  await expect(id("toggle-details")).toHaveAccessibleName("Show chat tools");
  await expect(id("details-card")).toHaveCount(0);
});

test("the rail expands in place and lines up with the workbench toggle", async ({ page }) => {
  await page.setViewportSize({ width: 1800, height: 900 });
  await page.goto("/");
  const id = (name: string) => page.getByTestId(name);
  const center = async (name: string) => {
    const box = await id(name).boundingBox();
    if (!box) throw new Error(`Missing ${name}`);
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  await expect(id("details-card")).toBeVisible();
  await expect.poll(async () => (await center("details-card")).x).toBeCloseTo((await center("toggle-workbench")).x, 0);
  const expand = await center("tools-expand");
  await id("tools-expand").click();
  await expect(id("tools-panel")).toBeVisible();
  await expect.poll(() => center("tools-collapse")).toEqual(expand);
  await expect(id("tools-row-changes")).toBeVisible();
  await expect(id("changes-summary")).toHaveCount(0);
  const top = (await id("tools-row-changes").boundingBox())?.y;
  await expect(id("tools-open-location").getByTestId("tools-load-memory")).toBeVisible();
  await id("tools-row-context").click();
  await expect(id("tools-open-context").getByTestId("context-summary")).toBeVisible();
  await id("tools-panel").hover();
  await page.mouse.wheel(0, 200);
  await page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  await expect.poll(async () => (await id("tools-row-changes").boundingBox())?.y).toBe(top);
  await id("thread-title").click();
  await expect(id("tools-panel")).toBeVisible();
  await page.reload();
  await expect(id("tools-panel")).toBeVisible();
  await id("tools-collapse").click();
  await expect(id("details-card")).toBeVisible();
});

test("the panel and the rail swap in place without a fold", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "no-preference" });
  await page.setViewportSize({ width: 1800, height: 900 });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  const rail = await id("details-card").boundingBox();
  if (!rail) throw new Error("Missing rail");
  await id("tools-expand").click();
  await expect(id("details-card")).toHaveCount(0);
  const surface = await id("tools-surface").boundingBox();
  if (!surface) throw new Error("Missing panel");
  expect(Math.round(surface.x + surface.width)).toBe(Math.round(rail.x + rail.width));
  const swap = await page.evaluate(() => new Promise<{ surface: boolean; rail: boolean }>((done) => {
    document.querySelector<HTMLElement>('[data-testid="tools-collapse"]')?.click();
    requestAnimationFrame(() => requestAnimationFrame(() => done({
      surface: document.querySelector('[data-testid="tools-surface"]') !== null,
      rail: document.querySelector('[data-testid="details-card"]') !== null,
    })));
  }));
  expect(swap).toEqual({ surface: false, rail: true });
  await expect.poll(async () => Math.round((await id("details-card").boundingBox())?.x ?? 0)).toBe(Math.round(rail.x));
  await id("tools-expand").press("Enter");
  await expect(id("tools-collapse")).toBeFocused();
  await page.keyboard.press("Space");
  await expect(id("tools-expand")).toBeFocused();
  await expect(id("tools-surface")).toHaveCount(0);
});

test("a press anywhere around a summary card closes it", async ({ page }) => {
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("details-context").click();
  await expect(id("context-summary")).toBeVisible();
  const card = await id("details-panel").boundingBox();
  const rail = await id("details-card").boundingBox();
  if (!card || !rail) throw new Error("Missing tools");
  const around = [
    { x: card.x + 100, y: card.y - 40 },
    { x: card.x + card.width + 4, y: card.y + 40 },
    { x: rail.x + 10, y: rail.y + rail.height + 40 },
  ];
  for (const { x, y } of around) {
    await page.mouse.click(x, y);
    await expect(id("details-panel")).toHaveCount(0);
    await id("details-context").click();
    await expect(id("context-summary")).toBeVisible();
  }
});

test("an open changes summary keeps its files while Git refreshes", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  let hold = false;
  const held: (() => void)[] = [];
  let requested = Promise.withResolvers<void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((message) => {
      const request = JSON.parse(String(message));
      if (hold && request.op === "git.diff" && request.params?.stat_only) {
        held.push(() => server.send(message));
        requested.resolve();
      } else server.send(message);
    });
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  const { threadId, root } = await activeThread(page, origin);
  const fixture = await mkdtemp(join(root, "s1-tools-refresh-"));
  const refresh = async () => expect((await call(origin, "git.status.refresh", { thread_id: threadId })).ok).toBe(true);
  const settings = await call<{ diff?: { ignore_whitespace?: boolean } }>(origin, "settings.get");
  const ignoring = settings.result?.diff?.ignore_whitespace ?? true;
  const whitespace = async (ignore_whitespace: boolean) =>
    expect((await call(origin, "settings.update", { diff: { ignore_whitespace } })).ok).toBe(true);
  try {
    await writeFile(join(fixture, "first.txt"), "first\n", { flag: "wx" });
    await refresh();
    await id("details-changes").click();
    const summary = id("changes-summary");
    await expect(summary).toContainText("first.txt");
    await expect(id("details-panel")).toContainText("Uncommitted");
    hold = true;
    await writeFile(join(fixture, "second.txt"), "second\n", { flag: "wx" });
    await refresh();
    await requested.promise;
    await expect(summary).toContainText("first.txt");
    await expect(summary).not.toContainText("Loading diff");
    hold = false;
    for (const send of held.splice(0)) send();
    await expect(summary).toContainText("second.txt");
    requested = Promise.withResolvers<void>();
    hold = true;
    await whitespace(!ignoring);
    await requested.promise;
    await expect(summary).toContainText("second.txt");
    await expect(summary).not.toContainText("Loading diff");
    hold = false;
    for (const send of held.splice(0)) send();
    await expect(summary).toContainText("second.txt");
  } finally {
    await whitespace(ignoring);
    await rm(fixture, { recursive: true, force: true });
  }
});

test("a rail hidden on a narrow screen stays hidden around the right panel", async ({ page }) => {
  await page.setViewportSize({ width: 414, height: 810 });
  await page.addInitScript(() => localStorage.setItem("nsh:dev.s1code.app:locale", "zh-CN"));
  await page.goto("/");
  const id = (name: string) => page.getByTestId(name);
  await id("details-links").click();
  await expect(id("details-panel")).toBeVisible();
  await expect.poll(async () => (await id("details-panel").boundingBox())?.y).toBeGreaterThan(200);
  await page.keyboard.press("Escape");
  await expect(id("details-panel")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+Shift+KeyB");
  await expect(id("details-card")).toHaveCount(0);
  await id("toggle-workbench").click();
  await expect(id("workbench-launcher")).toBeVisible();
  await expect(id("toggle-details")).toHaveCount(0);
  await id("launch-files").click();
  await expect(id("files-panel")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Shift+KeyB");
  await id("close-workbench").click();
  await expect(id("workbench")).toHaveCount(0);
  await expect(id("details-card").or(id("toggle-details"))).toHaveCount(0);
  await page.reload();
  await expect(id("thread-title")).toBeVisible();
  await expect(id("details-card")).toHaveCount(0);
  await id("open-drawer").click();
  await expect(id("nav-review")).toHaveText("审阅");
  await id("nav-review").click();
  await expect(id("forge-page-all")).toBeVisible();
  await id("review-issues").click();
  await expect(id("forge-page-issues")).toBeVisible();
  await expect(id("forge-back")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(id("thread-title")).toBeVisible();
});

test("linked issues recover the source from the new snapshot even when the URL is unchanged", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("nsh:dev.s1code.app:locale", "zh-CN"));
  let socket: WebSocketRoute | undefined;
  let relinked = false;
  const updated = new Date(Date.now() - 3 * 3600000).toISOString();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    socket = route;
    const server = route.connectToServer();
    route.onMessage((message) => {
      const request = JSON.parse(String(message));
      if (request.op === "thread.issue.get" && !relinked) {
        route.send(JSON.stringify({ id: request.id, ok: true, result: {
          display_key: "#3", title: "Parser regression", state: { category: "open", name: "Open" },
          author: "reporter", assignees: [], labels: [], updated_at: updated, comment_count: 7,
          states: [], can_set_state: false, created_at: updated, body: "", comments: [], comments_truncated: false,
          linked_pull_requests: [],
        } }));
      } else if (request.op === "thread.issue.get") {
        route.send(JSON.stringify({ id: request.id, ok: false, error: { code: "not_found" } }));
      } else server.send(message);
    });
    server.onMessage((message) => {
      const frame = JSON.parse(String(message));
      const threads = frame.result?.threads ?? (frame.event?.type === "thread_upserted" ? [frame.event.thread] : []);
      for (const thread of threads) {
        thread.issues = [{
          tracker: "github", host: "github.com", scope: "example/repo", key: "3", project_id: thread.project_id,
          url: "https://github.com/example/repo/issues/3", display_key: "#3", title: "Parser regression",
          linked_at: "2026-07-01T00:00:00Z", ...(relinked ? { source: "agent" } : {}),
        }];
      }
      route.send(JSON.stringify(frame));
    });
  });
  await page.goto("/");
  const mark = page.getByTestId("sidebar").locator('[data-testid^="thread-issues-"]').first();
  const threadId = (await mark.getAttribute("data-testid"))!.slice("thread-issues-".length);
  await page.getByTestId(`thread-${threadId}`).hover();
  const line = page.getByTestId("thread-hint-links").getByTestId("thread-hint-link");
  await expect(line).toContainText("#3");
  await expect(line).toContainText("Parser regression");
  await expect(line.getByTestId("thread-hint-link-state")).toBeVisible();
  await page.getByTestId("thread-issue-chip").click();
  const row = page.getByTestId("linked-items").getByTestId("linked-issue-3");
  await expect(row).toHaveAccessibleName(/由你关联/);
  relinked = true;
  await socket?.close({ code: 1001 });
  await expect(row).toHaveAccessibleName(/由智能体关联/, { timeout: 15000 });
});

type PullOverrides = {
  snapshot?: object; panel?: object | (() => object); link?: object; thread?: object; hold?: (op: string) => Promise<void> | undefined;
  answer?: (op: string, params: Record<string, unknown>) => object | undefined;
};

async function linkedPullRequest(page: Page, baseURL: string, mergeability: "mergeable" | "conflicting", others = 0, overrides: PullOverrides = {}) {
  const env = await call<{ projects: { project_id: string; name: string }[] }>(baseURL, "env.subscribe");
  const project = env.result?.projects.find(({ name }) => name === "repo");
  const url = "https://github.com/example/repo/pull/12";
  const timestamp = new Date().toISOString();
  const snapshot = { title: "Tighten the rail", state: "open", is_draft: false, base_branch: "main", head_branch: "rail",
    mergeability, review_decision: "approved", checks_state: "passing", updated_at: timestamp, synced_at: timestamp,
    comment_count: 0, author: { login: "viewer" }, ...overrides.snapshot };
  const actions: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      const threads = frame.result?.threads ?? (frame.event?.type === "thread_upserted" ? [frame.event.thread] : []);
      for (const thread of threads) {
        if (thread.project_id !== project?.project_id || thread.title !== seededThread) continue;
        thread.pull_requests = Array.from({ length: others + 1 }, (_, index) => ({ host: "github.com", repository: "example/repo",
          number: 12 + index, url: `https://github.com/example/repo/pull/${12 + index}`, source: "manual", linked_at: timestamp, snapshot, ...overrides.link }));
        Object.assign(thread, overrides.thread);
      }
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const held = overrides.hold?.(op);
      const send = (result: object | null) => {
        const reply = JSON.stringify({ id, ok: true, result });
        if (held) void held.then(() => route.send(reply));
        else route.send(reply);
      };
      const answer = overrides.answer?.(op, params);
      const panel = typeof overrides.panel === "function" ? overrides.panel() : overrides.panel;
      if (answer) send(answer);
      else if (op === "sourceControl.pullRequest.get" || op === "pull_request.panel") {
        send({ snapshot, checks: [{ name: "build", status: "success", required: true }], checks_complete: true,
          platform_allows_merge: true, version: "v1", merge_methods: ["squash"], can_mark_ready: false, commits: [], reviews: [],
          head_sha: "c".repeat(40), body: "", permissions: { viewer: "viewer", can_approve: false, can_edit: true,
            can_edit_maintainers: false, can_request_reviewers: false, can_label: false, can_resolve: true, can_delete_branch: false,
            can_enable_auto_merge: false, auto_merge_enabled: false, labels: [], reviewers: [] }, ...panel });
      } else if (op === "pull_request.panel_stack") send(null);
      else if (op === "pull_request.act") {
        actions.push(params.action);
        if (params.action === "merge") snapshot.state = "merged";
        send({ state: snapshot.state, is_draft: false });
      } else server.send(data);
    });
  });
  return actions;
}

test("the pull request card confirms a merge in place, without a deadline or a height change", async ({ page, baseURL }) => {
  await page.clock.install();
  const actions = await linkedPullRequest(page, baseURL ?? "", "mergeable");
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("details-links").click();
  const card = id("details-panel");
  const merge = id("details-pr-merge");
  const confirm = id("details-pr-confirm");
  await expect(merge).toBeEnabled();
  await expect(merge).toHaveText("Squash and merge");
  await expect(id("pull-gate-checks")).toContainText("1 of 1 checks passed");
  const height = (await card.boundingBox())?.height;
  await merge.dblclick();
  await expect(confirm).toBeEnabled();
  expect(actions).toEqual([]);
  await expect(id("pull-gate-branch")).toContainText("Into main");
  await expect.poll(async () => (await card.boundingBox())?.height).toBe(height);
  await page.clock.fastForward(10_000);
  await expect(confirm).toBeEnabled();
  await page.keyboard.press("Escape");
  await expect(confirm).toHaveCount(0);
  await expect(card).toBeVisible();
  await merge.click();
  await confirm.click();
  await expect(id("pull-gate-merged")).toContainText("Merged into main");
  await expect(id("details-pr-done")).toHaveText("Mark as done");
  expect(actions).toEqual(["merge"]);
});

test("the pull request card keeps its rows and its button while it loads and after a merge", async ({ page, baseURL }) => {
  let release: (() => void) | undefined;
  let holding: string | undefined = "pull_request.panel_stack";
  const hold = (op: string) => op === holding ? new Promise<void>((resolve) => { release = resolve; }) : undefined;
  await linkedPullRequest(page, baseURL ?? "", "mergeable", 0, { hold });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("details-links").click();
  const card = id("details-panel");
  const footer = id("pull-footer");
  await expect(id("pull-gate-checks")).toContainText("1 of 1 checks passed");
  await expect(id("details-pr-merge")).toBeDisabled();
  await expect(id("details-pr-blocked")).toHaveCount(0);
  const height = (await card.boundingBox())?.height;
  const top = (await footer.boundingBox())?.y;
  holding = undefined;
  release?.();
  await expect(id("details-pr-merge")).toBeEnabled();
  await id("details-pr-merge").click();
  await expect(id("details-pr-confirm")).toBeEnabled();
  const confirm = await id("details-pr-confirm").boundingBox();
  const cancel = await id("details-pr-confirm-cancel").boundingBox();
  expect(cancel?.x).toBeGreaterThan((confirm?.x ?? 0) + (confirm?.width ?? 0));
  holding = "pull_request.panel";
  release = undefined;
  await id("details-pr-confirm").click();
  await expect(id("details-pr-done")).toBeVisible();
  await expect(id("pull-gate-remote")).toHaveText("Remote branch");
  const rows = async () => ({ merged: await id("pull-gate-merged").count(), remote: await id("pull-gate-remote").count() });
  const shown = await rows();
  const settled = { height: (await card.boundingBox())?.height, top: (await footer.boundingBox())?.y };
  await expect.poll(() => release !== undefined).toBe(true);
  holding = undefined;
  release?.();
  await expect(id("pull-gate-remote")).toHaveText("No remote branch left to delete");
  await expect.poll(() => rows()).toEqual(shown);
  await expect.poll(async () => ({ height: (await card.boundingBox())?.height, top: (await footer.boundingBox())?.y })).toEqual(settled);
  expect(settled.height).toBeLessThanOrEqual(height ?? 0);
  expect(settled.top).toBeLessThanOrEqual(top ?? 0);
});

test("the menu of a linked pull request outlasts changes to the chat", async ({ page, baseURL }) => {
  await linkedPullRequest(page, baseURL ?? "", "mergeable");
  const row = await openSeededThread(page);
  const { threadId: thread_id } = await activeThread(page, baseURL ?? "");
  const id = (name: string | RegExp) => page.getByTestId(name);
  await row.click({ button: "right" });
  await id("thread-menu-linked").click();
  await id("linked-pr-12").hover();
  await id(/^linked-options-pr-/).click();
  await expect(id("linked-unlink")).toBeVisible();
  const pin = async (pinned: boolean) => expect((await call(baseURL ?? "", "thread.update", { thread_id, pinned })).ok).toBe(true);
  try {
    await pin(true);
    await expect(id("pinned-toggle")).toBeVisible();
    await expect(id("linked-unlink")).toBeVisible();
  } finally {
    await pin(false);
  }
});

test("every card opened from the rail has one width and one gap to the rail", async ({ page, baseURL }) => {
  await linkedPullRequest(page, baseURL ?? "", "mergeable");
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  for (const kind of ["changes", "links", "crew", "location", "context"]) {
    await id(`details-${kind}`).click();
    await expect(id(`details-${kind}`)).toHaveAttribute("aria-expanded", "true");
    await expect(id("details-panel")).toHaveCSS("width", "280px");
    const card = (await id("details-panel").boundingBox())!;
    const icon = (await id(`details-${kind}`).boundingBox())!;
    expect(icon.x - card.x - card.width).toBe(8);
  }
});

test("the next step confirms a merge in place and can be cancelled", async ({ page, baseURL }) => {
  const actions = await linkedPullRequest(page, baseURL ?? "", "mergeable", 0, {
    answer: (op) => op === "git.action.info" ? { repo: true, branch: "rail", dirty_files: 2, ahead: 0, behind: 0, has_upstream: true, has_remote: true,
      is_default_branch: false, ahead_of_default: 0, can_generate: true, can_create_pr: false, merging: false, busy: false } : undefined,
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("tools-expand").click();
  const next = id("tools-next");
  const pick = async () => {
    await id("tools-git-action-primary").click({ button: "right" });
    await id("tools-next-pr-merge").click();
    await expect(next).toHaveText("Confirm mergeCancel");
    await expect(next.getByTestId("tools-next-pr-merge")).toBeEnabled();
  };
  await pick();
  const confirm = await next.getByTestId("tools-next-pr-merge").boundingBox();
  const cancel = await id("tools-next-cancel").boundingBox();
  expect(cancel?.x).toBeGreaterThan((confirm?.x ?? 0) + (confirm?.width ?? 0));
  await id("tools-next-cancel").click();
  await expect(id("tools-next-cancel")).toHaveCount(0);
  expect(actions).toEqual([]);
  await pick();
  await next.getByTestId("tools-next-pr-merge").click();
  await expect.poll(() => actions).toEqual(["merge"]);
});

test("a pull request with running checks waits to merge, and a stopped wait says why", async ({ page, baseURL }) => {
  const actions = await linkedPullRequest(page, baseURL ?? "", "mergeable", 0, {
    snapshot: { checks_state: "pending" },
    panel: { checks: [{ name: "build", status: "pending", required: true }], can_wait_to_merge: true },
    link: { merge_wait: { method: "squash", head_sha: "b".repeat(40), requested_at: new Date().toISOString(), stopped: "head-changed" } },
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("details-links").click();
  await expect(id("pull-gate-branch")).toContainText("Auto-merge off: new commits");
  await expect(id("details-pr-wait")).toHaveText("Merge when checks pass");
  await id("details-pr-wait").click();
  await expect.poll(() => actions).toEqual(["merge_when_ready"]);
  await expect(id("details-pr-wait")).toBeEnabled();
  await id("pull-dismiss-stop").click();
  await expect.poll(() => actions).toEqual(["merge_when_ready", "cancel_merge_wait"]);
});

test("a waiting merge names its commit and can be cancelled", async ({ page, baseURL }) => {
  const actions = await linkedPullRequest(page, baseURL ?? "", "mergeable", 0, {
    snapshot: { checks_state: "pending" },
    panel: { checks: [{ name: "build", status: "pending", required: true }], can_wait_to_merge: true },
    link: { merge_wait: { method: "squash", head_sha: "c".repeat(40), requested_at: new Date().toISOString() } },
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("details-links").click();
  await expect(id("details-pr-waiting")).toContainText("Squash when checks pass");
  await expect(id("pull-gate-branch")).toContainText("Only ccccccc");
  await id("details-pr-stop-waiting").click();
  await expect.poll(() => actions).toEqual(["cancel_merge_wait"]);
});

test("a requested reviewer starts from the card and can request changes in place", async ({ page, baseURL }) => {
  await linkedPullRequest(page, baseURL ?? "", "mergeable", 0, {
    snapshot: { author: { login: "author" }, review_decision: "review-required" },
    panel: { platform_allows_merge: false, permissions: { viewer: "viewer", can_approve: true, can_edit: false, can_edit_maintainers: false,
      can_request_reviewers: false, can_label: false, can_resolve: true, can_delete_branch: false, can_enable_auto_merge: false,
      auto_merge_enabled: false, labels: [], reviewers: ["viewer"] } },
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("details-links").click();
  await expect(id("pull-gate-review")).toContainText("author wants your review");
  await expect(id("details-pr-review")).toHaveText("Start review");
  await id("details-pr-menu").click();
  await id("pull-request-changes").click();
  await expect(id("pull-review-send")).toBeDisabled();
  await expect(id("pull-review-input").getByRole("textbox")).toBeFocused();
  await page.keyboard.insertText("Keep the old order.");
  await expect(id("pull-review-send")).toBeEnabled();
  await id("pull-review-send-cancel").click();
  await expect(id("details-pr-review")).toBeVisible();
});

test("a conflicting pull request offers to resolve instead of merging", async ({ page, baseURL }) => {
  await linkedPullRequest(page, baseURL ?? "", "conflicting");
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("details-links").click();
  await expect(id("details-pr-resolve")).toBeVisible();
  await expect(id("details-pr-merge")).toHaveCount(0);
});

test("the expanded panel leads with the pull request conflict and lists linked pull requests one per row", async ({ page, baseURL }) => {
  await linkedPullRequest(page, baseURL ?? "", "conflicting", 4);
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("tools-expand").click();
  await expect(id("tools-next-pr-resolve")).toHaveText("Ask agent to resolve");
  await expect(id("tools-git-action-primary")).toHaveCount(0);
  for (const number of [12, 13, 14]) await expect(id(`tools-pr-${number}`)).toHaveAccessibleName(`#${number} Tighten the rail`);
  await expect(id("tools-pr-15")).toHaveCount(0);
  await expect(id("tools-pr-all")).toHaveText("All 5 PRs");
  const lefts = await page.locator('[data-testid^="tools-pr-"], [data-testid="tools-row-changes"]').evaluateAll((rows) =>
    rows.map((row) => [Math.round(row.getBoundingClientRect().height), Math.round(row.querySelector(".nsh-run")!.getBoundingClientRect().left)]));
  expect(new Set(lefts.map(([height, left]) => `${height}:${left}`)).size).toBe(1);
  const row = (await id("tools-pr-12").boundingBox())!;
  const button = (await id("tools-next-pr-resolve").boundingBox())!;
  expect({ under: button.y - row.y - row.height, left: button.x - row.x, right: row.x + row.width - button.x - button.width }).toEqual({ under: 1, left: 8, right: 8 });
  await id("tools-next-pr-resolve").click({ button: "right" });
  await expect(id("tools-next-git")).toBeVisible();
});

test("a merged pull request of this branch offers to wrap up in one confirmed press", async ({ page, baseURL }) => {
  const url = "https://github.com/example/repo/pull/12";
  const removed: string[] = [];
  let left = true;
  await linkedPullRequest(page, baseURL ?? "", "mergeable", 0, {
    snapshot: { state: "merged" },
    thread: { git_status: { branch: "rail", dirty_files: 0, ahead: 0, behind: 0, has_upstream: true, has_primary_remote: true, is_default_ref: false, ahead_of_default: 0,
      pr: { number: 12, title: "Tighten the rail", url, state: "merged", is_draft: false, base_ref: "main", head_ref: "rail" } } },
    panel: () => ({ permissions: { viewer: "viewer", can_approve: false, can_edit: true, can_edit_maintainers: false, can_request_reviewers: false,
      can_label: false, can_resolve: true, can_delete_branch: left, can_enable_auto_merge: false, auto_merge_enabled: false, labels: [], reviewers: [] } }),
    answer: (op, params) => {
      if (op === "git.action.info") return { repo: true, branch: "rail", dirty_files: 0, ahead: 0, behind: 0, has_upstream: true, has_remote: true,
        is_default_branch: false, ahead_of_default: 0, can_generate: true, can_create_pr: false, pr_merged: true, merging: false, busy: false };
      if (op !== "sourceControl.pullRequest.runAction") return undefined;
      removed.push(String(params.action));
      left = false;
      return {};
    },
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("tools-expand").click();
  const wrap = id("tools-next-wrap");
  await expect(wrap).toHaveText("Wrap up");
  await wrap.hover();
  await expect(id("hint-text")).toHaveText("Delete the remote branch · Mark as done");
  await wrap.click();
  await expect(id("tools-next")).toHaveText("Confirm wrap-upCancel");
  expect(removed).toEqual([]);
  await id("tools-next-cancel").click();
  await expect(wrap).toHaveText("Wrap up");
  await wrap.click();
  await expect(wrap).toHaveText("Confirm wrap-up");
  await expect(wrap).toBeEnabled();
  await wrap.click();
  await expect.poll(() => removed).toEqual(["delete-branch"]);
  await expect(id("sidebar").getByRole("button", { name: seededThread, exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "Undo" }).click();
  await expect(id("sidebar").getByRole("button", { name: seededThread, exact: true })).toBeVisible();
});

test("a branch split from its own remote is handed to the agent, and one behind main is not", async ({ page, baseURL }) => {
  const info = { repo: true, branch: "rail", dirty_files: 0, ahead: 2, behind: 1, has_upstream: true, has_remote: true, is_default_branch: false,
    ahead_of_default: 2, can_generate: true, can_create_pr: true, branch_pr_absent: true, merging: false, busy: false };
  let trailsBase = false;
  await linkedPullRequest(page, baseURL ?? "", "mergeable", -1, {
    answer: (op) => op === "git.action.info" ? { ...info, behind_base: trailsBase } : undefined,
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("tools-expand").click();
  const action = id("tools-git-action-primary");
  await expect(action).toHaveText("Sync branch");
  await action.click();
  await expect(id("composer-input")).toContainText("each have commits the other lacks");
  await expect(action).toHaveText("Added to the message box");
  await expect(id("workbench")).toHaveCount(0);
  trailsBase = true;
  await page.reload();
  await expect(action).toHaveText("Push & create PR");
});

test("a pull request created from the open tools panel stays there, and one created from the rail opens", async ({ page, baseURL }) => {
  const info = { repo: true, branch: "rail", dirty_files: 0, ahead: 2, behind: 0, has_upstream: true, has_remote: true, is_default_branch: false,
    ahead_of_default: 2, can_generate: true, can_create_pr: true, branch_pr_absent: true, merging: false, busy: false };
  await linkedPullRequest(page, baseURL ?? "", "mergeable", -1, {
    answer: (op, params) => {
      if (op === "git.action.info") return info;
      if (op !== "git.runStackedAction") return undefined;
      return { action: params.action, branch: { status: "skipped_not_requested" }, commit: { status: "skipped_not_requested" },
        push: { status: "pushed", branch: "rail", upstreamBranch: "origin/rail", setUpstream: false },
        pr: { status: "created", url: "https://github.com/example/repo/pull/12", number: 12, baseBranch: "main", headBranch: "rail", title: "Tighten the rail" } };
    },
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  const action = id("tools-git-action-primary");
  await id("details-changes").click();
  await action.click();
  await expect(id("workbench")).toBeVisible();
  await id("close-workbench").click();
  await expect(id("workbench")).toHaveCount(0);
  await id("tools-expand").click();
  await expect(action).toHaveText("Push & create PR");
  await action.click();
  await expect(action).toHaveText("Pull request created");
  await expect(id("workbench")).toHaveCount(0);
  await expect(id("tools-panel")).toBeVisible();
});

test("the machine shows its load in place and names only the strained part when folded", async ({ page, baseURL }) => {
  const space = (free: number, total: number, level: string) => ({ free_bytes: free, total_bytes: total, level });
  await linkedPullRequest(page, baseURL ?? "", "mergeable", -1, {
    answer: (op) => op === "host.load" ? { cpu: { percent: 34, level: "none" }, memory: space(4 * 1024 ** 3, 32 * 1024 ** 3, "elevated"), disk: space(182e9, 494e9, "none") } : undefined,
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("tools-expand").click();
  await expect(id("tools-load-cpu")).toHaveAccessibleName("CPU · 34%");
  await expect(id("tools-load-memory")).toHaveAccessibleName("Memory · 28 / 32 GB");
  await expect(id("tools-load-disk")).toHaveAccessibleName("Storage · 182 GB free");
  await expect(id("tools-row-location")).not.toContainText("%");
  await id("tools-row-location").click();
  await expect(id("tools-load-cpu")).toHaveCount(0);
  await expect(id("tools-row-location")).toContainText("Memory 88%");
  await page.reload();
  await expect(id("tools-row-location")).toContainText("Memory 88%");
});

test("the open tools panel keeps its rows and its action while the connection is away and Git is read again", async ({ page }) => {
  const back = Promise.withResolvers<void>();
  const read = Promise.withResolvers<void>();
  const info = { repo: true, branch: "main", dirty_files: 2, ahead: 0, behind: 0, has_upstream: true, has_remote: true, is_default_branch: true,
    ahead_of_default: 0, can_generate: true, can_create_pr: false, merging: false, busy: false };
  let drop: (() => Promise<void>) | undefined;
  await page.routeWebSocket("**/s1-dev/socket?*", async (route) => {
    const again = drop !== undefined;
    if (again) await back.promise;
    drop = () => route.close();
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op === "editor.list") route.send(JSON.stringify({ id, ok: true, result: [{ id: "cursor", kind: "cursor" }] }));
      else if (op === "git.action.info") void (again ? read.promise : Promise.resolve()).then(() => route.send(JSON.stringify({ id, ok: true, result: info })));
      else server.send(data);
    });
  });
  await openSeededThread(page);
  await page.getByTestId("tools-expand").click();
  const editor = page.getByTestId("tools-open-editor");
  const action = page.getByTestId("tools-git-action-primary");
  await expect(editor).toHaveText("Open in Cursor");
  await expect(action).toHaveText("Commit & push");
  await drop?.();
  await expect(editor).toBeDisabled();
  await expect(editor).toHaveText("Open in Cursor");
  back.resolve();
  await expect(editor).toBeEnabled();
  await expect(editor).toHaveText("Open in Cursor");
  await expect(action).toBeDisabled();
  await expect(action).toHaveText("Commit & push");
  read.resolve();
  await expect(action).toBeEnabled();
  await expect(action).toHaveText("Commit & push");
  await expect(page.getByTestId("tools-load-disk")).toBeVisible();
});

test("returning to a chat shows its action at once while Git is read again", async ({ page, baseURL }) => {
  let holding = false;
  const read = Promise.withResolvers<void>();
  await linkedPullRequest(page, baseURL ?? "", "mergeable", -1, {
    thread: { git_status: { branch: "rail", dirty_files: 2, ahead: 0, behind: 0, has_upstream: true, has_primary_remote: true, is_default_ref: false, ahead_of_default: 0 } },
    hold: (op) => op === "git.action.info" && holding ? read.promise : undefined,
    answer: (op) => op === "git.action.info" ? { repo: true, branch: "rail", dirty_files: 2, ahead: 0, behind: 0, has_upstream: true, has_remote: true,
      is_default_branch: false, ahead_of_default: 0, can_generate: true, can_create_pr: false, merging: false, busy: false } : undefined,
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("tools-expand").click();
  const action = id("tools-git-action-primary");
  await expect(action).toHaveText("Commit & push");
  await expect(action).toBeEnabled();
  await id("nav-new").click();
  await expect(id("tools-panel")).toHaveCount(0);
  holding = true;
  await id("sidebar").getByRole("button", { name: seededThread, exact: true }).click();
  await expect(action).toBeDisabled();
  await expect(action).toHaveText("Commit & push");
  read.resolve();
  await expect(action).toBeEnabled();
  await expect(action).toHaveText("Commit & push");
});

test("an edit made while Git is still being read brings no button with the earlier result", async ({ page }) => {
  await page.clock.install();
  const read = Promise.withResolvers<void>();
  const asked = Promise.withResolvers<void>();
  const clean = { repo: true, branch: "rail", dirty_files: 0, ahead: 0, behind: 0, has_upstream: true, has_remote: true, is_default_branch: false,
    ahead_of_default: 0, can_generate: true, can_create_pr: false, branch_pr_absent: true, merging: false, busy: false };
  let edited = false;
  let edit: (() => void) | undefined;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    let seq = 0;
    const status = (thread: { title: string; git_status?: object }) => thread.title === seededThread
      ? { ...thread, git_status: { ...thread.git_status, branch: "rail", dirty_files: edited ? 1 : 0, ahead: 0, behind: 0 } } : thread;
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.stream === "env") frame.seq = seq = Math.max(frame.seq, seq + 1);
      if (frame.event?.type === "thread_upserted") frame.event.thread = status(frame.event.thread);
      const seed = frame.result?.threads?.find((thread: { title: string }) => thread.title === seededThread);
      if (seed) {
        seq = frame.result.env_seq;
        frame.result.threads = frame.result.threads.map(status);
        edit = () => {
          edited = true;
          route.send(JSON.stringify({ stream: "env", seq: ++seq, event: { type: "thread_upserted", thread: status({ ...seed, updated_at: seed.updated_at + 1 }) } }));
        };
      }
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op !== "git.action.info") return server.send(data);
      const answer = () => route.send(JSON.stringify({ id, ok: true, result: edited ? { ...clean, dirty_files: 1 } : clean }));
      if (!edited) return answer();
      asked.resolve();
      void read.promise.then(answer);
    });
  });
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("tools-expand").click();
  await expect(id("tools-row-changes")).toBeVisible();
  await expect(id("tools-next")).toHaveCount(0);
  edit?.();
  await asked.promise;
  await page.clock.runFor(1000);
  await expect(id("tools-next")).toHaveCount(0);
  read.resolve();
  await expect.poll(async () => {
    await page.clock.runFor(100);
    return id("tools-next").allTextContents();
  }).toEqual(["Commit & push"]);
});

test("an issue in Linked items appears as soon as that issue is ready", async ({ page }) => {
  const timestamp = new Date().toISOString();
  const held = Promise.withResolvers<() => void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { op, id, params } = JSON.parse(String(data));
      if (op !== "thread.issue.get") return server.send(data);
      const answer = () => route.send(JSON.stringify({ id, ok: true, result: {
        display_key: `#${params.key}`, title: `Loaded issue ${params.key}`, state: { category: "open", name: "Open" },
        author: "reporter", assignees: [], labels: [], updated_at: timestamp, comment_count: 2,
        states: [], can_set_state: false, created_at: timestamp, body: "", comments: [], comments_truncated: false, linked_pull_requests: [],
      } }));
      if (params.key === "1") held.resolve(answer);
      else answer();
    });
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      const rows = frame.result?.threads ?? (frame.event?.type === "thread_upserted" ? [frame.event.thread] : []);
      for (const row of rows) row.issues = ["1", "2"].map((key) => ({
        tracker: "github", host: "github.com", scope: "example/repo", key, project_id: row.project_id, linked_at: timestamp,
        url: `https://github.com/example/repo/issues/${key}`, display_key: `#${key}`, title: `Issue ${key}`,
      }));
      route.send(JSON.stringify(frame));
    });
  });
  await openSeededThread(page);
  await page.getByTestId("thread-issue-chip").click();
  const release = await held.promise;
  const links = page.getByTestId("linked-items");
  await expect(links).toContainText("Loaded issue 2");
  await expect(links).not.toContainText("Loaded issue 1");
  release();
  await expect(links).toContainText("Loaded issue 1");
});

test("the terminal opens before listing or creating a shell and keeps early input", async ({ page }) => {
  const list = Promise.withResolvers<() => void>();
  const open = Promise.withResolvers<() => void>();
  const written = Promise.withResolvers<string>();
  const terminal = { terminal_id: "term_new", thread_id: "", cwd: "/checkout" };
  const operations: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (!op?.startsWith("terminal.")) return server.send(data);
      operations.push(op);
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "terminal.list") list.resolve(() => send([]));
      else if (op === "terminal.open") {
        terminal.thread_id = params.thread_id;
        open.resolve(() => send(terminal));
      } else if (op === "terminal.attach") send({ terminal, start: 0, data: "Ready" });
      else {
        if (op === "terminal.write") written.resolve(params.terminal_id + "/" + params.data);
        send({});
      }
    });
  });
  await openSeededThread(page);
  await page.getByTestId("details-terminal").click();
  const listed = await list.promise;
  const view = page.getByTestId("terminal-view");
  await expect(view).toBeVisible();
  listed();
  const opened = await open.promise;
  await page.keyboard.press("x");
  await page.keyboard.press("Control+b");
  await page.keyboard.press("ControlOrMeta+j");
  await expect(view).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+j");
  await expect(view).toBeVisible();
  expect(operations).toEqual(["terminal.list", "terminal.open"]);
  opened();
  await expect(view).toContainText("Ready");
  expect(await written.promise).toBe("term_new/x\u0002");
  expect(operations.filter((op) => op === "terminal.attach")).toHaveLength(1);
});

test("going back to a terminal shows its last screen before the daemon answers", async ({ page }) => {
  const terminals = new Map<string, object>();
  const late: (() => void)[] = [];
  let slow = false;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (!op?.startsWith("terminal.")) return server.send(data);
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "terminal.list") return send([]);
      if (op === "terminal.open") {
        const terminal_id = `term_${terminals.size + 1}`;
        terminals.set(terminal_id, { terminal_id, thread_id: params.thread_id, cwd: "/checkout" });
        return send(terminals.get(terminal_id));
      }
      if (op !== "terminal.attach") return send({});
      const answer = () => send({ terminal: terminals.get(params.terminal_id), start: 0, data: `Screen of ${params.terminal_id}` });
      if (slow) late.push(answer);
      else answer();
    });
  });
  await openSeededThread(page);
  await page.getByTestId("details-terminal").click();
  const view = page.getByTestId("terminal-view");
  await expect(view).toContainText("Screen of term_1");
  await page.getByTestId("workbench-add-trigger").click();
  await page.getByTestId("add-terminal").click();
  await expect(view).toContainText("Screen of term_2");
  slow = true;
  await page.getByTestId(/^tab-terminal-/).first().click();
  await expect(view).toHaveCount(1);
  await expect(view).toContainText("Screen of term_1");
  await expect.poll(() => late.length).toBe(1);
  late.forEach((answer) => answer());
  await expect(view).toContainText("Screen of term_1");
});

test("closing a pending terminal keeps the next tab selected and releases the late shell", async ({ page }) => {
  const open = Promise.withResolvers<() => void>();
  const close = Promise.withResolvers<string>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "terminal.open") open.resolve(() => send({ terminal_id: "term_late", thread_id: params.thread_id, cwd: "/checkout" }));
      else if (op === "terminal.close") {
        close.resolve(params.terminal_id);
        send({});
      } else server.send(data);
    });
  });
  await openSeededThread(page);
  await page.getByTestId("details-files").click();
  await page.getByTestId("workbench-add-trigger").click();
  await page.getByTestId("add-terminal").click();
  const opened = await open.promise;
  await expect(page.getByTestId("terminal-panel")).toBeVisible();
  await page.getByTestId(/^tab-terminal-/).first().hover();
  await page.getByTestId(/^tab-terminal-.*-close$/).click();
  await expect(page.getByTestId("tab-files")).toHaveAttribute("aria-selected", "true");
  opened();
  expect(await close.promise).toBe("term_late");
  await expect(page.getByTestId("terminal-panel")).toHaveCount(0);
});

test("returning to an existing terminal opens its panel before reattachment", async ({ page }) => {
  let listings = 0;
  let attached = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    const terminal = { terminal_id: "term_slow", thread_id: "", cwd: "/checkout" };
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "terminal.list") {
        terminal.thread_id = params.thread_id;
        if (++listings === 1) send([terminal]);
      } else if (op === "terminal.attach") {
        if (++attached === 1) send({ terminal, start: 0, data: "Ready" });
      } else if (op === "terminal.detach" || op === "terminal.resize") send({});
      else server.send(data);
    });
  });
  await openSeededThread(page);
  const toggle = () => page.keyboard.press("ControlOrMeta+j");
  const panel = page.getByTestId("terminal-panel");
  await toggle();
  await expect(panel).toBeVisible();
  await toggle();
  await expect(panel).toHaveCount(0);
  await toggle();
  await expect(panel).toBeVisible();
  expect(listings).toBe(1);
});

test("a terminal reattaches once per connection with its last cursor", async ({ page }) => {
  const attached: (number | null)[] = [];
  const terminal = { terminal_id: "term_resume", thread_id: "", cwd: "/checkout" };
  const first = Promise.withResolvers<() => Promise<void>>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "terminal.list") {
        terminal.thread_id = params.thread_id;
        send([terminal]);
      } else if (op === "terminal.attach") {
        attached.push(params.after ?? null);
        const start = params.after ?? 0;
        send({ terminal, start, data: start === 0 ? "ready" : " again" });
        first.resolve(() => route.close());
      } else if (op === "terminal.resize" || op === "terminal.detach") send({});
      else server.send(data);
    });
  });
  await openSeededThread(page);
  await page.keyboard.press("ControlOrMeta+j");
  const terminalView = page.getByTestId("terminal-view");
  const disconnect = await first.promise;
  await expect(terminalView).toContainText("ready");
  await disconnect();
  await expect(terminalView).toContainText("again");
  expect(attached).toEqual([null, 5]);
});

test("a late terminal snapshot from the previous panel cannot replace the reopened panel", async ({ page }) => {
  const first = Promise.withResolvers<() => void>();
  const newer = Promise.withResolvers<() => void>();
  const terminal = { terminal_id: "term_late", thread_id: "", cwd: "/checkout" };
  let attempts = 0;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "terminal.list") {
        terminal.thread_id = params.thread_id;
        send([terminal]);
      } else if (op === "terminal.attach") {
        if (++attempts === 1) first.resolve(() => send({ terminal, start: 0, data: "outdated snapshot", reset: true }));
        else {
          send({ terminal, start: 0, data: "current", reset: true });
          newer.resolve(() => route.send(JSON.stringify({ stream: "terminal:term_late", seq: 31, event: { type: "output", data: " live" } })));
        }
      } else if (op === "terminal.detach" || op === "terminal.resize") send({});
      else server.send(data);
    });
  });
  await openSeededThread(page);
  const toggle = () => page.keyboard.press("ControlOrMeta+j");
  await toggle();
  const late = await first.promise;
  await toggle();
  await expect(page.getByTestId("terminal-panel")).toHaveCount(0);
  await toggle();
  const view = page.getByTestId("terminal-view");
  const update = await newer.promise;
  await expect(view).toContainText("current");
  late();
  update();
  await expect(view).toContainText("live");
  await expect(view).toContainText("current");
  await expect(view).not.toContainText("outdated");
});

test("a label keeps one baseline beside its icon in every language", async ({ page }) => {
  const id = (name: string) => page.getByTestId(name);
  const rows = ["nav-new", "nav-search", "nav-review", "tools-row-changes", "tools-row-files", "tools-row-terminal"];
  const baselines = async () => Object.fromEntries(await Promise.all(rows.map(async (name) => [name, await id(name).evaluate((row) => {
    const icon = row.querySelector("img")!.parentElement!.getBoundingClientRect();
    const run = row.querySelector(".nsh-run")!;
    const probe = document.createElement("span");
    probe.style.cssText = "display:inline-block;width:0;height:0";
    run.prepend(probe);
    const baseline = probe.getBoundingClientRect().bottom;
    probe.remove();
    return baseline - (icon.top + icon.bottom) / 2;
  })])));
  const read = async (locale: string, label: string) => {
    await page.addInitScript((lang) => localStorage.setItem("nsh:dev.s1code.app:locale", lang), locale);
    await openSeededThread(page);
    await expect(id("nav-search")).toHaveText(label);
    await expect(id("tools-expand").or(id("tools-collapse"))).toBeVisible();
    if (await id("tools-expand").isVisible()) await id("tools-expand").click();
    await expect(id("tools-panel")).toBeVisible();
    await expect.poll(async () => new Set(Object.values(await baselines())).size).toBeLessThanOrEqual(2);
    return baselines();
  };
  const english = await read("en", "Search");
  await expect.poll(() => read("zh-CN", "搜索")).toEqual(english);
});

test("a short tools panel fades only its hidden end and leaves the scroll bar unfaded", async ({ page }) => {
  await openSeededThread(page);
  await page.setViewportSize({ width: 1200, height: 220 });
  const id = (name: string) => page.getByTestId(name);
  await id("tools-expand").click();
  const scroll = id("tools-scroll");
  await expect(scroll).toBeVisible();
  const state = () => scroll.evaluate((node) => {
    const all = [node, ...node.querySelectorAll("*")];
    const box = all.find((entry) => entry.scrollHeight > entry.clientHeight + 1 && getComputedStyle(entry).overflowY !== "visible");
    const masked = all.find((entry) => getComputedStyle(entry).maskImage !== "none");
    const alphas = masked ? [...getComputedStyle(masked).maskImage.matchAll(/rgba?\(([^)]*)\)/g)].map(([, inner]) => Number(inner.split(",")[3] ?? 1)) : [];
    const strength = (alpha: number | undefined) => alpha === undefined ? 0 : Math.round((1 - alpha) * 100) / 100;
    return { hidden: box ? box.scrollHeight - box.clientHeight : 0, scrollMasked: getComputedStyle(node).maskImage !== "none", start: strength(alphas[0]), end: strength(alphas.at(-1)) };
  });
  await expect.poll(async () => (await state()).hidden).toBeGreaterThan(24);
  await expect.poll(state).toMatchObject({ scrollMasked: false, start: 0, end: 1 });
  await scroll.hover();
  await page.mouse.wheel(0, 2000);
  await expect.poll(state).toMatchObject({ scrollMasked: false, start: 1, end: 0 });
});
