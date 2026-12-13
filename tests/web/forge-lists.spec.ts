import { expect, test, type WebSocketRoute } from "@playwright/test";
import { call } from "./daemon";

test("Review shows checks, opens peer tabs, and renders a paged PR diff", async ({ page, baseURL }) => {
  const env = await call<{ projects: { project_id: string; name: string }[] }>(baseURL ?? "", "env.subscribe");
  const project = env.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const timestamp = new Date().toISOString();
  const repository = { project_id: project.project_id, project_name: project.name, host: "github.com", name: "example/repo" };
  const snapshots = ["Short checks list", "Long checks list"].map((title) => ({
    title, state: "open", is_draft: false, base_branch: "main", head_branch: "feature", updated_at: timestamp,
    synced_at: timestamp, checks_state: "passing",
  }));
  const issueUrl = "https://github.com/example/repo/issues/3";
  const issue = { display_key: "#3", title: "Review a linked pull request", state: { category: "open", name: "Open" },
    author: "reporter", assignees: ["maintainer"], labels: ["bug"], updated_at: timestamp, comment_count: 1 };
  const changes = [
    "diff --git a/large.txt b/large.txt",
    "new file mode 100644",
    "index 0000000..1111111",
    "--- /dev/null",
    "+++ b/large.txt",
    "@@ -0,0 +1,4308 @@",
    ...Array.from({ length: 4308 }, (_, index) => `+large change ${index + 1}`),
    "",
  ].join("\n");
  const pages = new Map(Array.from({ length: Math.ceil(changes.length / 32000) }, (_, index) => [
    index === 0 ? undefined : `diff:${32000 * index}`,
    { patch: changes.slice(index * 32000, (index + 1) * 32000), next_cursor: (index + 1) * 32000 < changes.length ? `diff:${(index + 1) * 32000}` : undefined },
  ]));
  const requestedCursors: (string | undefined)[] = [];
  let connection: WebSocketRoute | undefined;
  let afterReconnect = false;
  let guideWritten = false;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    connection = route;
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
      } else if (op === "sourceControl.list" && params.filters.kind === "issues") {
        const entries = [{ repository, item: { kind: "issue", value: {
          number: 3, key: { tracker: "github", host: repository.host, scope: repository.name, key: "3" },
          url: issueUrl, summary: issue, created_at: timestamp,
        } } }];
        const repositories = [repository, { ...repository, project_id: "other-host", host: "github.example.com" }];
        route.send(JSON.stringify({ id, ok: true, result: { project_count: 2, repositories, entries, failures: [], next_cursors: {} } }));
      } else if (op === "sourceControl.issue.get") {
        const result = { ...issue, states: [], can_set_state: false, created_at: timestamp, body: "An issue to review.",
          comments: [{ id: "comment-1", author: "reporter", body: "One observation", created_at: timestamp }], comments_truncated: false,
          linked_pull_requests: [{ url: "https://github.com/example/repo/pull/1", title: "Short checks list", state: "open", closes_issue: true }] };
        route.send(JSON.stringify({ id, ok: true, result }));
      } else if (op === "sourceControl.pullRequest.reviewGuide" || op === "sourceControl.pullRequest.generateReviewGuide") {
        const head = "a".repeat(40);
        const target = params;
        if (op.endsWith("generateReviewGuide")) guideWritten = true;
        const guide = guideWritten ? {
          head_sha: head, agent_id: "fake", model_id: "fake-text", generated_at: 100,
          stops: [
            { title: "Inspect the last section", summary: "", questions: [], files: [], notes: [],
              excerpts: [{ path: "large.txt", side: "new", start: 4211, end: 4211, lines: ["large change 4211"], caption: "" }] },
            { title: "Check the boundary", summary: "", questions: [], files: [], notes: [], excerpts: [] },
          ],
        } : null;
        const run = guideWritten ? null : { target, head_sha: head, status: "failed", started_at: 1, failure: "generation" };
        route.send(JSON.stringify({ id, ok: true, result: { guide, run, current_head_sha: head, can_generate: true } }));
      } else if (op === "sourceControl.pullRequest.get") {
        const number = params.target.number;
        const checks = Array.from({ length: number === 1 ? 1 : 8 }, (_, index) => ({ name: `Check ${index + 1}`, status: "success" }));
        const patch = params.tab === "changes" ? pages.get(params.cursor ?? undefined) : undefined;
        if (params.tab === "changes") requestedCursors.push(params.cursor ?? undefined);
        const snapshot = afterReconnect ? { ...snapshots[number - 1], title: "Reloaded pull request" } : snapshots[number - 1];
        const result = { snapshot, checks, merge_methods: [], can_mark_ready: false, commits: [], reviews: [],
          head_sha: "a".repeat(40), body: "A related [pull request](https://github.com/example/repo/pull/2).", ...patch };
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
  await page.keyboard.press("Escape");
  await expect(popover).toHaveCount(0);

  await page.getByRole("button", { name: "Short checks list", exact: true }).click();
  const detail = page.getByTestId("forge-detail");
  await detail.getByText("pull request", { exact: true }).click();
  await expect(page.getByTestId("review-tab-pullRequests-1")).toBeVisible();
  await expect(page.getByTestId("review-tab-pullRequests-2")).toBeVisible();
  await expect(detail.getByTestId("pr-title")).toHaveText("Long checks list");
  await detail.getByTestId("pr-tab-code").click();
  await expect(detail.getByTestId("pr-changes")).toContainText("large change 1");
  await detail.getByTestId("pr-code-files").click();
  await expect(detail.getByRole("button", { name: "large.txt", exact: true })).toBeVisible();
  expect(requestedCursors).toEqual([...pages.keys()]);

  await page.getByTestId("review-tab-pullRequests-2").click({ button: "right" });
  await page.getByText("Close others", { exact: true }).click();
  await expect(page.getByTestId("review-tab-pullRequests-1")).toHaveCount(0);
  await expect(detail.getByTestId("pr-tab-code")).toBeVisible();
  await page.getByTestId("review-issues").click();
  await expect(page.getByTestId("forge-page-issues").getByTestId("forge-host")).toBeVisible();
  await page.getByRole("button", { name: issue.title, exact: true }).click();
  await expect(detail.getByTestId("issue-description")).toHaveText("An issue to review.");
  await expect(detail.getByText("One observation", { exact: true })).toBeVisible();
  await detail.getByRole("button", { name: "Short checks list", exact: true }).click();
  await expect(page.getByTestId("review-tab-issues-3")).toBeVisible();
  await expect(page.getByTestId("review-tab-pullRequests-1")).toBeVisible();
  await expect(detail.getByTestId("pr-title")).toHaveText("Short checks list");
  afterReconnect = true;
  await connection?.close({ code: 1001 });
  await expect(detail.getByTestId("pr-title")).toHaveText("Reloaded pull request", { timeout: 15000 });
  await expect(page.getByTestId("review-tab-issues-3")).toBeVisible();
  const enableGuides = async (enabled: boolean) => {
    expect((await call(baseURL ?? "", "settings.update", { review_guides_enabled: enabled })).ok).toBe(true);
  };
  await expect(detail.getByTestId("pr-tab-guide")).toHaveCount(0);
  await enableGuides(true);
  try {
    await detail.getByTestId("pr-tab-guide").click();
    await expect(page.getByTestId("forge-page-pullRequests")).not.toBeVisible();
    await expect(detail.getByTestId("pr-guide-write")).toHaveText("Try again");
    await detail.getByTestId("pr-guide-write").click();
    await expect(detail.getByTestId("pr-guide-excerpt")).toContainText("large change 4211");
    await page.keyboard.press("j");
    await expect(detail.getByTestId("pr-guide-stop")).toContainText("Check the boundary");
    await page.keyboard.press("k");
    await detail.getByTestId("pr-guide-excerpt").click();
    await expect(detail.getByTestId("pr-guide-location")).toHaveText("large.txt:4211");
    await expect(detail.getByTestId("pr-changes")).toContainText("large change 4211");
    await detail.getByTestId("pr-tab-guide").click();
    await expect(detail.getByTestId("pr-guide-excerpt")).toBeVisible();
  } finally {
    await enableGuides(false);
  }
  await expect(detail.getByTestId("pr-tab-guide")).toHaveCount(0);
  await expect(detail.getByTestId("pr-description")).toBeVisible();
});

test("GitHub pages read daemon workspaces in the browser", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await page.getByTestId("nav-review").click();
  await expect(page.getByTestId("forge-page-pullRequests")).toBeVisible();
  await page.getByTestId("review-issues").click();
  await expect(page.getByTestId("forge-empty-trackers")).toHaveText(/No trackers to read/);
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await expect(page.getByTestId("review-page")).toHaveCount(0);

  await page.getByTestId("nav-search").click();
  const palette = page.getByTestId("search-dialog");
  await palette.getByPlaceholder("Search chats, workspaces and actions…").fill("Issues");
  await palette.getByText("Issues", { exact: true }).click();
  await expect(page.getByTestId("forge-page-issues")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+BracketLeft");
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await expect(page.getByTestId("review-page")).toHaveCount(0);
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
