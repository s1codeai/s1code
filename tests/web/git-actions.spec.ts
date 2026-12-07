import { execFileSync } from "node:child_process";
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test, type WebSocketRoute } from "@playwright/test";
import { call } from "./daemon";

function git(cwd: string, ...args: string[]) {
  execFileSync("git", ["-C", cwd, "-c", "user.name=S1 Git Test", "-c", "user.email=git-test@example.invalid", ...args], {
    env: { PATH: process.env.PATH ?? "", GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" },
    stdio: "pipe",
  });
}

test("Git actions wait for the selected thread, worktree and reconnected session", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const sandbox = mkdtempSync(join(tmpdir(), "s1git-actions-"));
  const dirty = realpathSync(mkdtempSync(join(sandbox, "dirty-")));
  const clean = realpathSync(mkdtempSync(join(sandbox, "clean-")));
  const remote = join(dirty, "origin.git");
  const linked = join(sandbox, "linked");
  for (const cwd of [dirty, clean]) {
    git(cwd, "init", "-b", "main");
    git(cwd, "commit", "--allow-empty", "-m", "Initial commit");
  }
  git(dirty, "init", "--bare", "-b", "main", remote);
  git(dirty, "remote", "add", "origin", remote);
  git(dirty, "push", "-u", "origin", "main");
  git(dirty, "remote", "set-head", "origin", "main");
  writeFileSync(join(dirty, ".git", "info", "exclude"), "origin.git/\n");
  git(dirty, "worktree", "add", "-b", "linked", linked);
  git(linked, "commit", "--allow-empty", "-m", "Linked worktree commit");
  writeFileSync(join(dirty, "dirty.txt"), "uncommitted\n");
  const projects: string[] = [];
  const create = async (title: string, cwd: string) => {
    const project = await call<{ project_id: string }>(origin, "project.create", { name: `Git project for ${title}`, workspace_root: cwd, default_agent_id: "fake" });
    expect(project.ok).toBe(true);
    if (!project.result) throw new Error("Expected project ID");
    projects.push(project.result.project_id);
    const thread = await call<{ thread_id: string }>(origin, "thread.create", {
      project_id: project.result.project_id, agent_id: "fake", title,
    });
    expect(thread.ok).toBe(true);
    return thread.result?.thread_id;
  };
  await create("Actions dirty fixture", dirty);
  await create("Actions clean fixture", clean);

  let socket: WebSocketRoute | undefined;
  let hold: ReturnType<typeof Promise.withResolvers<void>> | undefined;
  let responses = 0;
  let pending = Promise.withResolvers<void>();
  let actions = 0;
  await page.routeWebSocket(/\/s1-dev\/socket\?/, (route) => {
    const server = route.connectToServer();
    socket = server;
    const requests = new Set<string>();
    route.onMessage((message) => {
      const request = JSON.parse(String(message)) as { op: string; id: string };
      if (request.op === "git.action.info") requests.add(request.id);
      if (["git.pull", "git.runStackedAction", "sourceControl.publishRepository"].includes(request.op)) actions += 1;
      server.send(message);
    });
    server.onMessage(async (message) => {
      const reply = JSON.parse(String(message)) as { id: string };
      if (requests.delete(reply.id) && hold) {
        responses += 1;
        if (responses === 2) pending.resolve();
        await hold.promise;
      }
      route.send(message);
    });
  });
  const id = (name: string) => page.getByTestId(name);
  const rows = ["git", "changes-git"];
  const select = async (title: string) => {
    await id("sidebar").getByText(title, { exact: true }).click();
    await expect(id("thread-title")).toHaveText(title);
  };
  const waitForActions = async (label: string) => {
    for (const prefix of rows) await expect(id(`${prefix}-action-primary`)).toHaveText(label);
  };
  const checkPending = async () => {
    await pending.promise;
    const dispatched = actions;
    for (const prefix of rows) {
      const primary = id(`${prefix}-action-primary`);
      const menu = id(`${prefix}-action-menu`);
      await expect(primary).toBeDisabled();
      await expect(menu).toBeDisabled();
      await primary.evaluate((node: HTMLElement) => node.click());
      await menu.evaluate((node: HTMLElement) => node.click());
    }
    await expect(id("git-commit-dialog")).toBeHidden();
    await expect(id("publish-repository-dialog")).toBeHidden();
    expect(actions).toBe(dispatched);
  };
  const pause = () => {
    responses = 0;
    hold = Promise.withResolvers<void>();
    pending = Promise.withResolvers<void>();
  };
  const resume = () => { hold?.resolve(); hold = undefined; };

  await page.goto("/");
  await select("Actions clean fixture");
  await id("toggle-details").click();
  const openChanges = async () => {
    await id("toggle-workbench").click();
    await id("launch-changes").click();
    await expect(id("diff-panel")).toBeVisible();
  };
  await openChanges();
  await waitForActions("Publish repository");
  await select("Actions dirty fixture");
  await openChanges();
  await waitForActions("Commit & push");
  try {
    pause();
    await select("Actions clean fixture");
    await checkPending();
    resume();
    await waitForActions("Publish repository");

    await select("Actions dirty fixture");
    await waitForActions("Commit & push");
    pause();
    await id("composer-branch-picker").click();
    await id("branch-picker-ref-linked").click();
    await expect(id("details-checkout")).toContainText("linked");
    await checkPending();
    resume();
    await waitForActions("Push");

    pause();
    if (!socket) throw new Error("Expected a client connection to the daemon");
    await socket.close();
    await checkPending();
    resume();
    await waitForActions("Push");
  } finally {
    resume();
    for (const project_id of projects) await call(origin, "project.remove", { project_id });
    rmSync(sandbox, { recursive: true, force: true });
  }
});
