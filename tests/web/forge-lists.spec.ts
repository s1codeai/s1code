import { expect, test } from "@playwright/test";
import { call } from "./daemon";

test("PR checks fit short lists and scroll longer lists at 190 pixels", async ({ page, baseURL }) => {
  const env = await call<{ projects: { project_id: string; name: string }[] }>(baseURL ?? "", "env.subscribe");
  const project = env.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const timestamp = new Date().toISOString();
  const repository = { project_id: project.project_id, project_name: project.name, host: "github.com", name: "example/repo" };
  const snapshots = ["Short checks list", "Long checks list"].map((title) => ({
    title, state: "open", is_draft: false, base_branch: "main", head_branch: "feature", updated_at: timestamp,
    synced_at: timestamp, checks_state: "passing",
  }));
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op === "sourceControl.list" && params.filters.kind === "pull_requests") {
        const entries = snapshots.map((snapshot, index) => ({ repository, item: {
          kind: "pull_request", value: {
            identity: { host: repository.host, repository: repository.name, number: index + 1, url: `https://github.com/example/repo/pull/${index + 1}` },
            snapshot, requested_viewer: false, created_at: timestamp, labels: [],
          },
        } }));
        route.send(JSON.stringify({ id, ok: true, result: { project_count: 1, repositories: [repository], entries, failures: [], next_cursors: {} } }));
      } else if (op === "sourceControl.pullRequest.get") {
        const number = params.target.number;
        const checks = Array.from({ length: number === 1 ? 1 : 8 }, (_, index) => ({ name: `Check ${index + 1}`, status: "success" }));
        const result = { snapshot: snapshots[number - 1], checks, merge_methods: [], can_mark_ready: false, commits: [], reviews: [] };
        route.send(JSON.stringify({ id, ok: true, result }));
      } else {
        server.send(data);
      }
    });
  });
  await page.goto("/");
  await page.getByTestId("nav-search").click();
  const palette = page.getByTestId("search-dialog");
  await palette.getByPlaceholder("Search chats, workspaces and actions…").fill("Pull requests");
  await palette.getByText("Pull requests", { exact: true }).click();
  const popover = page.getByTestId("forge-checks-popover");
  const openChecks = (title: string) => page.getByTestId("forge-row")
    .filter({ has: page.getByRole("button", { name: title, exact: true }) }).getByTestId("forge-row-checks").click();
  await openChecks("Short checks list");
  await expect(popover.getByText("Check 1", { exact: true })).toBeVisible();
  expect((await popover.boundingBox())!.height).toBeLessThan(190);
  await page.keyboard.press("Escape");
  await expect(popover).toHaveCount(0);
  await openChecks("Long checks list");
  const last = popover.getByText("Check 8", { exact: true });
  await expect(last).toBeAttached();
  expect((await popover.boundingBox())!.height).toBeCloseTo(190, 0);
  await expect(last).not.toBeInViewport();
  await last.scrollIntoViewIfNeeded();
  await expect(last).toBeInViewport();
});

test("GitHub pages read daemon workspaces in the browser", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await page.getByTestId("nav-search").click();
  const palette = page.getByTestId("search-dialog");
  await palette.getByPlaceholder("Search chats, workspaces and actions…").fill("Issues");
  await palette.getByText("Issues", { exact: true }).click();
  await expect(page.getByTestId("forge-page-issues")).toBeVisible();
  await expect(page.getByTestId("forge-empty-trackers")).toHaveText(/No trackers to read/);
  await page.getByTestId("forge-back").click();
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await expect(page.getByTestId("forge-page-issues")).toHaveCount(0);
});

test("linked items belong to the current chat and survive reload", async ({ page }) => {
  const id = (name: string) => page.getByTestId(name);
  const row = id("sidebar").getByRole("button", { name: "Fix the workspace sidebar hover and context menu", exact: true });
  await page.goto("/");
  await row.click();
  await expect(id("thread-title")).toContainText("Fix the workspace sidebar");
  await id("nav-search").click();
  const palette = id("search-dialog");
  await palette.getByPlaceholder("Search chats, workspaces and actions…").fill("Linked items");
  await palette.getByText("Linked items", { exact: true }).click();
  await expect(id("linked-items-empty")).toBeVisible();
  await id("linked-add-issue").click();
  await expect(id("thread-issue-dialog")).toBeVisible();
  await id("dialog-close").click();
  await expect(id("thread-issue-dialog")).toHaveCount(0);
  await page.reload();
  await expect(id("linked-items-empty")).toBeVisible();
  await id("linked-add-pr").click();
  await expect(id("thread-pr-dialog")).toBeVisible();
  await id("dialog-close").click();
  await expect(id("thread-pr-dialog")).toHaveCount(0);
  await id("nav-new").click();
  await expect(id("new-input")).toBeVisible();
  await expect(id("linked-items")).toHaveCount(0);
  await row.click({ button: "right" });
  await id("thread-menu-linked").click();
  await expect(id("thread-title")).toContainText("Fix the workspace sidebar");
  await expect(id("linked-items-empty")).toBeVisible();
  await expect(id("tab-linked")).toHaveCount(1);
  await id("workbench-add-trigger").click();
  await id("add-changes").click();
  await expect(id("diff-panel")).toBeVisible();
  const child = id("sidebar").getByRole("button", { name: "Verify sidebar interactions", exact: true });
  await child.click({ button: "right" });
  await id("thread-menu-linked").click();
  await expect(id("thread-title")).toContainText("Verify sidebar");
  await expect(id("linked-items-empty")).toBeVisible();
  await expect(id("tab-changes")).toHaveCount(0);
  await row.click();
  await expect(id("diff-panel")).toBeVisible();
  await expect(id("tab-linked")).toHaveCount(1);
});
