import { execFileSync } from "node:child_process";
import { expect, test, type Page } from "@playwright/test";
import { call } from "./daemon";

type Snapshot = {
  projects: { project_id: string; workspace_root: string }[];
  threads: { project_id: string; title: string; archived?: boolean; worktree_path?: string | null }[];
};

function git(root: string, ...args: string[]) {
  return execFileSync("git", ["-c", "user.name=S1 Web Spec", "-c", "user.email=web-spec@example.invalid", "-C", root, ...args], {
    env: { PATH: process.env.PATH ?? "", GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" },
    encoding: "utf8",
    stdio: ["ignore", "pipe", "ignore"],
  }).trim();
}

async function activeCheckout(page: Page, origin: string) {
  const title = (await page.getByTestId("thread-title").innerText()).trim();
  const snapshot = await call<Snapshot>(origin, "env.subscribe");
  const thread = snapshot.result?.threads.find((candidate) => candidate.title === title && !candidate.archived);
  const project = snapshot.result?.projects.find((candidate) => candidate.project_id === thread?.project_id);
  const root = thread?.worktree_path ?? project?.workspace_root;
  if (!root) throw new Error(`no checkout for ${title}`);
  return root;
}

test("Refresh in the Diff panel picks up a commit made outside the app", async ({ page, baseURL }) => {
  await page.goto("/");
  const root = await activeCheckout(page, baseURL ?? "");
  git(root, "push", "--quiet", "--set-upstream", "origin", "HEAD");
  await page.reload();

  await page.getByTestId("toggle-details").click();
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-changes").click();
  await expect(page.getByTestId("diff-panel")).toBeVisible();
  await page.getByTestId("changes-git-action-menu").click();
  await expect(page.getByTestId("changes-git-action-push-only")).toBeDisabled();
  await expect(page.getByTestId("changes-git-action-create-pr")).toBeDisabled();
  await page.keyboard.press("Escape");

  git(root, "commit", "--quiet", "--allow-empty", "-m", "Commit made outside s1code");
  await page.getByTestId("diff-refresh").click();
  await page.getByTestId("changes-git-action-menu").click();
  await expect(page.getByTestId("changes-git-action-push-only")).toBeEnabled();
  await page.keyboard.press("Escape");
  git(root, "push", "--quiet", "origin", "HEAD");
});

test("Pull reports an update and a branch that is already synchronized", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  await page.goto("/");
  const root = await activeCheckout(page, origin);
  git(root, "add", "--", ".");
  git(root, "commit", "--quiet", "--allow-empty", "-m", "Commit the seeded fixture");
  git(root, "push", "--quiet", "--set-upstream", "origin", "main");
  const advanced = git(root, "commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "Remote change");
  git(root, "push", "--quiet", "origin", `${advanced}:refs/heads/main`);
  await page.reload();
  await page.getByTestId("toggle-details").click();
  const primary = page.getByTestId("git-action-primary");
  const toast = page.getByTestId("toast");
  await expect(primary).toHaveText("Pull");
  await primary.click();
  await expect(toast.getByText("Pulled", { exact: true })).toBeVisible();
  await expect(toast.getByText("Updated main from origin/main", { exact: true })).toBeVisible();
  await expect(primary).toHaveText("Commit");

  const settings = await call(origin, "settings.update", { automatic_git_fetch_interval: 0 });
  expect(settings.ok).toBe(true);
  try {
    const stale = git(root, "commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "Stale remote-tracking commit");
    git(root, "update-ref", "refs/remotes/origin/main", stale);
    await page.reload();
    await expect(primary).toHaveText("Pull");
    await primary.click();
    await expect(toast.getByText("Already up to date", { exact: true })).toBeVisible();
    await expect(toast.getByText("main is already synchronized.", { exact: true })).toBeVisible();
  } finally {
    const restored = await call(origin, "settings.update", { automatic_git_fetch_interval: 30000 });
    expect(restored.ok).toBe(true);
  }
});

test("Restoring local branch drift and switching intentionally through the picker", async ({ page, baseURL }) => {
  await page.goto("/");
  const title = (await page.getByTestId("thread-title").innerText()).trim();
  const snapshot = await call<Snapshot>(baseURL ?? "", "env.subscribe");
  const thread = snapshot.result?.threads.find((candidate) => candidate.title === title && !candidate.archived);
  const project = snapshot.result?.projects.find((candidate) => candidate.project_id === thread?.project_id);
  const root = project?.workspace_root;
  if (!root || thread?.worktree_path) throw new Error(`no local checkout for ${title}`);
  const trigger = page.getByTestId("composer-branch-picker");
  await expect(trigger).toContainText("main");
  git(root, "switch", "-c", "web-picker-branch");
  await expect(trigger).toContainText("web-picker-branch");
  await page.getByTestId("composer-input").click();
  await page.keyboard.insertText("Continue on the original branch");
  await expect(page.getByTestId("branch-drift")).toContainText("Branch changed from main");
  await page.getByTestId("branch-drift-restore").click();
  await expect(trigger).toContainText("main");
  await expect(page.getByTestId("branch-drift")).toHaveCount(0);

  await trigger.click();
  await page.getByTestId("branch-picker-ref-web-picker-branch").click();
  await expect(trigger).toContainText("web-picker-branch");
  await expect(page.getByTestId("branch-drift")).toHaveCount(0);
  await trigger.click();
  await page.getByTestId("branch-picker-ref-main").click();
  await expect(trigger).toContainText("main");
});

test("Automatic pull respects the project override and reports the fast-forward", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  await page.goto("/");
  const root = await activeCheckout(page, origin);
  const snapshot = await call<Snapshot>(origin, "env.subscribe");
  const project = snapshot.result?.projects.find(({ workspace_root }) => workspace_root === root);
  if (!project) throw new Error("missing workspace project");
  git(root, "add", "--", ".");
  git(root, "commit", "--quiet", "--allow-empty", "-m", "Prepare automatic pull fixture");
  git(root, "push", "--quiet", "--set-upstream", "origin", "main");
  git(root, "remote", "set-head", "origin", "main");
  const id = (key: string) => page.getByTestId(key);
  try {
    await id("nav-search").click();
    await id("search-command").getByRole("textbox").fill("Automatically pull");
    await id("search-dialog").getByText("Automatically pull", { exact: true }).click();
    await expect(id("settings-auto-pull")).not.toBeChecked();
    await id("settings-auto-pull").click();
    await expect(id("settings-auto-pull")).toBeChecked();
    await id("settings-back").click();

    const workspace = id("sidebar").getByRole("button", { name: "repo", exact: true });
    const menu = id("workspace-menu-auto-pull");
    await workspace.click({ button: "right" });
    await menu.hover();
    await expect(id("workspace-auto-pull-default")).toHaveText("Use default (On)");
    await id("workspace-auto-pull-off").click();
    await expect(menu).toBeHidden();
    await workspace.click({ button: "right" });
    await expect(menu).toContainText("Off");
    const advanced = git(root, "commit-tree", "HEAD^{tree}", "-p", "HEAD", "-m", "Automatic pull change");
    git(root, "push", "--quiet", "origin", `${advanced}:refs/heads/main`);

    await menu.hover();
    await id("workspace-auto-pull-default").click();
    const toast = id("toast");
    await expect(toast.getByText("Pulled repo", { exact: true })).toBeVisible();
    await expect(toast.getByText("Updated main from origin/main", { exact: true })).toBeVisible();
    expect(git(root, "rev-parse", "HEAD")).toBe(advanced);
  } finally {
    const restored = await call(origin, "settings.update", {
      default_auto_pull: false, project_auto_pull: { project_id: project.project_id, enabled: null },
    });
    expect(restored.ok).toBe(true);
  }
});

test("the commit graph refreshes from Git refs before and after a daemon reconnect", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  await page.goto("/");
  const root = await activeCheckout(page, origin);
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-history").click();
  const graph = page.getByTestId("history-panel");
  await expect(graph).toBeVisible();
  await expect(graph.getByTestId("history-scroll")).toBeVisible();

  const advance = (message: string) => {
    const previous = git(root, "rev-parse", "HEAD");
    const next = git(root, "commit-tree", "HEAD^{tree}", "-p", previous, "-m", message);
    git(root, "update-ref", "HEAD", next, previous);
    return message;
  };
  const before = advance("Update the graph from outside s1code");
  await expect(graph.getByText(before, { exact: true })).toBeVisible();

  const reconnected = page.waitForEvent("websocket", (socket) => new URL(socket.url()).pathname === "/s1-dev/socket");
  expect((await call(origin, "daemon.restart")).ok).toBe(true);
  await reconnected;
  await expect(graph.getByText(before, { exact: true })).toBeVisible();
  const after = advance("Update the graph after reconnect");
  await expect(graph.getByText(after, { exact: true })).toBeVisible();
});
