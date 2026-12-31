import { expect, test, type Page } from "@playwright/test";
import { openSeededThread } from "./checkout";

type Request = { op: string; params: Record<string, unknown> };
type Reply = (result: unknown) => void;

async function intercept(page: Page, handle: (request: Request, reply: Reply, forward: (params?: object) => void) => void, agents?: object[], dirtyFiles?: number) {
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    if (agents || dirtyFiles !== undefined) server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (agents && frame.result?.env_seq != null) frame.result.agents = agents;
      if (agents && frame.event?.agents) frame.event.agents = agents;
      if (dirtyFiles !== undefined) {
        for (const thread of frame.result?.threads ?? (frame.event?.thread ? [frame.event.thread] : [])) {
          thread.git_status = { ...thread.git_status, branch: "main", dirty_files: dirtyFiles, ahead: 0, behind: 0 };
        }
      }
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const request = JSON.parse(String(data));
      const reply = (result: unknown) => route.send(JSON.stringify({ id: request.id, ok: true, result }));
      handle(request, reply, (params) => server.send(params ? JSON.stringify({ ...request, params }) : data));
    });
  });
}

const gitInfo = {
  repo: true, branch: "topic", dirty_files: 1, ahead: 0, behind: 0, has_upstream: false, has_remote: false,
  is_default_branch: false, ahead_of_default: 0, can_generate: false, merging: false, busy: false,
};

for (const dirty of [false, true]) {
  test(`a delayed Git action keeps the changes row in place on a ${dirty ? "modified" : "clean"} checkout`, async ({ page }) => {
    await page.setViewportSize({ width: 1800, height: 900 });
    const info = Promise.withResolvers<void>();
    const dirtyFiles = Number(dirty);
    await intercept(page, ({ op }, reply, forward) => {
      if (op !== "git.action.info") return forward();
      void info.promise.then(() => reply({ ...gitInfo, dirty_files: dirtyFiles, has_remote: true, has_upstream: true }));
    }, undefined, dirtyFiles);
    await openSeededThread(page);
    const action = page.getByTestId("changes-git-action-primary");
    if (!dirty) {
      await page.getByTestId("toggle-workbench").click();
      await page.getByTestId("launch-changes").click();
      await expect(action).toHaveAccessibleName("Loading Git actions…");
    }
    await page.getByTestId("tools-expand").click();
    const changes = page.getByTestId("tools-row-changes");
    const primary = page.getByTestId("tools-git-action-primary");
    await expect(changes).toBeVisible();
    const top = (await changes.boundingBox())!.y;
    if (dirty) await expect(primary).toBeDisabled();
    else await expect(primary).toHaveCount(0);
    info.resolve();
    if (dirty) await expect(primary).toHaveText("Commit");
    else {
      await expect(action).toHaveAccessibleName("Up to date");
      await expect(primary).toHaveCount(0);
    }
    await expect.poll(async () => (await changes.boundingBox())?.y).toBe(top);
  });
}

test("the commit dialog accepts a message while waiting for files and ignores a closed request", async ({ page }) => {
  const first = Promise.withResolvers<Reply>();
  const second = Promise.withResolvers<Reply>();
  let requests = 0;
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "git.action.info") reply(gitInfo);
    else if (op === "git.diff" && params.stat_only) (requests++ ? second : first).resolve(reply);
    else forward();
  });
  const id = (key: string) => page.getByTestId(key);
  await openSeededThread(page);
  await id("toggle-workbench").click();
  await id("launch-changes").click();
  const commit = id("changes-git-action-primary");
  await expect(commit).toHaveAccessibleName("Commit");
  await commit.click();
  const stale = await first.promise;
  const dialog = id("git-commit-dialog");
  await expect(dialog).toBeVisible();
  await id("dialog-close").click();
  await expect(dialog).toBeHidden();
  await commit.click();
  const current = await second.promise;
  const message = id("git-commit-message").locator("textarea");
  await message.fill("Keep this subject");
  await expect(id("git-commit-confirm")).toBeDisabled();
  const diff = (path: string) => ({ files: [{ path, status: "modified", additions: 1, deletions: 0 }], patch: "" });
  stale(diff("old.txt"));
  current(diff("current.txt"));
  await expect(id("git-include-current.txt")).toBeVisible();
  await expect(id("git-include-old.txt")).toHaveCount(0);
  await expect(message).toHaveValue("Keep this subject");
  await expect(id("git-commit-confirm")).toBeEnabled();
  await id("dialog-close").click();
});

test("view conflicts opens the diff immediately and uses its own file list", async ({ page }) => {
  const pending = Promise.withResolvers<Reply>();
  const requests: boolean[] = [];
  let clicked = false;
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "git.action.info") reply({ ...gitInfo, merging: true, unresolved_conflicts: true });
    else if (op === "git.diff" && !clicked && params.stat_only) {
      reply({ files: [{ path: "conflict.txt", status: "conflicted", additions: 1, deletions: 0 }], patch: "" });
    } else if (op === "git.diff" && clicked) {
      requests.push(!!params.stat_only);
      pending.resolve(reply);
    } else forward();
  });
  await openSeededThread(page);
  await page.getByTestId("details-changes").click();
  await expect(page.getByTestId("changes-summary-file-conflict.txt")).toBeVisible();
  await expect(page.getByTestId("tools-git-resolve")).toHaveText("Ask agent to resolve conflicts");
  await page.getByTestId("tools-git-resolve-menu").click();
  const action = page.getByTestId("tools-git-view-conflicts");
  await expect(action).toHaveAccessibleName("View conflicts");
  clicked = true;
  await action.click();
  const send = await pending.promise;
  await expect(page.getByTestId("diff-panel")).toBeVisible();
  expect(requests).toEqual([false]);
  send({ files: [{ path: "conflict.txt", status: "conflicted", additions: 1, deletions: 0 }],
    patch: "diff --git a/conflict.txt b/conflict.txt\n--- a/conflict.txt\n+++ b/conflict.txt\n@@ -0,0 +1 @@\n+change\n" });
  await expect(page.getByTestId("diff-file-conflict.txt")).toBeVisible();
});

test("the changes card commits with the message typed in place", async ({ page }) => {
  const commit = Promise.withResolvers<Record<string, unknown>>();
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "git.action.info") reply({ ...gitInfo, can_generate: true });
    else if (op === "git.runStackedAction") commit.resolve(params);
    else forward();
  }, undefined, 1);
  await openSeededThread(page);
  const id = (name: string) => page.getByTestId(name);
  await id("details-changes").click();
  await expect(id("details-panel")).toContainText("Uncommitted · 1 file");
  await id("changes-commit-message").locator("textarea").fill("Fold the rail cards");
  await id("tools-git-action-primary").click();
  expect((await commit.promise).commitMessage).toBe("Fold the rail cards");
  await expect(id("changes-commit-message")).toBeVisible();
});

test("reviewing worktrees opens immediately but only the current preview enables removal", async ({ page }) => {
  const first = Promise.withResolvers<Reply>();
  const second = Promise.withResolvers<Reply>();
  let previews = 0;
  let removals = 0;
  await intercept(page, ({ op }, reply, forward) => {
    if (op === "worktree.list") reply({ worktrees: [{
      project_id: "prj_test", project_name: "Test repository", path: "/fixture/topic", branch: "topic", threads: [], orphan: true,
    }] });
    else if (op === "worktree.bulk_preview") (previews++ ? second : first).resolve(reply);
    else if (op === "worktree.bulk_remove") { removals++; reply([]); }
    else forward();
  });
  const id = (key: string) => page.getByTestId(key);
  await openSeededThread(page);
  await id("nav-settings").click();
  await id("settings-nav-worktrees").click();
  await id("worktree-list-open").click();
  const review = id("worktree-bulk-prj_test");
  await review.click();
  const stale = await first.promise;
  const dialog = id("worktree-bulk-dialog");
  await expect(dialog).toBeVisible();
  await expect(id("worktree-bulk-confirm")).toBeDisabled();
  await page.keyboard.press("ControlOrMeta+Enter");
  await dialog.getByTestId("dialog-close").click();
  await expect(dialog).toBeHidden();
  await review.click();
  const current = await second.promise;
  stale([{ path: "/fixture/old", branch: "old", ticket: "old" }]);
  current([{ path: "/fixture/topic", branch: "topic", ticket: "current" }]);
  await expect(id("worktree-bulk-confirm")).toBeEnabled();
  await expect(dialog).toContainText("topic");
  await expect(dialog).not.toContainText("old");
  expect(removals).toBe(0);
});

test("sharing opens its local controls without presenting an unchecked client list as empty", async ({ page }) => {
  const access = Promise.withResolvers<() => void>();
  await intercept(page, ({ op }, _reply, forward) => {
    if (op === "remote.access") access.resolve(forward);
    else forward();
  });
  await openSeededThread(page);
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-machines").click();
  const read = await access.promise;
  await expect(page.getByTestId("sharing-machine")).toBeVisible();
  await expect(page.getByTestId("sharing-clients")).toBeVisible();
  await expect(page.getByTestId("sharing-clients-empty")).toHaveCount(0);
  await expect(page.getByTestId("sharing-create")).toBeDisabled();
  read();
  await expect(page.getByTestId("sharing-no-access")).toBeVisible();
  await expect(page.getByTestId("sharing-create")).toHaveCount(0);
});

test("closing a terminal removes its tab before the host reports the foreground process", async ({ page }) => {
  const listing = Promise.withResolvers<Reply>();
  const closed = Promise.withResolvers<string>();
  const input = Promise.withResolvers<void>();
  const writes: { data: string; reply: Reply }[] = [];
  const terminal = { terminal_id: "term_close", thread_id: "", cwd: "/checkout" };
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "terminal.open") {
      terminal.thread_id = String(params.thread_id);
      reply(terminal);
    } else if (op === "terminal.attach") reply({ terminal, start: 0, data: "Ready" });
    else if (op === "terminal.list") listing.resolve(reply);
    else if (op === "terminal.write") {
      writes.push({ data: String(params.data), reply });
      if (writes.length === 2) input.resolve();
    }
    else if (op === "terminal.close") {
      closed.resolve(String(params.terminal_id));
      reply({});
    } else if (op === "terminal.resize" || op === "terminal.detach") reply({});
    else forward();
  });
  await openSeededThread(page);
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-terminal").click();
  await expect(page.getByTestId("terminal-view")).toContainText("Ready");
  await page.keyboard.press("a");
  await page.keyboard.press("b");
  await input.promise;
  expect(writes.map(({ data }) => data)).toEqual(["a", "b"]);
  await page.getByTestId("tab-terminal-term_close").hover();
  await page.getByTestId("tab-terminal-term_close-close").click();
  const release = await listing.promise;
  await expect(page.getByTestId("terminal-panel")).toHaveCount(0);
  for (const { reply } of writes) reply({});
  release([terminal]);
  expect(await closed.promise).toBe(terminal.terminal_id);
});

test("cancelling a foreground process close restores its terminal without killing it", async ({ page }) => {
  const terminal = { terminal_id: "term_busy", thread_id: "", cwd: "/checkout", process: "editor" };
  const closed: unknown[] = [];
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "terminal.list") {
      terminal.thread_id = String(params.thread_id);
      reply([terminal]);
    } else if (op === "terminal.attach") reply({ terminal, start: 0, data: "Editing" });
    else if (op === "terminal.close") {
      closed.push(params.terminal_id);
      reply({});
    } else if (op === "terminal.resize" || op === "terminal.detach") reply({});
    else forward();
  });
  await openSeededThread(page);
  await page.getByTestId("details-terminal").click();
  const view = page.getByTestId("terminal-view");
  await expect(view).toContainText("Editing");
  await page.getByTestId("tab-terminal-term_busy").hover();
  await page.getByTestId("tab-terminal-term_busy-close").click();
  await expect(page.getByTestId("confirm-dialog")).toContainText("editor");
  await page.getByTestId("confirm-cancel").click();
  await expect(view).toContainText("Editing");
  expect(closed).toEqual([]);
});

test("restarting an exited terminal immediately accepts input in the same tab", async ({ page }) => {
  const open = Promise.withResolvers<Reply>();
  const written = Promise.withResolvers<unknown>();
  const exited = { terminal_id: "term_old", thread_id: "", cwd: "/checkout" };
  const next = { ...exited, terminal_id: "term_new" };
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "terminal.list") {
      next.thread_id = exited.thread_id = String(params.thread_id);
      reply([exited]);
    } else if (op === "terminal.attach") {
      const old = params.terminal_id === exited.terminal_id;
      reply({ terminal: old ? { ...exited, exited: 0 } : next, start: 0, data: old ? "Old output" : "Fresh shell" });
    } else if (op === "terminal.open") open.resolve(reply);
    else if (op === "terminal.write") {
      written.resolve(params);
      reply({});
    } else if (op === "terminal.detach" || op === "terminal.resize") reply({});
    else forward();
  });
  await openSeededThread(page);
  await page.getByTestId("details-terminal").click();
  await page.getByTestId("terminal-reopen").click();
  const resolve = await open.promise;
  await expect(page.getByTestId("terminal-exited")).toHaveCount(0);
  await expect(page.getByTestId("terminal-view")).not.toContainText("Old output");
  await page.keyboard.press("x");
  resolve(next);
  await expect(page.getByTestId("terminal-view")).toContainText("Fresh shell");
  expect(await written.promise).toMatchObject({ terminal_id: next.terminal_id, data: "x" });
});

async function openWelcome(page: Page) {
  const id = (key: string) => page.getByTestId(key);
  await openSeededThread(page);
  await id("nav-settings").click();
  await id("settings-nav-about").click();
  await id("about-open-welcome").click();
  await expect(id("welcome-skip")).toBeVisible();
  return id;
}

const missing = (kind: string) => ({
  agent_id: kind, name: kind, kind, enabled: true, available: false, status: "not_installed",
  health: { installed: false, state: "error", auth: { status: "unknown", type: "", label: "", email: "" }, message: "cli_missing" },
});

const signedOut = (kind: string, name: string) => ({
  agent_id: kind, name, kind, enabled: true, available: false, status: "unauthenticated",
  health: { installed: true, state: "warning", executable: `/bin/${kind}`, auth: { status: "unauthenticated", type: "", label: "", email: "" }, message: "sign_in_required" },
});

const signedIn = (kind: string, name: string) => ({
  agent_id: kind, name, kind, enabled: true, available: true, status: "ready",
  health: { installed: true, state: "ready", executable: `/bin/${kind}`, auth: { status: "authenticated", type: "", label: "", email: "" } },
});

test("the Welcome project list only mounts nearby rows and keeps choices as its rows are recycled", async ({ page }) => {
  const now = Date.now();
  const candidates = Array.from({ length: 420 }, (_, index) => ({
    path: `/projects/sample-${index}`, title: `Sample workspace ${index + 1}`, project_id: index === 1 ? "already_imported" : null,
    sources: ["codex"], thread_count: index + 3, recent_thread_count: index + 3, last_active_at: now - index * 1000,
    git: { remote_key: null, repository: null },
  }));
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "agent.workspaceCatalog" && params.catalog === "agent_sessions") {
      reply({ candidates, truncated: false, scanned_at: now });
    } else forward();
  }, [signedIn("codex", "Codex")]);
  const id = await openWelcome(page);
  await expect(id("welcome-sentence")).toHaveAccessibleName("Use Codex, bring my 419 recent workspaces, ask me before every step.");
  await id("sentence-token-projects").click();
  const row = (index: number) => id(`welcome-project-/projects/sample-${index}`);
  await expect(row(0)).toBeInViewport();
  await expect(row(0)).toHaveRole("checkbox");
  await expect(row(1)).toHaveCount(0);
  await expect(row(210)).toHaveCount(0);
  await expect(row(0)).toBeChecked();
  await row(0).click();
  await expect(row(0)).not.toBeChecked();
  await expect(id("welcome-sentence")).toHaveAccessibleName(/bring my 418 recent workspaces,/);
  await row(2).hover();
  await page.mouse.wheel(0, 20000);
  await expect(row(419)).toBeInViewport();
  await expect(row(0)).not.toBeInViewport();
  await expect(row(419)).toBeChecked();
  await expect(row(419)).toContainText("Sample workspace 420");
  await page.mouse.wheel(0, -20000);
  await expect(row(0)).toBeInViewport();
  await expect(row(0)).not.toBeChecked();
  await expect(row(2)).toBeChecked();
});

test("Welcome lists no agent it could not find and offers only installs s1code can run", async ({ page }) => {
  const requests: string[] = [];
  const kinds = ["opencode", "pi", "dsh", "acp", "claude", "codex", "agy", "grok"];
  await intercept(page, ({ op }, _reply, forward) => {
    if (op === "provider.setup.terminal" || op === "provider.install.start") requests.push(op);
    else forward();
  }, kinds.map(missing));
  const id = await openWelcome(page);
  await expect(id("welcome-sentence")).toHaveAccessibleName("Use");
  for (const kind of ["claude", "codex", "agy", "grok"]) await expect(id(`welcome-install-${kind}`)).toBeVisible();
  for (const kind of ["opencode", "pi", "dsh", "acp"]) await expect(id(`welcome-install-${kind}`)).toHaveCount(0);
  for (const kind of kinds) await expect(id(`sentence-token-agent:${kind}`)).toHaveCount(0);
  await expect(id("welcome-key")).toHaveCount(0);
  await expect(id("welcome")).not.toContainText("Not found");
  await id("welcome-link-others").click();
  for (const kind of ["opencode", "pi", "dsh"]) await expect(id(`welcome-guide-${kind}`)).toBeVisible();
  await expect(id("welcome-guide-acp")).toHaveCount(0);
  await id("welcome-link-locateAny").click();
  await expect(id("provider-row-acp")).toBeVisible();
  await expect(id("welcome")).toHaveCount(0);
  expect(requests).toEqual([]);
});

test("setup terminals keep input on the right session when another setup is cancelled", async ({ page }) => {
  const first = Promise.withResolvers<Reply>();
  const signIn = Promise.withResolvers<Reply>();
  const closed = Promise.withResolvers<string>();
  const received = Promise.withResolvers<unknown>();
  const terminal = { thread_id: "", terminal_id: "term_login", cwd: "/fixture" };
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "provider.setup.terminal") (params.instance_id === "opencode" ? first : signIn).resolve(reply);
    else if (op === "terminal.close") {
      closed.resolve(String(params.terminal_id));
      reply({});
    } else if (op === "terminal.write") {
      received.resolve(params);
      reply({});
    } else if (op === "terminal.attach") reply({ terminal, start: 0, data: "Sign-in prompt" });
    else if (op === "terminal.resize" || op === "terminal.detach") reply({});
    else forward();
  }, [signedOut("pi", "pi"), signedOut("opencode", "OpenCode")]);
  const id = await openWelcome(page);
  await expect(id("welcome-sentence")).toHaveAccessibleName("Use pi and OpenCode");
  await expect(id("welcome-key")).toHaveAccessibleName("Sign in to pi");
  await id("sentence-token-agent:opencode").click();
  await id("welcome-fix-opencode").click();
  const cancelled = await first.promise;
  await expect(id("provider-login-terminal")).toBeVisible();
  await expect(id("welcome-key")).toHaveAccessibleName("Sign in to OpenCode");
  await expect(id("welcome-key")).toBeDisabled();
  await id("welcome-link-cancel").click();
  await expect(id("provider-login-terminal")).toBeHidden();
  await expect(id("welcome-key")).toHaveAccessibleName("Sign in to pi");
  await id("welcome-key").click();
  const login = await signIn.promise;
  await expect(id("provider-login-terminal")).toBeVisible();
  await page.keyboard.press("x");
  cancelled({ ...terminal, terminal_id: "term_cancelled" });
  expect(await closed.promise).toBe("term_cancelled");
  login(terminal);
  await expect(id("provider-login-terminal")).toContainText("Sign-in prompt");
  expect(await received.promise).toMatchObject({ terminal_id: terminal.terminal_id, data: "x" });
  await id("welcome-link-cancel").click();
  await expect(id("provider-login-terminal")).toBeHidden();
});

test("a sign-in terminal on the agent page opens before the daemon answers and closes its late session", async ({ page }) => {
  const start = Promise.withResolvers<Reply>();
  const released = Promise.withResolvers<string>();
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "provider.setup.terminal") start.resolve(reply);
    else if (op === "terminal.close") {
      released.resolve(String(params.terminal_id));
      reply({});
    } else forward();
  }, [{
    agent_id: "pi", name: "pi", kind: "pi", enabled: true, available: false, status: "unauthenticated",
    health: { installed: true, state: "warning", auth: { status: "unauthenticated", type: "", label: "", email: "" } },
  }]);
  const id = (key: string) => page.getByTestId(key);
  await openSeededThread(page);
  await id("nav-settings").click();
  await id("settings-nav-agents").click();
  await id("provider-fix-pi").click();
  await expect(id("provider-detail-pi")).toBeVisible();
  const terminal = id("provider-login-terminal");
  await expect(terminal).toBeVisible();
  const reply = await start.promise;
  await id("provider-sign-in-cancel").click();
  await expect(terminal).toBeHidden();
  reply({ terminal_id: "term_signin", thread_id: "", cwd: "/checkout" });
  expect(await released.promise).toBe("term_signin");
  await expect(terminal).toBeHidden();
  await expect(id("provider-sign-in")).toBeVisible();
});

test("an open agent page follows installs and sign-ins that happen elsewhere", async ({ page }) => {
  const grok = (installed: boolean, auth: string) => ({
    agent_id: "grok", name: "Grok Build", kind: "grok", enabled: true, available: auth === "authenticated",
    status: installed ? (auth === "authenticated" ? "ready" : "unauthenticated") : "not_installed",
    health: { installed, state: installed ? "ready" : "error", auth: { status: auth, type: "", label: "", email: "" } },
  });
  const agents = [grok(false, "unknown")];
  const auth = { instance_id: "grok", flow_id: "flow", methods: ["grok"], authorization_url: null, interaction: null, expires_at: null };
  let next = { ...auth, phase: "failed", failure: "signInFailed", revision: 1 } as object;
  let checks = 0;
  let refreshed = Promise.withResolvers<void>();
  await intercept(page, ({ op, params }, reply, forward) => {
    if (op === "agent.refresh" && params.setup) {
      expect(params).toEqual({ limits_only: true, setup: true });
      checks += 1;
      forward({});
      refreshed.resolve();
    } else if (op === "provider.auth.start") reply(next);
    else if (op === "provider.auth.state") {
      if (params.after_revision == null) reply(next);
    } else forward();
  }, agents);
  const id = (key: string) => page.getByTestId(key);
  const comeBackWith = async (agent: object) => {
    await page.evaluate(() => {
      document.hasFocus = () => false;
      window.dispatchEvent(new Event("blur"));
    });
    agents[0] = agent as typeof agents[number];
    const before = checks;
    refreshed = Promise.withResolvers<void>();
    await page.evaluate(() => {
      document.hasFocus = () => true;
      window.dispatchEvent(new Event("focus"));
    });
    await refreshed.promise;
    expect(checks).toBe(before + 1);
  };
  await openSeededThread(page);
  await id("nav-settings").click();
  await id("settings-nav-agents").click();
  await expect(id("provider-row-grok")).toContainText("Not installed");
  await refreshed.promise;
  expect(checks).toBe(1);
  await expect(id("provider-fix-grok")).toHaveText("Install");
  await comeBackWith(grok(true, "unauthenticated"));
  await expect(id("provider-fix-grok")).toHaveAccessibleName("Sign in");
  await id("provider-fix-grok").click();
  await expect(id("provider-account")).toContainText("Sign-in didn’t finish");
  await comeBackWith(grok(true, "authenticated"));
  await expect(id("provider-account")).toContainText("Signed in");

  next = {
    ...auth, phase: "waiting", failure: null, revision: 3,
    interaction: { type: "deviceCode", id: "deviceCode", url: "https://accounts.x.ai/oauth2/device", userCode: "G2RN-ZHSQ" },
  };
  await id("provider-sign-in").click();
  await expect(id("provider-auth-code-grok")).toHaveText("G2RN-ZHSQ");
  await id("settings-nav-general").click();
  await expect(id("provider-auth-code-grok")).toHaveCount(0);
  await id("settings-nav-agents").click();
  await id("provider-row-grok").click();
  await expect(id("provider-auth-code-grok")).toHaveText("G2RN-ZHSQ");
});
