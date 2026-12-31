import { expect, test, type Locator, type Page } from "@playwright/test";
import { openSeededThread } from "./checkout";

type Reply = (result: unknown) => void;
type Fail = (code: string) => void;
type HistoryRequest = { cursor: string | null; reply: Reply; fail: Fail };

const pageSize = 40;
const total = 45;

function commit(index: number) {
  return {
    sha: `${String(index).padStart(4, "0")}`.repeat(10),
    short: `c${index}`,
    subject: `Graph commit ${index}`,
    author: "Graph Spec",
    time_ms: Date.now() - index * 3_600_000,
    message: `Graph commit ${index}`,
    parents: index + 1 < total ? [`${String(index + 1).padStart(4, "0")}`.repeat(10)] : [],
    refs: index === 3 ? [{ name: "v0.1.0", kind: "tag", current: false }] : [],
    threads: [],
    pull_requests: [],
    sync: index === 0 ? "outgoing" : null,
  };
}

function historyPage(cursor: string | null) {
  const offset = cursor ? Number(cursor.split(":")[0]) : 0;
  const end = Math.min(total, offset + pageSize);
  return {
    repo: true, branch: "graph-spec", head: commit(0).sha, upstream: null, ahead: 1, behind: 0, dirty_files: 0,
    commits: Array.from({ length: end - offset }, (_, index) => commit(offset + index)),
    next: end < total ? `${end}:spec` : null, reset: false, limited: false,
  };
}

async function routeHistory(page: Page, handle: (request: HistoryRequest) => void) {
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const request = JSON.parse(String(data));
      if (request.op !== "git.history") return server.send(data);
      handle({
        cursor: request.params.cursor ?? null,
        reply: (result) => route.send(JSON.stringify({ id: request.id, ok: true, result })),
        fail: (code) => route.send(JSON.stringify({ id: request.id, ok: false, error: { code } })),
      });
    });
  });
}

async function openGraph(page: Page) {
  await openSeededThread(page);
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-history").click();
  return page.getByTestId("history-panel");
}

async function scrollToEnd(row: Locator) {
  return row.evaluate((element) => {
    for (let parent = element.parentElement; parent; parent = parent.parentElement) {
      if (parent.scrollHeight > parent.clientHeight && ["auto", "scroll"].includes(getComputedStyle(parent).overflowY)) {
        parent.scrollTop = parent.scrollHeight;
        return parent.scrollTop;
      }
    }
    throw new Error("No scrolling ancestor");
  });
}

test("a refresh keeps every loaded page and the expanded commit in place", async ({ page }) => {
  const cursors: (string | null)[] = [];
  const held: HistoryRequest[] = [];
  let hold = false;
  await routeHistory(page, (request) => {
    cursors.push(request.cursor);
    if (hold) held.push(request);
    else request.reply(historyPage(request.cursor));
  });
  const graph = await openGraph(page);
  const row = (index: number) => graph.getByTestId(`history-commit-c${index}`);
  await expect(row(0)).toBeVisible();
  await expect(graph.getByTestId("history-chip-tag:v0.1.0")).toBeVisible();

  await row(0).click();
  await expect(graph.getByTestId("history-detail")).toContainText("Not pushed");
  await expect(graph.getByTestId("history-copy-sha")).toBeVisible();

  await scrollToEnd(row(1));
  await expect(row(total - 1)).toBeAttached();
  await expect(graph.getByTestId("history-end")).toHaveText("Beginning of history");
  const before = cursors.length;

  hold = true;
  await graph.getByTestId("history-refresh").click();
  await expect.poll(() => held.length).toBeGreaterThan(0);
  expect(held.every((request) => request.cursor === null)).toBe(true);
  await expect(row(total - 1)).toBeAttached();
  hold = false;
  for (const request of held.splice(0)) request.reply(historyPage(request.cursor));
  await expect.poll(() => cursors.slice(before)).toContain(`${pageSize}:spec`);
  await expect(row(total - 1)).toBeAttached();
  await expect(graph.getByTestId("history-detail")).toBeAttached();
});

test("the graph comes back to the commit it was left at", async ({ page }) => {
  await routeHistory(page, (request) => request.reply(historyPage(request.cursor)));
  const graph = await openGraph(page);
  const row = (index: number) => graph.getByTestId(`history-commit-c${index}`).filter({ visible: true });
  await expect(row(0)).toBeVisible();
  await graph.hover();
  await page.mouse.wheel(0, 400);
  await expect(row(0)).not.toBeInViewport();
  await expect(row(20)).toBeInViewport();
  let left = 0;
  await expect.poll(async () => {
    const last = left;
    left = (await row(20).boundingBox())!.y;
    return Math.abs(left - last);
  }).toBeLessThan(1);
  await page.getByTestId("close-workbench").click();
  await expect(graph).toHaveCount(0);
  await page.getByTestId("toggle-workbench").click();
  await expect.poll(async () => Math.abs((await row(20).boundingBox())!.y - left)).toBeLessThan(1);
});

test("a first-load failure offers Retry and a failed refresh keeps the graph marked stale", async ({ page }) => {
  let failNext = true;
  await routeHistory(page, (request) => {
    if (failNext) return request.fail("internal");
    request.reply(historyPage(request.cursor));
  });
  const graph = await openGraph(page);
  await expect(graph.getByTestId("history-failed")).toBeVisible();
  await expect(graph.getByTestId("history-commit-c0")).toHaveCount(0);

  failNext = false;
  await graph.getByTestId("history-failed-retry").click();
  await expect(graph.getByTestId("history-commit-c0")).toBeVisible();
  await expect(graph.getByTestId("history-failed")).toHaveCount(0);

  failNext = true;
  await graph.getByTestId("history-refresh").click();
  await expect(graph.getByTestId("history-refresh")).toHaveAccessibleDescription("Couldn’t refresh");
  await expect(graph.getByTestId("history-commit-c0")).toBeVisible();
  await expect(graph.getByTestId("history-failed")).toHaveCount(0);

  failNext = false;
  await graph.getByTestId("history-refresh").click();
  await expect(graph.getByTestId("history-refresh")).toHaveAccessibleDescription("");
});

test("the header comes from the chat's Git status while the first page loads", async ({ page }) => {
  const held: HistoryRequest[] = [];
  await routeHistory(page, (request) => held.push(request));
  const graph = await openGraph(page);
  await expect(graph.getByTestId("history-skeleton")).toBeVisible();
  await expect(graph.getByTestId("history-branch")).not.toHaveText("");
  await expect(graph.getByTestId("history-branch")).not.toHaveText("Commit graph");
  for (const request of held.splice(0)) request.reply(historyPage(request.cursor));
  await expect(graph.getByTestId("history-commit-c0")).toBeVisible();
  await expect(graph.getByTestId("history-skeleton")).toHaveCount(0);
});
