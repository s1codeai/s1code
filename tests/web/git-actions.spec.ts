import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test, type WebSocketRoute } from "@playwright/test";
import { git } from "./checkout";
import { call } from "./daemon";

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
  const pushed = await create("Actions dirty fixture", dirty);
  await create("Actions clean fixture", clean);

  let socket: WebSocketRoute | undefined;
  let hold: ReturnType<typeof Promise.withResolvers<void>> | undefined;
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
        pending.resolve();
        await hold.promise;
      }
      route.send(message);
    });
  });
  const id = (name: string) => page.getByTestId(name);
  const primary = id("changes-git-action-primary");
  const menu = id("changes-git-action-menu");
  const select = async (title: string) => {
    await id("sidebar").getByText(title, { exact: true }).click();
    await expect(id("thread-title")).toHaveText(title);
  };
  const waitForActions = async (label: string) => {
    await expect(primary).toHaveAccessibleName(label);
  };
  const checkPending = async () => {
    await pending.promise;
    const dispatched = actions;
    await expect(primary).toBeDisabled();
    await expect(menu).toBeDisabled();
    await primary.evaluate((node: HTMLElement) => node.click());
    await menu.evaluate((node: HTMLElement) => node.click());
    await expect(id("git-commit-dialog")).toBeHidden();
    await expect(id("publish-repository-dialog")).toBeHidden();
    expect(actions).toBe(dispatched);
  };
  const pause = () => {
    hold = Promise.withResolvers<void>();
    pending = Promise.withResolvers<void>();
  };
  const resume = () => { hold?.resolve(); hold = undefined; };

  await page.goto("/");
  await select("Actions clean fixture");
  const openChanges = async (path?: string) => {
    await id("details-changes").click();
    await expect(id("changes-summary")).toBeVisible();
    await expect(id("diff-panel")).toBeHidden();
    await id(path ? `changes-summary-file-${path}` : "toggle-workbench").click();
    await expect(id("diff-panel")).toBeVisible();
    await expect(id("changes-summary")).toBeHidden();
    if (path) await expect(id(`diff-file-${path}`)).toBeVisible();
  };
  await openChanges();
  await waitForActions("Publish repository");
  await select("Actions dirty fixture");
  await openChanges("dirty.txt");
  await waitForActions("Commit & push");
  await id("details-changes").click();
  await id("tools-git-action-menu").click();
  await id("tools-git-action-commit-only").click();
  await expect(id("git-commit-dialog")).toBeVisible();
  await id("dialog-close").click();
  await expect(id("git-commit-dialog")).toBeHidden();
  await expect(id("changes-summary")).toBeVisible();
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
    await expect(id("composer-branch-picker")).toContainText("linked");
    await checkPending();
    resume();
    await waitForActions("Push");

    pause();
    if (!socket) throw new Error("Expected a client connection to the daemon");
    await socket.close();
    await checkPending();
    resume();
    await waitForActions("Push");

    await primary.click();
    await waitForActions("Pushed");
    await menu.click();
    await id("changes-git-push-output").click();
    const output = id("git-push-output-dialog");
    await expect(output).toContainText("linked");
    expect((await call(origin, "thread.update", { thread_id: pushed, title: "Actions pushed fixture" })).ok).toBe(true);
    await expect(id("thread-title")).toHaveText("Actions pushed fixture");
    await expect(output).toBeVisible();
    await id("dialog-close").click();
    await expect(output).toBeHidden();
  } finally {
    resume();
    for (const project_id of projects) expect.soft((await call(origin, "project.remove", { project_id })).ok).toBe(true);
    rmSync(sandbox, { recursive: true, force: true });
  }
});
