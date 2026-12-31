import { expect, test, type WebSocketRoute } from "@playwright/test";
import { openSeededThread, seededThread, selectSeededThread } from "./checkout";
import { call } from "./daemon";
import { clickAndWaitForHistory } from "./scenarios";

test("Review shows checks, follows links between items, and renders a paged PR diff", async ({ page, baseURL }) => {
  const env = await call<{ projects: { project_id: string; name: string }[] }>(baseURL ?? "", "env.subscribe");
  const project = env.result?.projects.find(({ name }) => name === "repo");
  if (!project) throw new Error("missing workspace");
  const timestamp = new Date().toISOString();
  const repository = { project_id: project.project_id, project_name: project.name, host: "github.com", name: "example/repo" };
  const snapshots = ["Short checks list", "Long checks list", "Requested review", "Second other pull request"].map((title, index) => ({
    title, state: "open", is_draft: false, base_branch: "main", head_branch: "feature", updated_at: timestamp,
    synced_at: timestamp, checks_state: index < 2 ? "failing" : "passing", head_sha: "a".repeat(40),
    author: { login: index === 0 ? "viewer" : "contributor" },
  }));
  const longTitle = `Long checks list: ${"verification across the detail panel ".repeat(4)}`.slice(0, 120);
  const issueUrl = "https://github.com/example/repo/issues/3";
  const issue = { display_key: "#3", title: "Review a linked pull request", state: { category: "open", name: "Open" },
    author: "reporter", assignees: ["maintainer"], labels: ["bug"], label_colors: { bug: "cc0000" }, updated_at: timestamp, comment_count: 1 };
  const firstLineCount = 60;
  const largeLineCount = 4308;
  const changes = [
    "diff --git a/first.txt b/first.txt",
    "--- /dev/null",
    "+++ b/first.txt",
    `@@ -0,0 +1,${firstLineCount} @@`,
    ...Array.from({ length: firstLineCount }, (_, index) => `+earlier change ${index + 1}`),
    "diff --git a/large.txt b/large.txt",
    "new file mode 100644",
    "index 0000000..1111111",
    "--- /dev/null",
    "+++ b/large.txt",
    `@@ -0,0 +1,${largeLineCount} @@`,
    ...Array.from({ length: largeLineCount }, (_, index) => `+large change ${index + 1}`),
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
  let issueState = "Open";
  const issueReads: string[] = [];
  let issueLabels = ["bug"];
  const issueEdits: unknown[] = [];
  let recordIssueEdit: (edit: unknown) => void = () => {};
  const savedIssueEdit = new Promise<unknown>((resolve) => { recordIssueEdit = resolve; });
  const issueWrites: unknown[] = [];
  const reviewWrites: unknown[] = [];
  let reviewHead = "a".repeat(40);
  let issueComment = "";
  const viewed = new Set([1]);
  const guideViewed = Promise.withResolvers<void>();
  const savedViewed = Promise.withResolvers<void>();
  const closedPullRequests = new Set<number>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    connection = route;
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op === "sourceControl.list" && params.filters.kind === "pull_requests") {
        const entries = snapshots.flatMap((snapshot, index) => closedPullRequests.has(index + 1) ? [] : [{ repository, item: {
          kind: "pull_request", value: {
            identity: { host: repository.host, repository: repository.name, number: index + 1, url: `https://github.com/example/repo/pull/${index + 1}` },
            snapshot, head_sha: reviewHead, requested_viewer: index === 2, created_at: timestamp, labels: [],
          },
        } }]);
        route.send(JSON.stringify({ id, ok: true, result: { project_count: 1, repositories: [repository], entries, failures: [], next_cursors: {}, viewers: { "github.com": "viewer" } } }));
      } else if (op === "sourceControl.list" && params.filters.kind === "issues") {
        const entries = [{ repository, item: { kind: "issue", value: {
          number: 3, key: { tracker: "github", host: repository.host, scope: repository.name, key: "3" },
          url: issueUrl, summary: issue, created_at: timestamp,
        } } }];
        const repositories = [repository, { ...repository, project_id: "other-host", host: "github.example.com" }];
        route.send(JSON.stringify({ id, ok: true, result: { project_count: 2, repositories, entries, failures: [], next_cursors: {} } }));
      } else if (op === "sourceControl.issue.candidates") {
        const labels = ["bug", "triage"].map((name) => ({ name, applied: issueLabels.includes(name) }));
        route.send(JSON.stringify({ id, ok: true, result: { labels, people: [], truncated: false } }));
      } else if (op === "sourceControl.issue.update") {
        issueEdits.push(params);
        recordIssueEdit(params);
        if (params.labels) issueLabels = params.labels;
        route.send(JSON.stringify({ id, ok: true, result: {} }));
      } else if (op === "sourceControl.issue.timeline") {
        issueReads.push(op);
        const events = issueState === "Completed" ? [{ id: "close-1", kind: "closed", actor: "viewer", created_at: timestamp }] : [];
        route.send(JSON.stringify({ id, ok: true, result: { events, reactions: [], viewer: "viewer",
          can_edit: true, can_label: true, can_assign: true, can_comment: true } }));
      } else if (op === "sourceControl.issue.comment") {
        issueComment = params.body;
        route.send(JSON.stringify({ id, ok: true, result: {} }));
      } else if (op === "sourceControl.issue.setState") {
        issueWrites.push(params);
        issueState = params.state;
        route.send(JSON.stringify({ id, ok: true, result: {} }));
      } else if (op === "sourceControl.issue.get") {
        issueReads.push(op);
        const states = [issue.state, { category: "closed", name: "Completed" }];
        const result = { ...issue, labels: issueLabels, state: states.find(({ name }) => name === issueState), states, can_set_state: true, created_at: timestamp, body: "An issue to review.",
          comments: [{ id: "comment-1", author: "reporter", body: "One observation", created_at: timestamp },
            ...(issueComment ? [{ id: "comment-2", author: "viewer", body: issueComment, created_at: timestamp }] : [])], comments_truncated: false,
          linked_pull_requests: [{ url: "https://github.com/example/repo/pull/1", title: "Short checks list", state: "open", closes_issue: true }] };
        route.send(JSON.stringify({ id, ok: true, result }));
      } else if (op === "sourceControl.pullRequest.reviewGuide" || op === "sourceControl.pullRequest.generateReviewGuide") {
        const head = reviewHead;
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
      } else if (op === "pull_request.panel_stack") {
        route.send(JSON.stringify({ id, ok: true, result: null }));
      } else if (op === "sourceControl.pullRequest.activity") {
        const threads = params.target.number === 1 ? [1, 2, 3, 4, 2155, 4211].map((line) => ({
          id: `thread-${line}`, path: "large.txt", line, side: "right", resolved: false, outdated: false, truncated: false,
          comments: [{ id: `comment-${line}`, kind: "review-comment", author: "reviewer", created_at: timestamp,
            body: `Check the boundary at ${line}.`, reactions: [] }],
        })) : [];
        const history = params.target.number === 2 ? {
          commits: [{ sha: reviewHead, title: "Update boundary test", committed_at: "2026-07-01T00:03:00Z" }],
          check_runs: [
            { id: "retry", suite_id: "suite", head_sha: reviewHead, url: "https://github.com/example/repo/actions/runs/12/job/3", name: "CI", status: "success", started_at: "2026-07-01T00:04:00Z", completed_at: "2026-07-01T00:05:00Z" },
            { id: "failed", suite_id: "suite", head_sha: reviewHead, url: "https://github.com/example/repo/actions/runs/11/job/2", name: "CI", status: "failure", completed_at: "2026-07-01T00:02:00Z" },
          ],
          review_requests: [
            { id: "ask", actor: "viewer", reviewer: "org/team", requested: true, created_at: "2026-07-01T00:01:00Z" },
            { id: "remove", actor: "viewer", reviewer: "org/team", requested: false, created_at: "2026-07-01T00:06:00Z" },
          ],
        } : { commits: [] };
        route.send(JSON.stringify({ id, ok: true, result: { comments: [], threads, reactions: [], ...history } }));
      } else if (op === "sourceControl.pullRequest.filesViewed") {
        const send = () => route.send(JSON.stringify({ id, ok: true, result: {
          files: [{ path: "first.txt", state: params.number === 1 ? "viewed" : "unviewed" },
            { path: "large.txt", state: viewed.has(params.number) ? "viewed" : "unviewed" }], truncated: false,
        } }));
        if (params.number === 1) void guideViewed.promise.then(send);
        else send();
      } else if (op === "sourceControl.pullRequest.setFilesViewed") {
        if (params.files[0].viewed) viewed.add(params.target.number);
        else viewed.delete(params.target.number);
        void savedViewed.promise.then(() => route.send(JSON.stringify({ id, ok: true, result: {} })));
      } else if (op === "sourceControl.pullRequest.submitReview") {
        reviewWrites.push(params);
        if (reviewWrites.length === 1) {
          reviewHead = "b".repeat(40);
          route.send(JSON.stringify({ id, ok: false, error: { code: "invalid_params", params: { reason: "head_changed" } } }));
        } else route.send(JSON.stringify({ id, ok: true, result: {} }));
      } else if (op === "sourceControl.pullRequest.runAction" && params.action === "close") {
        closedPullRequests.add(params.target.number);
        route.send(JSON.stringify({ id, ok: true, result: {} }));
      } else if (op === "sourceControl.pullRequest.get") {
        const number = params.target.number;
        const checks = Array.from({ length: number === 1 ? 1 : 8 }, (_, index) => ({ name: `Check ${index + 1}`, status: "success" }));
        const patch = params.tab === "changes" ? pages.get(params.cursor ?? undefined) : undefined;
        if (params.tab === "changes") requestedCursors.push(params.cursor ?? undefined);
        const snapshot = {
          ...snapshots[number - 1],
          ...(number === 2 ? { title: longTitle } : {}),
          ...(afterReconnect ? { title: "Reloaded pull request" } : {}),
          ...(closedPullRequests.has(number) ? { state: "closed" } : {}),
        };
        const result = { snapshot, checks, merge_methods: [], can_mark_ready: false, commits: [], reviews: [],
          head_sha: reviewHead, permissions: { viewer: "viewer", can_approve: number !== 1, can_edit: number === 2,
            can_edit_maintainers: false, can_request_reviewers: false, can_label: false, can_resolve: true,
            can_delete_branch: closedPullRequests.has(number), can_enable_auto_merge: false, auto_merge_enabled: false, labels: [], reviewers: [] }, body: "A related [pull request](https://github.com/example/repo/pull/2).", ...patch };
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
  await expect(page.getByTestId("forge-group-needsMe")).toHaveText(/Needs me\s*2/);
  await expect(page.getByTestId("forge-group-needsMe").getByTestId("forge-row-status")).toHaveText("Review requested");
  await expect(page.getByTestId("forge-group-others")).toHaveText(/Others\s*2/);
  await page.keyboard.press("ControlOrMeta+f");
  const search = page.getByTestId("forge-search").getByRole("textbox");
  await expect(search).toBeFocused();
  await search.fill("https://github.com/example/repo/pull/1");
  await search.press("Enter");
  const detail = page.getByTestId("forge-detail");
  await expect(detail.getByTestId("pr-title")).toHaveText("Short checks list");
  await expect(search).toHaveValue("");
  const popover = page.getByTestId("forge-checks-popover");
  const checkTrigger = (title: string) => page.getByTestId("forge-row")
    .filter({ has: page.getByRole("button", { name: title, exact: true }) }).getByTestId("forge-row-checks");
  await checkTrigger("Short checks list").hover();
  await expect(popover.getByText("Check 1", { exact: true })).toBeVisible();
  await expect.poll(async () => (await popover.boundingBox())?.height).toBeLessThan(190);
  await expect.poll(async () => (await popover.boundingBox())?.width).toBeCloseTo(320 - 2, 0);
  await popover.hover();
  await expect(popover).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(popover).toHaveCount(0);
  await checkTrigger("Long checks list").hover();
  const last = popover.getByText("Check 8", { exact: true });
  await expect(last).toBeAttached();
  await expect.poll(async () => (await popover.boundingBox())?.height).toBeCloseTo(190, 0);
  await expect(last).not.toBeInViewport();
  await last.scrollIntoViewIfNeeded();
  await expect(last).toBeInViewport();
  await page.keyboard.press("Escape");
  await expect(popover).toHaveCount(0);

  await page.getByRole("button", { name: "Short checks list", exact: true }).click();
  await detail.getByText("pull request", { exact: true }).click();
  await expect(detail.getByTestId("pr-title")).toHaveAttribute("aria-label", longTitle);
  await page.getByTestId("nav-back").click();
  await expect(detail.getByTestId("pr-title")).toHaveText("Short checks list");
  await page.getByTestId("nav-forward").click();
  await expect(detail.getByTestId("pr-title")).toHaveAttribute("aria-label", longTitle);
  const edit = detail.getByTestId("pr-title-input-edit");
  await expect(edit).toBeVisible();
  const [detailBounds, editBounds] = await Promise.all([detail.boundingBox(), edit.boundingBox()]);
  expect(detailBounds!.width).toBeCloseTo(565, -2);
  expect(editBounds!.x + editBounds!.width).toBeLessThan(detailBounds!.x + detailBounds!.width);
  await expect(detail.getByText("Check 1", { exact: true })).toHaveCount(0);
  await detail.getByTestId("pr-checks-toggle").click();
  await expect(detail.getByText("Check 5", { exact: true })).toBeVisible();
  await expect(detail.getByText("Check 6", { exact: true })).toHaveCount(0);
  await detail.getByTestId("pr-checks-more").click();
  await expect(detail.getByText("Check 8", { exact: true })).toBeVisible();
  await detail.getByTestId("pr-panel-options").click();
  await page.getByTestId("review-hide-list").click();
  await expect(page.getByTestId("forge-search")).not.toBeVisible();
  await expect(detail.getByTestId("pr-title")).toHaveAttribute("aria-label", longTitle);
  await page.getByTestId("review-back").click();
  await expect(page.getByTestId("forge-search")).toBeVisible();
  await expect(detail.getByTestId("pr-review-activity")).toContainText(
    /viewer removed the review request for org\/team.*CI failed, then passed on rerun.*Update boundary test.*viewer requested review from org\/team/s,
  );
  await expect(detail.getByTestId("pr-check-run")).toHaveCount(1);
  await expect(detail.getByTestId("pr-check-run")).toContainText("CI failed, then passed on rerun");
  await detail.getByTestId("pr-tab-changes").click();
  const diff = detail.getByTestId("pr-changes");
  await expect(diff.getByText("earlier change 1", { exact: true })).toBeInViewport();
  await detail.getByTestId("pr-code-files").click();
  const largeFile = detail.getByTestId("diff-tree-large.txt");
  await expect(largeFile).toBeVisible();
  expect(requestedCursors).toEqual([...pages.keys()]);
  await expect(detail.getByText("0 / 2 viewed")).toBeVisible();
  await largeFile.click();
  await expect(diff.getByText("large change 1", { exact: true })).toBeInViewport();
  await expect(detail.getByTestId("diff-tree")).toBeHidden();
  const largeHeader = diff.getByTestId("diff-file-large.txt").filter({ visible: true });
  const viewedButton = largeHeader.getByTestId("pr-file-viewed");
  await viewedButton.click();
  await expect(detail.getByText("1 / 2 viewed")).toBeVisible();
  await expect(largeHeader.getByTestId("diff-file-toggle-large.txt")).toHaveAccessibleName("Expand file");
  await largeHeader.getByTestId("diff-file-toggle-large.txt").click();
  const firstLine = diff.getByText("large change 1", { exact: true });
  await expect(firstLine).toBeInViewport();
  savedViewed.resolve();
  await expect(viewedButton).toBeEnabled();
  await expect(detail.getByText("1 / 2 viewed")).toBeVisible();
  await expect(firstLine).toBeInViewport();
  await page.context().route("https://github.com/**", (route) => route.fulfill({ body: "" }));
  const opened = page.waitForEvent("popup");
  await largeHeader.getByTestId("diff-file-open-large.txt").click();
  const blob = await opened;
  await expect(blob).toHaveURL(`https://github.com/example/repo/blob/${"a".repeat(40)}/large.txt`);
  await blob.close();
  await expect(firstLine).toBeInViewport();
  await detail.getByTestId("pr-tab-summary").click();
  await detail.getByTestId("pr-review-open").click();
  const reviewInput = page.getByTestId("pr-review-input").getByRole("textbox");
  await expect(reviewInput).toBeFocused();
  await page.keyboard.insertText("Please clarify the parser change.");
  await page.getByTestId("pr-review-submit").click();
  await expect(detail.getByTestId("pr-new-commits")).toBeVisible();
  await expect(reviewInput).toHaveValue("Please clarify the parser change.");
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("pr-review-popover")).toHaveCount(0);
  await detail.getByText("Load new commits", { exact: true }).click();
  await expect(detail.getByTestId("pr-new-commits")).toHaveCount(0);
  await detail.getByTestId("pr-review-open").click();
  await expect(reviewInput).toBeFocused();
  await expect(reviewInput).toHaveValue("Please clarify the parser change.");
  await page.getByTestId("pr-review-submit").click();
  await expect(page.getByTestId("pr-review-popover")).toHaveCount(0);
  expect(reviewWrites).toMatchObject([
    { expected_head_sha: "a".repeat(40), verdict: "comment", body: "Please clarify the parser change." },
    { expected_head_sha: "b".repeat(40), verdict: "comment", body: "Please clarify the parser change." },
  ]);

  await page.getByTestId("review-issues").click();
  const issueRow = page.getByTestId("forge-row").filter({ hasText: issue.title, visible: true });
  await issueRow.getByText(issue.title, { exact: true }).hover();
  await expect(page.getByText(/maintainer · 1 comment · bug/)).toBeVisible();
  await expect(detail.getByTestId("issue-description")).toHaveText("An issue to review.");
  await expect(detail.getByText("One observation", { exact: true })).toBeVisible();
  const initialReads = [...issueReads];
  await page.getByTestId("review-all").click();
  await expect(page.getByTestId("forge-page-all").getByTestId("forge-row").filter({ visible: true })).toHaveCount(5);
  await page.getByTestId("review-issues").click();
  await expect(detail.getByTestId("issue-description")).toHaveText("An issue to review.");
  await expect(detail.getByText("One observation", { exact: true })).toBeVisible();
  expect(issueReads).toEqual(initialReads);
  await detail.getByTestId("issue-state-menu").click();
  await page.getByRole("menuitem", { name: "Completed", exact: true }).click();
  await expect(detail.getByTestId("issue-current-state")).toHaveText("Completed");
  await expect.poll(() => issueWrites).toMatchObject([{ target: { project_id: project.project_id, host: repository.host, repository: repository.name, number: 3 }, state: "Completed" }]);
  await expect(detail.getByText("viewer closed this issue", { exact: true })).toBeVisible();
  await expect(issueRow.getByTestId("forge-row-status")).toHaveText("Completed");
  await detail.getByTestId("issue-labels-row-toggle").click();
  await expect(detail.getByTestId("forge-label-color")).toHaveCSS("background-color", "rgb(204, 0, 0)");
  const labels = detail.getByTestId("issue-labels");
  await labels.click();
  await page.getByRole("button", { name: "triage", exact: true }).click();
  expect(issueEdits).toEqual([]);
  await labels.click();
  expect(await savedIssueEdit).toMatchObject({ labels: ["bug", "triage"] });
  await expect(detail.getByText("triage", { exact: true })).toBeVisible();
  await detail.getByTestId("issue-comment-input").getByRole("textbox").fill("Posted from Review.");
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(detail.getByText("Posted from Review.", { exact: true })).toBeVisible();
  await expect(detail.getByTestId("issue-comment-input").getByRole("textbox")).toHaveValue("");
  await detail.getByTestId("issue-pull-requests-toggle").click();
  await expect(detail.getByTestId("pr-title")).toHaveText("Short checks list");
  afterReconnect = true;
  await connection?.close({ code: 1001 });
  await expect(detail.getByTestId("pr-title")).toHaveText("Reloaded pull request", { timeout: 15000 });
  const enableGuides = async (enabled: boolean) => {
    expect((await call(baseURL ?? "", "settings.update", { review_guides_enabled: enabled })).ok).toBe(true);
  };
  await expect(detail.getByTestId("pr-guide")).toHaveCount(0);
  await enableGuides(true);
  try {
    await expect(detail.getByTestId("pr-guide-write")).toHaveText("Try again");
    await detail.getByTestId("pr-guide-write").click();
    await expect(detail.getByTestId("pr-guide-excerpt")).toContainText("large change 4211");
    await page.keyboard.press("j");
    await expect(detail.getByTestId("pr-guide-stop")).toContainText("Check the boundary");
    await page.keyboard.press("k");
    await detail.getByTestId("pr-guide-excerpt").click();
    await expect(detail.getByTestId("pr-guide-location")).toHaveText("large.txt:4211");
    const cited = detail.getByTestId("pr-changes").getByText("large change 4211", { exact: true });
    await expect(cited).toBeInViewport();
    guideViewed.resolve();
    await expect(detail.getByText("2 / 2 viewed")).toBeVisible();
    await expect(cited).toBeInViewport();
    await expect(detail.getByTestId("pr-changes").getByText("Check the boundary at 4211.", { exact: true })).toBeInViewport();
    await expect(detail.getByTestId("pr-changes").getByText("Check the boundary at 2155.", { exact: true })).toHaveCount(0);
    await expect(detail.getByTestId("pr-line-editor")).toHaveCount(0);
    await viewedButton.click();
    await expect(detail.getByText("1 / 2 viewed")).toBeVisible();
    await viewedButton.click();
    await expect(detail.getByText("2 / 2 viewed")).toBeVisible();
    await expect(cited).not.toBeVisible();
    await detail.getByTestId("pr-tab-summary").click();
    await detail.getByTestId("pr-guide-excerpt").click();
    await expect(detail.getByText("2 / 2 viewed")).toBeVisible();
    await expect(cited).toBeInViewport();
    await cited.hover();
    await diff.getByTestId("diff-add-comment").click();
    const lineEditor = diff.getByTestId("pr-line-editor");
    const comment = lineEditor.getByRole("textbox");
    await expect(comment).toBeFocused();
    await page.keyboard.insertText("Check the limit.");
    await expect(comment).toHaveValue("Check the limit.");
    await lineEditor.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(lineEditor).toHaveCount(0);
    await detail.getByTestId("pr-tab-summary").click();
    await expect(detail.getByRole("button", { name: "Ask about this stop" })).toBeVisible();
  } finally {
    await enableGuides(false);
  }
  await expect(detail.getByTestId("pr-guide")).toHaveCount(0);
  await expect(detail.getByTestId("pr-description")).toBeVisible();
  await expect(page.getByTestId("forge-page-issues")).toBeVisible();
  await page.getByTestId("review-pull-requests").click();
  const rows = page.getByTestId("forge-group-others").getByTestId("forge-row").filter({ visible: true });
  await expect(rows).toHaveCount(2);
  await page.keyboard.down("Shift");
  try {
    await rows.first().hover();
    const close = rows.first().getByTestId("forge-speed-close");
    await expect(close).toBeVisible();
    const origin = await close.boundingBox();
    const destination = await rows.last().getByTestId("forge-speed-close").boundingBox();
    if (!origin || !destination) throw new Error("missing sweep buttons");
    await page.mouse.move(origin.x + origin.width / 2, origin.y + origin.height / 2);
    await page.mouse.down();
    await page.mouse.move(destination.x + destination.width / 2, destination.y + destination.height / 2, { steps: 8 });
    await page.mouse.up();
    await expect(rows).toHaveCount(0);
    expect([...closedPullRequests].sort()).toEqual([2, 4]);
  } finally {
    await page.keyboard.up("Shift");
  }
  await search.fill("https://github.com/example/repo/pull/2");
  await search.press("Enter");
  await expect(detail.getByTestId("pr-state")).toHaveText("Closed");
  await detail.getByTestId("pr-panel-options").click();
  await page.getByTestId("pr-action-deleteBranch").click();
  const confirmation = page.getByTestId("confirm-dialog");
  await expect(confirmation).toContainText("Delete this branch from example/repo?");
  await expect(confirmation).toContainText("Your local branch and worktrees will be left untouched.");
  await confirmation.getByTestId("confirm-cancel").click();
  await expect(confirmation).toHaveCount(0);
});

test("GitHub pages read daemon workspaces in the browser", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByTestId("thread-title")).toBeVisible();
  await page.getByTestId("nav-review").click();
  await expect(page.getByTestId("forge-page-all")).toBeVisible();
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
  const row = await openSeededThread(page);
  await id("nav-search").click();
  const palette = id("search-dialog");
  await palette.getByPlaceholder("Search chats, workspaces and actions…").fill("Linked items");
  await palette.getByText("Linked items", { exact: true }).click();
  await expect(id("linked-items-empty")).toBeVisible();
  await id("linked-add-issue").click();
  await expect(id("thread-issue-dialog")).toBeVisible();
  await clickAndWaitForHistory(id("dialog-close"));
  await expect(id("thread-issue-dialog")).toHaveCount(0);
  await page.reload();
  await selectSeededThread(page);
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
  await expect(id("thread-title")).toHaveAccessibleName(seededThread);
  await expect(id("linked-items-empty")).toBeVisible();
  await expect(id("tab-linked")).toHaveCount(1);
  await id("workbench-add-trigger").click();
  await id("add-changes").click();
  await expect(id("diff-panel")).toBeVisible();
  await row.hover();
  await row.getByTestId(/^thread-fold-/).click();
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

test("PR filters include hosted authors and colored labels beyond the loaded rows", async ({ page }) => {
  const id = (name: string) => page.getByTestId(name);
  const repository = { project_id: "one", project_name: "one", host: "github.com", name: "example/repo" };
  const other = { ...repository, project_id: "two", project_name: "two", name: "example/other" };
  const duplicate = { ...repository, project_id: "three", name: "example/REPO" };
  const requests: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((message) => {
      const { id, op, params } = JSON.parse(String(message));
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      if (op === "sourceControl.list") {
        const value = {
          identity: { host: repository.host, repository: repository.name, number: 2, url: "https://github.com/example/repo/pull/2" },
          snapshot: { title: "First PR", state: "open", is_draft: false, base_branch: "main", head_branch: "feature",
            synced_at: "now", author: { login: "local" } },
          requested_viewer: false, created_at: "now", labels: ["bug"], label_colors: { bug: "0075ca" },
        };
        send({ project_count: 3, repositories: [repository, other, duplicate],
          entries: [{ repository, item: { kind: "pull_request", value } }], failures: [], next_cursors: {} });
      } else if (op === "sourceControl.filterCandidates") {
        requests.push([params.repository, params.kind, params.query].join("/"));
        if (params.repository === repository.name) {
          route.send(JSON.stringify({ id, ok: false, error: { code: "not_found" } }));
        } else {
          send({ truncated: false,
            people: params.kind === "authors" ? [{ login: "outside", team: false, requested: false }] : [],
            labels: params.kind === "labels" ? [{ name: "triage", color: "cc0000", applied: false }] : [] });
        }
      } else server.send(message);
    });
  });
  await page.goto("/");
  await expect(id("thread-title")).toBeVisible();
  await id("nav-review").click();
  await id("review-pull-requests").click();
  await expect(id("forge-row").filter({ visible: true })).toHaveCount(1);
  await id("forge-filters").click();
  await id("forge-author").hover();
  await expect(page.getByRole("menuitemradio", { name: "outside", exact: true })).toBeVisible();
  await expect(page.getByRole("menuitemradio", { name: "local", exact: true })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Retry", exact: true })).toBeVisible();
  await id("forge-label").hover();
  const hosted = page.getByRole("menuitemcheckbox", { name: "triage", exact: true });
  await expect(hosted).toBeVisible();
  await expect(hosted.getByTestId("forge-label-color")).toHaveCSS("background-color", "rgb(204, 0, 0)");
  await expect(page.getByRole("menu").filter({ has: hosted })).toContainText("Loaded from 1 row");
  expect(requests.filter((key) => key.endsWith("/authors/")).sort()).toEqual(["example/other/authors/", "example/repo/authors/"]);
  expect(requests).toContain("example/other/labels/");
});
