import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test, type WebSocketRoute } from "@playwright/test";
import { activeThread } from "./checkout";
import { call } from "./daemon";

test("thread tools separate summaries and workbench navigation", async ({ page }) => {
  await page.goto("/");
  const id = (name: string) => page.getByTestId(name);
  await expect(id("details-card")).toBeVisible();
  await expect(id("details-card")).toHaveCSS("width", "36px");
  await expect(id("toggle-details")).toHaveCount(0);
  await id("details-changes").hover();
  await expect(page.getByTestId("hint-text")).toHaveText("Changes");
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
  expect(await id("details-card").boundingBox()).toEqual(rail);
  await id("details-location").click();
  await expect(id("environment-summary")).toBeVisible();
  await id("thread-title").click();
  await expect(id("environment-summary")).toHaveCount(0);
  await id("details-files").click();
  await expect(id("files-panel")).toBeVisible();
  await expect(id("details-card")).toHaveCount(0);
  const bounds = await id("workbench").boundingBox();
  await id("toggle-details").click();
  await id("details-changes").click();
  await expect(id("changes-summary")).toBeVisible();
  expect(await id("workbench").boundingBox()).toEqual(bounds);
  await page.keyboard.press("Escape");
  await expect(id("details-panel")).toHaveCount(0);
  await expect(id("details-card")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(id("details-card")).toHaveCount(0);
  await expect(id("files-panel")).toBeVisible();
  await id("toggle-details").click();
  await id("tab-files").click();
  await expect(id("details-card")).toHaveCount(0);
  await id("close-workbench").click();
  await expect(id("details-card")).toBeVisible();
  await expect(id("details-panel")).toHaveCount(0);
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
  expect((await center("details-card")).x).toBeCloseTo((await center("toggle-workbench")).x, 0);
  const expand = await center("tools-expand");
  await id("tools-expand").click();
  await expect(id("tools-panel")).toBeVisible();
  expect(await center("tools-collapse")).toEqual(expand);
  await id("tools-row-changes").click();
  await expect(id("tools-open-changes").getByTestId("changes-summary")).toBeVisible();
  await id("thread-title").click();
  await expect(id("tools-panel")).toBeVisible();
  await page.reload();
  await expect(id("tools-panel")).toBeVisible();
  await id("tools-collapse").click();
  await expect(id("details-card")).toBeVisible();
});

test("an open changes summary keeps its files while Git refreshes", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  let hold = false;
  const held: (() => void)[] = [];
  const requested = Promise.withResolvers<void>();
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
  await page.goto("/");
  const id = (name: string) => page.getByTestId(name);
  const { threadId, root } = await activeThread(page, origin);
  const fixture = await mkdtemp(join(root, "s1-tools-refresh-"));
  const refresh = async () => expect((await call(origin, "git.status.refresh", { thread_id: threadId })).ok).toBe(true);
  try {
    await writeFile(join(fixture, "first.txt"), "first\n", { flag: "wx" });
    await refresh();
    await id("details-changes").click();
    const summary = id("changes-summary");
    await expect(summary).toContainText("first.txt");
    hold = true;
    await writeFile(join(fixture, "second.txt"), "second\n", { flag: "wx" });
    await refresh();
    await requested.promise;
    await expect(summary).toContainText("first.txt");
    await expect(summary).not.toContainText("Loading diff");
    hold = false;
    for (const send of held.splice(0)) send();
    await expect(summary).toContainText("second.txt");
  } finally {
    await rm(fixture, { recursive: true, force: true });
  }
});

test("a hidden rail stays hidden after temporary recall on a narrow screen", async ({ page }) => {
  await page.setViewportSize({ width: 414, height: 810 });
  await page.addInitScript(() => localStorage.setItem("nsh:dev.s1code.app:locale", "zh-CN"));
  await page.goto("/");
  const id = (name: string) => page.getByTestId(name);
  await id("details-links").click();
  await expect(id("details-panel")).toBeVisible();
  expect((await id("details-panel").boundingBox())?.y).toBeGreaterThan(200);
  await page.keyboard.press("Escape");
  await expect(id("details-panel")).toHaveCount(0);
  await expect(id("toggle-details")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+Shift+KeyB");
  await expect(id("details-card")).toHaveCount(0);
  await expect(id("toggle-details")).toBeVisible();
  await id("toggle-workbench").click();
  await expect(id("workbench-launcher")).toBeVisible();
  await id("toggle-details").click();
  await id("details-files").click();
  await expect(id("files-panel")).toBeVisible();
  await id("close-workbench").click();
  await expect(id("workbench")).toHaveCount(0);
  await expect(id("details-card")).toHaveCount(0);
  await page.reload();
  await expect(id("thread-title")).toBeVisible();
  await expect(id("details-card")).toHaveCount(0);
  await id("open-drawer").click();
  await expect(id("nav-review")).toHaveText("审阅");
  await id("nav-review").click();
  await expect(id("forge-page-pullRequests")).toBeVisible();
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
  await page.getByTestId("sidebar").locator('[data-testid^="thread-issues-"]').first().hover();
  await expect(page.getByText(/example\/repo.*3 小时.*7 条评论/)).toBeVisible();
  await page.getByTestId("thread-issue-chip").click();
  const links = page.getByTestId("linked-items");
  await expect(links).toContainText("由你关联");
  relinked = true;
  await socket?.close({ code: 1001 });
  await expect(links).toContainText("由 Agent 关联", { timeout: 15000 });
  await expect(links).not.toContainText("由你关联");
});
