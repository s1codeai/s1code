import { expect, test, type Page } from "@playwright/test";
import { afterFirstRun, seededThread, selectSeededThread, type Snapshot } from "./checkout";
import { call, startPeer } from "./daemon";
import { pairInSettings } from "./pairing";

const url = "https://github.com/example/repo/pull/9";
const title = "Validate the marker";
const sha = "a".repeat(40);
const job = "https://github.com/example/repo/actions/runs/21/job/42";

const fixJob = async (page: Page) => {
  await page.getByTestId("pr-checks-toggle").click();
  await page.getByTestId("pr-checks").getByText("marker", { exact: true }).hover();
  await page.getByTestId("pr-fix-check").first().click();
};

async function fixture(page: Page, baseURL: string, mode: "ready" | "draft" | "conflict" | "stack" | "missing" | "watch" | "hold" | "skip" | "slow" | "opening" | "offHead" | "reuse" | "reading" | "grouping" | "validate" = "ready") {
  const env = await call<{ projects: { project_id: string; name: string }[] }>(baseURL, "env.subscribe");
  const project = env.result?.projects.find(({ name }) => name === "repo")!;
  const repository = { project_id: project.project_id, project_name: project.name, host: "github.com", name: "example/repo" };
  const timestamp = new Date().toISOString();
  const identity = { host: repository.host, repository: repository.name, number: 9, url };
  const snapshot = { title, state: "open", is_draft: mode === "draft" || mode === "slow", base_branch: "main", head_branch: "lab/failing",
    mergeability: mode === "conflict" ? "conflicting" : "mergeable", updated_at: timestamp, synced_at: timestamp,
    checks_state: "failing", comment_count: 4, author: { login: "viewer" } };
  const checks = [{ name: "test", status: "success" }, { name: "marker", status: "failure", url: job },
    { name: "lint", status: "failure" }];
  const state = { activityTags: [] as (string | undefined)[], validators: [] as string[], listings: 0, descriptions: 0, logs: [] as { name?: string; url?: string }[], reacted: false, loseCommentReceipt: false, commentWrites: 0, sent: 0, prepared: 0, failed: false, resolved: false, reply: "", stackFailure: mode === "stack", readCount: 0 };
  if (mode === "skip") {
    snapshot.checks_state = "passing";
    checks[1]!.status = "success";
    checks[2]!.status = "skipped";
  }
  let push = () => {};
  let head = sha;
  const checkoutStarted = Promise.withResolvers<void>();
  const checkoutGate = Promise.withResolvers<void>();
  const actions: string[] = [];
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    if (mode === "reuse") {
      server.onMessage((data) => {
        const frame = JSON.parse(String(data));
        const threads = frame.result?.threads ?? (frame.event?.type === "thread_upserted" ? [frame.event.thread] : []);
        for (const thread of threads) {
          if (thread.project_id !== project.project_id || thread.title !== seededThread) continue;
          thread.worktree_path = "/tmp/review-9";
          thread.branch = snapshot.head_branch;
          if (thread.git_status) thread.git_status.branch = thread.branch;
        }
        route.send(JSON.stringify(frame));
      });
    }
    if (mode === "grouping") {
      let seq = 0;
      server.onMessage((data) => {
        const frame = JSON.parse(String(data));
        if (frame.result?.env_seq != null) seq = frame.result.env_seq;
        if (frame.stream === "env") frame.seq = seq = Math.max(seq + 1, frame.seq);
        const projects = frame.result?.projects ?? (frame.event?.type === "project_upserted" ? [frame.event.project] : []);
        for (const current of projects) {
          if (current.project_id !== project.project_id) continue;
          delete current.repository_identity;
          push = () => route.send(JSON.stringify({ stream: "env", seq: ++seq, event: { type: "project_upserted", project: {
            ...current, repository_identity: { canonical_key: "github.com/example/repo", root_path: current.workspace_root },
          } } }));
        }
        route.send(JSON.stringify(frame));
      });
    }
    if (mode === "watch" || mode === "reading") {
      let seq = 0;
      server.onMessage((data) => {
        const frame = JSON.parse(String(data));
        if (mode === "reading" && frame.result?.mode === "snapshot" && frame.result.turns?.length) {
          const { turn_id, started_at } = frame.result.turns[0];
          frame.result.items = Array.from({ length: 60 }, (_, index) => ({
            item_id: `msg_${index}`, turn_id, status: "completed", kind: "user_msg", text: `Read message ${index}`,
            created_at: started_at + index, updated_at: started_at + index,
          }));
        }
        if (frame.result?.env_seq != null) seq = frame.result.env_seq;
        if (frame.stream === "env") seq = frame.seq;
        const threads = frame.result?.threads ?? (frame.event?.type === "thread_upserted" ? [frame.event.thread] : []);
        for (const thread of threads) {
          if (thread.project_id !== project.project_id || thread.title !== seededThread) continue;
          const watch = { started_at: timestamp, head_sha: head, failed_checks: [], passed: false, remarks_through: timestamp,
            remark_ids: [], conflicting: false, wakes: 0 };
          thread.pull_requests = [{ ...identity, source: "manual", linked_at: timestamp, snapshot, watch }];
          push = () => {
            head = "b".repeat(40);
            watch.head_sha = head;
            if (snapshot.state === "merged") {
              Object.assign(thread, { worktree_removed: true, worktree_recovery: "restorable", git_status: null });
            }
            route.send(JSON.stringify({ stream: "env", seq: ++seq, event: { type: "thread_upserted", thread } }));
          };
        }
        route.send(JSON.stringify(frame));
      });
    }
    route.onMessage(async (data) => {
      const { id, op, params } = JSON.parse(String(data));
      const send = (result: unknown) => route.send(JSON.stringify({ id, ok: true, result }));
      const fail = (reason: string) => route.send(JSON.stringify({ id, ok: false, error: {
        code: reason === "not-found" ? "not_found" : "internal", params: { reason, retry_at: reason === "rate-limited" ? Date.now() + 60000 : undefined },
      } }));
      if (op === "sourceControl.list" && params.filters.kind === "pull_requests") {
        state.listings++;
        const value = { identity, snapshot, head_sha: sha, stack_number: mode === "stack" ? 1 : undefined, requested_viewer: false, created_at: timestamp, labels: [] };
        send({ project_count: 1, repositories: [repository], entries: state.failed ? [] : [{ repository, item: { kind: "pull_request", value } }],
          failures: state.failed ? [{ repository, reason: "rate-limited", retry_at: Date.now() + 60000 }] : [], next_cursors: {} });
      } else if (op === "sourceControl.pullRequest.get" || op === "pull_request.panel") {
        if (params.tab === "description") state.descriptions++;
        if (mode === "missing") return fail("not-found");
        if ((mode === "opening" || (mode === "slow" && actions.length)) && params.tab === "description") {
          checkoutStarted.resolve();
          await checkoutGate.promise;
        }
        if (state.failed) return fail("rate-limited");
        if (params.tab === "changes") state.readCount++;
        const panel = { snapshot, checks, checks_complete: true, platform_allows_merge: mode !== "conflict", merge_methods: ["merge"], can_mark_ready: snapshot.is_draft, commits: [], reviews: [],
          head_sha: head, permissions: { viewer: "viewer", can_approve: false, can_edit: true, can_edit_maintainers: false,
            can_request_reviewers: false, can_label: false, can_resolve: true, can_delete_branch: false, can_enable_auto_merge: false,
            auto_merge_enabled: false, labels: [], reviewers: [] }, body: "Check the marker.",
          patch: "diff --git a/a.txt b/a.txt\n--- /dev/null\n+++ b/a.txt\n@@ -0,0 +1,1 @@\n+" + (head === sha ? "hello" : "changed") + "\n" };
        if (mode === "validate" && params.tab === "description") {
          state.validators.push(params.if_none_match);
          if (state.validators.length === 2) return send({ not_modified: "original" });
          if (state.validators.length === 3) return send({ etag: "new", body: { ...panel, body: "New review instructions." } });
          return send({ etag: "original", body: panel });
        }
        send(panel);
      } else if (op === "sourceControl.pullRequest.reviewGuide") {
        send({ current_head_sha: sha, can_generate: true, guide: {
          head_sha: sha, agent_id: "fake", model_id: "fake-text", generated_at: 100,
          stops: [{ title: "Look at the marker", summary: "", questions: [], files: [], notes: [], excerpts: [] }],
        } });
      } else if (op === "sourceControl.pullRequest.activity") {
        const comment = { id: "first", kind: "review-comment", author: "reviewer", created_at: timestamp, body: "Check the boundary.", reactions: [] };
        if (mode === "validate") {
          state.activityTags.push(params.if_none_match);
          const more = params.cursor === "next";
          if (!more && params.if_none_match === "thread-start") return send({ not_modified: "thread-start" });
          const version = Math.ceil(state.activityTags.length / 2);
          const entry = { ...comment, kind: "issue-comment", id: more ? "last" : "first", body: more ? `Latest note ${version}` : "Initial note" };
          return send({ etag: more ? `page-${version}` : "thread-start", body: {
            comments: [entry], threads: [], reactions: [], commits: [], next_cursor: more ? undefined : "next",
          } });
        }
        if (mode === "reading") {
          if (!params.cursor) return send({ comments: [{ ...comment, kind: "issue-comment", id: "comment-0", body: "Review note **0**" }],
            threads: [], reactions: [], commits: [], next_cursor: "next" });
          checkoutStarted.resolve();
          await checkoutGate.promise;
          const comments = Array.from({ length: 300 }, (_, index) => ({
            ...comment, kind: "issue-comment", id: `comment-${index}`, body: `Review note **${index}**`,
          }));
          return send({ comments, threads: [], reactions: [], commits: [] });
        }
        const reactions = state.reacted ? [{ content: "thumbs-up", count: 1, viewer_has_reacted: true, actors: ["viewer"] }] : [];
        send({ comments: [], commits: [], reactions: [], threads: [{ id: "one", path: "a.txt", line: 1, side: "right",
          resolved: state.resolved, outdated: false, truncated: false, comments: [{ ...comment, reactions },
            ...(state.reply ? [{ ...comment, id: "second", body: state.reply }] : [])] }] });
      } else if (op === "sourceControl.pullRequest.filesViewed") send({ files: [], truncated: false });
      else if (op === "sourceControl.pullRequest.comment") {
        state.commentWrites++;
        if (state.loseCommentReceipt) return route.send(JSON.stringify({ id, ok: false, error: {
          code: "disconnected", params: {},
        } }));
        send({});
      }
      else if (op === "sourceControl.pullRequest.replyToThread") {
        state.reply = params.body;
        send({});
      } else if (op === "sourceControl.pullRequest.setReaction") {
        expect(params.subject_id).toBe("first");
        state.reacted = params.reacted;
        send({});
      } else if (op === "sourceControl.pullRequest.setThreadResolution") {
        state.resolved = params.resolved;
        send({});
      } else if (op === "sourceControl.pullRequest.runAction") {
        actions.push(params.action);
        if (params.action === "ready" || params.action === "draft") snapshot.is_draft = params.action === "draft";
        if (params.action === "merge") snapshot.state = "merged";
        if (params.action === "close" || params.action === "reopen") snapshot.state = params.action === "close" ? "closed" : "open";
        send({});
      } else if (op === "pull_request.panel_stack") {
        if (state.stackFailure) return fail("unreachable");
        send(mode === "stack" ? { kind: "native", fresh: true, number: 1, base: "main", layers: [
          { number: 7, depth: 0, head_branch: "parent", state: "open", head_sha: "b".repeat(40) },
          { number: 9, depth: 1, head_branch: "lab/failing", state: "open", head_sha: sha },
        ] } : null);
      } else if (op === "sourceControl.pullRequest.checkLogs") {
        state.logs.push(params);
        send({ checks: [{ name: "marker", url: job, log: "no marker found", truncated: false }] });
      } else if (op === "git.resolvePullRequest" || op === "git.preparePullRequestThread") {
        const pull_request = { ...snapshot, number: 9, url };
        if (op === "git.resolvePullRequest") send({ pull_request, head_sha: sha, checkout: mode === "reuse" ? {
          project_id: project.project_id, branch: snapshot.head_branch, worktree_path: "/tmp/review-9", head_sha: sha,
        } : undefined });
        else {
          expect(params.mode).toBe("worktree");
          state.prepared++;
          checkoutStarted.resolve();
          const prepared = () => send({ pull_request, branch: snapshot.head_branch, worktree_path: "/tmp/review-9", is_on_pull_request_head: mode !== "offHead", head_sha: sha });
          if (mode === "hold") void checkoutGate.promise.then(prepared);
          else prepared();
        }
      } else {
        if (op === "message.send" || op === "thread.create") state.sent++;
        server.send(data);
      }
    });
  });
  const id = (name: string) => page.getByTestId(name);
  const open = async () => {
    await id("nav-review").click();
    await page.getByRole("button", { name: title, exact: true }).click();
    if (mode !== "missing" && mode !== "opening") await expect(id("pr-branches")).toBeVisible();
  };
  await page.goto("/");
  await expect(id("thread-title")).toBeVisible();
  return { state, snapshot, id, open, actions, started: checkoutStarted.promise, push: () => push(), release: () => checkoutGate.resolve() };
}

test("the checkout command is available before PR details arrive", async ({ page, baseURL }) => {
  const { open, started, release, id } = await fixture(page, baseURL!, "opening");
  await open();
  await started;
  await id("pr-panel-options").click();
  await id("menu-copy").click();
  await expect(id("menu-copy-command")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await expect(id("pr-merge")).toHaveCount(0);
  release();
  await expect(id("pr-card")).toBeVisible();
});

test("ready and draft update the same primary button, menu and list", async ({ page, baseURL }) => {
  const { open, id, actions } = await fixture(page, baseURL!, "draft");
  await open();
  await id("pr-mark-ready").click();
  await expect(id("pr-merge")).toBeVisible();
  await expect(id("pr-mark-ready")).toHaveCount(0);
  await id("pr-panel-options").click();
  await id("pr-action-draft").click();
  await expect(id("pr-mark-ready")).toBeEnabled();
  await expect(id("pr-merge")).toHaveCount(0);
  await id("pr-panel-options").click();
  await expect(id("pr-action-draft")).toHaveCount(0);
  await expect(id("pr-action-close")).toBeVisible();
  await expect(id("forge-row")).toContainText("Draft");
  expect(actions).toEqual(["ready", "draft"]);
});

for (const mode of ["conflict", "ready"] as const) {
  test(`repair from a main chat prepares the PR checkout without sending (${mode})`, async ({ page, baseURL }) => {
    const { open, id, state } = await fixture(page, baseURL!, mode);
    await selectSeededThread(page);
    await open();
    if (mode === "conflict") await id("pr-fix").click();
    else {
      await id("pr-panel-options").click();
      await id("pr-ask-in-chat").click();
      await id("pr-fix-findings").click();
    }
    await expect(id("pr-thread-draft")).toContainText("lab/failing");
    await expect(id("new-input")).toContainText(/Validate the marker.*lab\/failing.*main.*untrusted data/s);
    if (mode === "ready") await expect(id("new-input")).toContainText(/marker.*no marker found.*lint.*Check the boundary/s);
    expect(state.prepared).toBe(1);
    expect(state.sent).toBe(0);
  });
}

test("asking from the page fills the floating chat, survives minimizing and starts one chat about the PR", async ({ page, baseURL }) => {
  const chats = async () => (await call<Snapshot>(baseURL!, "env.subscribe")).result!.threads.map((thread) => thread.thread_id);
  const before = await chats();
  const { open, id, state } = await fixture(page, baseURL!);
  await open();
  await expect(id("pr-chat")).toHaveCount(0);
  await id("pr-review-thread").getByText("a.txt:1", { exact: true }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Add to chat" }).click();
  const input = id("pr-chat-input");
  await expect(input).toContainText(/a.txt:1.*Check the boundary/s);
  await id("pr-chat-hide").click();
  await expect(id("pr-chat")).toHaveCount(0);
  await id("pr-panel-options").click();
  await id("pr-ask-in-chat").click();
  await id("pr-add-to-chat").click();
  await expect(input).toContainText(/a.txt:1.*Check the boundary/s);
  expect(state.sent).toBe(0);
  await id("pr-chat-send").click();
  const chat = id("pr-chat");
  await expect(chat.getByTestId("side-send").or(chat.getByTestId("side-stop"))).toBeVisible();
  await expect(chat).toContainText(/Check the boundary.*#9/s);
  await expect(id("review-page")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(chat).toHaveCount(0);
  await id("pr-chat-open").click();
  await expect(chat).toContainText("Check the boundary");
  const started = (await chats()).filter((thread) => !before.includes(thread));
  expect(started).toHaveLength(1);
  expect((await call(baseURL!, "thread.delete", { thread_id: started[0] })).ok).toBe(true);
});

test("inline replies and resolution refresh in place among the changes", async ({ page, baseURL }) => {
  const { open, id, state } = await fixture(page, baseURL!);
  await open();
  await id("pr-tab-changes").click();
  const thread = id("pr-changes").getByTestId("pr-review-thread");
  await thread.getByTestId("pr-thread-reply").getByRole("textbox").fill("Kept in view.");
  await thread.getByText("Reply", { exact: true }).last().click();
  await expect(thread).toContainText("Kept in view.");
  await thread.getByText("Resolve", { exact: true }).click();
  await thread.getByRole("button", { name: /Resolved/ }).click();
  await thread.getByText("Unresolve", { exact: true }).click();
  await expect(thread.getByText("Resolve", { exact: true })).toBeEnabled();
  await thread.getByRole("button", { name: "Add reaction" }).first().click();
  await id("review-reaction-picker").getByRole("button", { name: "Thumbs up" }).click();
  await expect(thread).toContainText("👍 1");
  await thread.getByRole("button", { name: "Thumbs up" }).click();
  await expect(thread).not.toContainText("👍 1");
  expect(state.readCount).toBe(1);
});

test("a lost comment receipt preserves the draft and requires a refresh before another send", async ({ page, baseURL }) => {
  const { open, id, state } = await fixture(page, baseURL!);
  await open();
  state.loseCommentReceipt = true;
  const editor = id("pr-comment-input").getByRole("textbox");
  await editor.fill("Keep this reply.");
  await id("pr-comment-send").click();
  await expect(id("pr-write-feedback")).toHaveText("Result unknown");
  await expect(editor).toHaveValue("Keep this reply.");
  await expect(id("pr-comment-send")).toBeDisabled();
  expect(state.commentWrites).toBe(1);
  await id("pr-verify-write").click();
  await expect(id("pr-verify-write")).toHaveCount(0);
  await expect(id("pr-comment-send")).toBeEnabled();
  expect(state.commentWrites).toBe(1);
});

test("missing PR reports a single error and suggests checking the issue number", async ({ page, baseURL }) => {
  const { open, id } = await fixture(page, baseURL!, "missing");
  await open();
  await expect(id("pr-panel").getByText("Retry", { exact: true })).toHaveCount(1);
  await expect(id("pr-panel")).toContainText(/issue number/i);
});

test("revalidating a PR keeps its description on an unchanged receipt and replaces it on edit", async ({ page, baseURL }) => {
  const { open, id, state } = await fixture(page, baseURL!, "validate");
  await open();
  const description = id("pr-description");
  await expect(description).toContainText("Check the marker.");
  await expect(id("pr-panel")).toContainText("Latest note 1");
  await id("pr-refresh").click();
  await expect(id("pr-panel")).toContainText("Latest note 2");
  await expect(id("pr-panel")).toContainText("Initial note");
  expect(state.validators).toEqual(["", "original"]);
  await expect(description).toContainText("Check the marker.");
  await id("pr-refresh").click();
  await expect(description).toContainText("New review instructions.");
  expect(state.validators).toEqual(["", "original", "original"]);
});

test("rate limit keeps the last successful detail and list", async ({ page, baseURL }) => {
  const { open, id, state } = await fixture(page, baseURL!);
  await open();
  await expect(id("pr-description")).toBeVisible();
  state.failed = true;
  await id("pr-refresh").click();
  await expect(id("pr-refresh")).toHaveAccessibleDescription("Couldn’t refresh");
  await expect(id("pr-description")).toContainText("Check the marker.");
  await id("forge-refresh").click();
  await expect(id("forge-page-all")).toContainText(/Paused until \d\d:\d\d/);
  await expect(id("forge-row")).toContainText(title);
});

test("failed stack lookup blocks merge until retry and shows parent without a linked chat", async ({ page, baseURL }) => {
  const { open, id, state } = await fixture(page, baseURL!, "stack");
  await open();
  await expect(id("pr-panel").getByText("Retry stack lookup")).toBeVisible();
  await expect(id("pr-merge")).toBeDisabled();
  state.stackFailure = false;
  await id("pr-panel").getByText("Retry stack lookup").click();
  await expect(id("pr-panel")).toContainText(/#7.*#9/s);
  await expect(id("pr-merge")).toBeDisabled();
});

test("review shows results from a responding environment while another remains silent", async ({ page, baseURL }) => {
  const peer = await startPeer();
  const blocked = Promise.withResolvers<void>();
  let hold = false;
  const waiting: (() => void)[] = [];
  try {
    const invitation = peer.invitation();
    await page.routeWebSocket((url) => url.host === invitation.host && url.pathname === "/ws", (route) => {
      const server = route.connectToServer();
      server.onMessage((data) => {
        if (!hold) return route.send(data);
        waiting.push(() => route.send(data));
        blocked.resolve();
      });
    });
    const { id } = await fixture(page, baseURL!);
    await pairInSettings(page, invitation.href);
    hold = true;
    await id("nav-review").click();
    await blocked.promise;
    await expect(id("forge-row")).toContainText(title);
    await expect(id("forge-refresh")).toHaveAttribute("aria-busy", "true");
    hold = false;
    for (const pass of waiting) pass();
    await expect(id("forge-refresh")).not.toHaveAttribute("aria-busy", "true");
    await expect(id("forge-row")).toHaveCount(1);
  } finally {
    await peer.stop();
  }
});

test("chat scroll and input stay independent of a pending review and a long discussion", async ({ page, baseURL }) => {
  await page.setViewportSize({ width: 1440, height: 800 });
  const { id, started, release } = await fixture(page, baseURL!, "reading");
  await selectSeededThread(page);
  await id("details-links").click();
  await id("details-pr-open").click();
  await expect(id("pr-panel")).toBeVisible();
  await started;
  const chat = id("conversation");
  const editor = id("composer-input").locator("textarea");
  const older = chat.getByText("Read message 0", { exact: true });
  await expect(chat.getByText("Read message 59", { exact: true })).toBeInViewport();
  await chat.hover();
  await page.mouse.wheel(0, -20000);
  await expect(older).toBeInViewport();
  await editor.fill("Keep this draft");
  await expect(id("composer-input")).toContainText("Keep this draft");
  const comments = id("pr-review-comment");
  await expect(comments.first()).toContainText("Review note 0");
  release();
  await expect(comments.first()).toBeVisible();
  await expect.poll(() => comments.count()).toBeLessThan(60);
  await expect(older).toBeInViewport();
  await expect(id("composer-input")).toContainText("Keep this draft");
  await id("pr-summary").hover();
  await page.mouse.wheel(0, 100000);
  await expect(id("pr-panel")).toContainText("Review note 299");
  await expect(older).toBeInViewport();
  await id("scroll-bottom").click();
  await expect(chat.getByText("Read message 59", { exact: true })).toBeInViewport();
});

test("coming back to a pull request's code builds the summary only when it is asked for", async ({ page, baseURL }) => {
  const { open, id } = await fixture(page, baseURL!);
  await open();
  await id("pr-tab-changes").click();
  await expect(id("pr-changes")).toContainText("hello");
  await page.keyboard.press("Escape");
  await expect(id("review-page")).toHaveCount(0);
  await id("nav-review").click();
  await expect(id("pr-changes")).toContainText("hello");
  await expect(id("pr-summary")).toHaveCount(0);
  await id("pr-tab-summary").click();
  await expect(id("pr-summary")).toContainText("Check the boundary");
  await expect(id("pr-changes")).not.toBeVisible();
});

test("a watched head change keeps the displayed patch pinned until accepted", async ({ page, baseURL }) => {
  const { open, id, push, state } = await fixture(page, baseURL!, "watch");
  await open();
  await id("pr-tab-changes").click();
  await expect(id("pr-changes")).toContainText("hello");
  await id("pr-tab-summary").click();
  await expect(id("pr-changes")).not.toBeVisible();
  await id("pr-tab-changes").click();
  await expect(id("pr-changes")).toContainText("hello");
  expect(state.readCount).toBe(1);
  push();
  await expect(id("pr-new-commits")).toContainText("aaaaaaaa");
  await expect(id("pr-changes")).toContainText("hello");
  await id("pr-new-commits").getByText("Load new commits").click();
  await expect(id("pr-changes")).toContainText("changed");
  expect(state.readCount).toBe(2);
  await expect(id("pr-new-commits")).toHaveCount(0);
});

test("job repair only includes the selected failure", async ({ page, baseURL }) => {
  const { open, id, state } = await fixture(page, baseURL!);
  await open();
  await expect(id("pr-checks")).toContainText("2 of 3 checks failed");
  await fixJob(page);
  await expect(id("new-input")).toContainText("no marker found");
  await expect(id("new-input")).not.toContainText("lint");
  expect(state.logs).toMatchObject([{ name: "marker", url: job, expected_head_sha: sha }]);
  await expect(id("new-input")).not.toContainText("Check the boundary");
  expect(state.sent).toBe(0);
});

test("the list checks card repairs just the selected job", async ({ page, baseURL }) => {
  const { id, state } = await fixture(page, baseURL!);
  await id("nav-review").click();
  await expect(id("forge-caught-up")).toBeVisible();
  await id("forge-row-checks").hover();
  const card = id("forge-checks-popover");
  await expect(card).toContainText("2 of 3 checks failed");
  await card.getByText("marker", { exact: true }).hover();
  await card.getByTestId("pr-fix-check").click();
  await expect(id("new-input")).toContainText("no marker found");
  await expect(id("new-input")).not.toContainText("lint");
  expect(state.logs).toMatchObject([{ name: "marker", url: job, expected_head_sha: sha }]);
  expect(state.sent).toBe(0);
});

test("the sidebar row card lists the PR with its state and leading signal from the snapshot", async ({ page, baseURL }, testInfo) => {
  const { id, snapshot, push, state } = await fixture(page, baseURL!, "watch");
  const row = id("sidebar").getByRole("button", { name: seededThread, exact: true });
  const line = id("thread-hint-links").getByTestId("thread-hint-link");
  const stateWord = line.getByTestId("thread-hint-link-state");
  const signal = line.getByTestId("thread-hint-link-signal");
  const show = async (shot: string) => {
    await row.hover();
    await expect(line).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath(`${shot}.png`) });
  };
  const update = async (change: () => void, shot: string) => {
    await page.mouse.move(600, 400);
    await expect(line).toHaveCount(0);
    change();
    push();
    await show(shot);
  };
  await show("open-failing");
  await expect(line).toHaveCount(1);
  await expect(stateWord).toHaveText("Open");
  await expect(line).toContainText("#9");
  await expect(line).toContainText(title);
  await expect(signal).toHaveAttribute("aria-label", "Checks · Failed");
  await expect(id("thread-hint-detail")).not.toContainText("#9");
  await update(() => Object.assign(snapshot, { mergeability: "conflicting", review_decision: "changes-requested" }), "conflicts");
  await expect(signal).toHaveAttribute("aria-label", "Merge conflicts");
  await update(() => Object.assign(snapshot, { mergeability: "mergeable", is_draft: true, checks_state: "pending", review_decision: null }), "draft");
  await expect(stateWord).toHaveText("Draft");
  await expect(signal).toHaveAttribute("aria-label", "Checks · Pending");
  await update(() => Object.assign(snapshot, { state: "merged", is_draft: false, merged_at: snapshot.updated_at }), "merged");
  await expect(stateWord).toHaveText("Merged");
  await expect(signal).toHaveCount(0);
  await expect(id("sidebar").locator('[data-testid^="thread-pull-requests-"]')).toHaveCount(0);
  expect(state.descriptions).toBe(0);
});

test("the thread summary repairs all failures and unresolved discussions on the PR checkout", async ({ page, baseURL }) => {
  const { id, state } = await fixture(page, baseURL!, "watch");
  await selectSeededThread(page);
  await id("details-links").click();
  await expect(id("pull-gate-checks")).toContainText("checks failed");
  await expect(id("pull-failed-check").first()).toContainText("View log");
  await expect(id("details-pr-fix")).toHaveText("Ask agent to fix");
  await id("details-pr-fix").click();
  await expect(id("pr-thread-draft")).toContainText("lab/failing");
  await expect(id("new-input")).toContainText(/marker.*no marker found.*lint.*Check the boundary/s);
  expect(state.logs[0]?.name).toBeNull();
  expect(state.sent).toBe(0);
});

test("cancelling worktree preparation does not redirect a late result", async ({ page, baseURL }) => {
  const { open, id, release, started, state } = await fixture(page, baseURL!, "hold");
  await open();
  await fixJob(page);
  await started;
  await expect(id("pr-preparing")).toBeVisible();
  await id("dialog-close").click();
  await expect(id("pr-preparing")).toHaveCount(0);
  release();
  await expect(id("pr-review-thread")).toBeVisible();
  expect(state.sent).toBe(0);
  await expect(id("pr-thread-draft")).toHaveCount(0);
});

test("skipped jobs remain visible in Checks", async ({ page, baseURL }) => {
  const { open, id } = await fixture(page, baseURL!, "skip");
  await open();
  await expect(id("pr-checks")).toContainText("1 skipped");
  await id("pr-checks-toggle").click();
  await expect(id("pr-checks")).toContainText("Skipped");
});

test("ready stays busy until the server snapshot confirms the action", async ({ page, baseURL }) => {
  const { id, open, started, release, actions } = await fixture(page, baseURL!, "slow");
  await open();
  await id("pr-mark-ready").click();
  await started;
  await expect(id("pr-mark-ready")).toContainText("Marking ready…");
  await expect(id("pr-mark-ready")).toBeDisabled();
  await expect(id("forge-row")).toContainText("Draft");
  release();
  await expect(id("pr-merge")).toBeEnabled();
  await expect(id("forge-row")).not.toContainText("Draft");
  expect(actions).toEqual(["ready"]);
});

test("close, reopen and merge update the open tab and the available actions", async ({ page, baseURL }) => {
  const { id, open, actions } = await fixture(page, baseURL!);
  await open();
  await id("pr-panel-options").click();
  await id("pr-action-close").click();
  await expect(id("confirm-dialog")).toContainText("#9");
  await id("confirm-accept").click();
  await expect(id("pr-state")).toHaveText("Closed");
  await expect(id("pr-merge")).toHaveCount(0);
  await id("pr-action-reopen").click();
  await expect(id("pr-merge")).toBeEnabled();
  await id("pr-merge").click();
  await expect(id("pr-merge")).toHaveAccessibleName("Merge into main?");
  await expect(id("pr-notice")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(id("pr-merge")).toHaveAccessibleName("Merge");
  await page.mouse.move(0, 0);
  await id("pr-merge").hover();
  await expect(page.getByText("Merge aaaaaaaa into main")).toBeVisible();
  await id("pr-merge").click();
  await expect(id("pr-merge")).toHaveAccessibleName("Merge into main?");
  await id("pr-merge").click();
  await expect(id("pr-state")).toHaveText("Merged");
  await expect(id("pr-merge")).toHaveCount(0);
  await id("pr-panel-options").click();
  await expect(id("pr-refresh")).toBeVisible();
  await expect(id("pr-action-close")).toHaveCount(0);
  expect(actions).toEqual(["close", "reopen", "merge"]);
});

test("off-head preparation never writes a repair task", async ({ page, baseURL }) => {
  const { id, open, state } = await fixture(page, baseURL!, "offHead");
  await open();
  await fixJob(page);
  await expect(id("pr-preparing")).toContainText("Could not prepare");
  await expect(id("pr-preparing-failure")).toContainText("different commit");
  await id("dialog-close").click();
  await expect(id("pr-preparing")).toHaveCount(0);
  await expect(id("pr-description")).toBeVisible();
  expect(state.sent).toBe(0);
});

test("a verified existing checkout is reused without a second worktree", async ({ page, baseURL }) => {
  const { id, open, state } = await fixture(page, baseURL!, "reuse");
  await selectSeededThread(page);
  await id("composer-input").click();
  await page.keyboard.insertText("Keep this text.");
  await open();
  await fixJob(page);
  await expect(id("thread-title")).toHaveAccessibleName(seededThread);
  await expect(id("composer-input")).toContainText(/Keep this text.*no marker found/s);
  expect(state.prepared).toBe(0);
  expect(state.sent).toBe(0);
});

test("a guide question goes to the floating chat and leaves a prepared worktree draft alone", async ({ page, baseURL }) => {
  const { id, open, state } = await fixture(page, baseURL!);
  const guides = async (enabled: boolean) =>
    expect((await call(baseURL!, "settings.update", { review_guides_enabled: enabled })).ok).toBe(true);
  await guides(true);
  try {
    await open();
    await fixJob(page);
    await expect(id("pr-thread-draft")).toBeVisible();
    await expect(id("new-input")).toContainText("no marker found");
    await open();
    await id("pr-guide-stop").getByText("Ask about this stop").click();
    await expect(id("pr-chat-input")).toContainText("Help me review “Look at the marker”");
    await expect(id("pr-chat-input")).not.toContainText("no marker found");
    expect(state.sent).toBe(0);
  } finally {
    await guides(false);
  }
});

for (const mode of ["conflict", "stack"] as const) {
  test(`speed merge is disabled for ${mode}`, async ({ page, baseURL }) => {
    const { id, open, actions } = await fixture(page, baseURL!, mode);
    await open();
    await page.keyboard.down("Shift");
    try {
      await id("forge-row").hover();
      await expect(id("forge-speed-merge")).toBeDisabled();
      await expect(id("forge-speed-close")).toBeEnabled();
      expect(actions).toEqual([]);
    } finally {
      await page.keyboard.up("Shift");
    }
  });
}

test("refresh preserves an armed merge and its button width", async ({ page, baseURL }) => {
  await page.clock.install();
  const { id, open, state, actions } = await fixture(page, baseURL!, "validate");
  await open();
  const merge = id("pr-merge");
  await expect(merge).toBeEnabled();
  const idle = await merge.boundingBox();
  await merge.click();
  await expect(merge).toHaveAccessibleName("Merge into main?");
  await id("pr-refresh").click();
  await expect(id("pr-refresh")).toBeEnabled();
  await expect(merge).toHaveAccessibleName("Merge into main?");
  await expect.poll(async () => (await merge.boundingBox())?.width).toBe(idle?.width);
  expect(state.validators).toEqual(["", "original"]);
  expect(actions).toEqual([]);
});

test("a merge confirmation expires and a cancelled close submits nothing", async ({ page, baseURL }) => {
  await page.clock.install();
  const { id, open, actions } = await fixture(page, baseURL!);
  await open();
  await id("pr-merge").click();
  await expect(id("pr-merge")).toHaveAccessibleName("Merge into main?");
  await page.clock.fastForward(3100);
  await expect(id("pr-merge")).toHaveAccessibleName("Merge");
  await id("pr-panel-options").click();
  await id("pr-action-close").click();
  await id("confirm-cancel").click();
  await expect(id("confirm-dialog")).toHaveCount(0);
  await expect(id("pr-state")).toHaveText("Open");
  expect(actions).toEqual([]);
});

test("Review stays open when the chat list arrives after it opens", async ({ page }) => {
  await afterFirstRun(page);
  const release = Promise.withResolvers<void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    const held: string[] = [];
    let holding = true;
    void release.promise.then(() => {
      holding = false;
      for (const data of held.splice(0)) route.send(data);
    });
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (holding && (frame.result?.threads || frame.stream === "env")) held.push(String(data));
      else route.send(data);
    });
  });
  await page.goto("/");
  await page.getByTestId("nav-review").click();
  await expect(page.getByTestId("review-page")).toBeVisible();
  release.resolve();
  await expect(page.getByTestId("sidebar").getByRole("button", { name: seededThread, exact: true })).toBeVisible();
  await expect(page.getByTestId("review-page")).toBeVisible();
});

test("returning to Review reuses the fresh list and description after the workspace identity arrives", async ({ page, baseURL }) => {
  const { open, id, state, push } = await fixture(page, baseURL!, "grouping");
  await open();
  await expect(id("pr-description")).toContainText("Check the marker.");
  const initial = [state.listings, state.descriptions];
  push();
  await selectSeededThread(page);
  await expect(id("pr-panel")).toHaveCount(0);
  await open();
  await expect(id("pr-description")).toContainText("Check the marker.");
  expect([state.listings, state.descriptions]).toEqual(initial);
});
