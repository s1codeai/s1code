import { execFileSync } from "node:child_process";
import { expect, test } from "@playwright/test";
import { call } from "./daemon";

type Snapshot = {
  projects: { project_id: string; workspace_root: string }[];
  threads: { project_id: string; title: string; archived?: boolean; worktree_path?: string | null }[];
};

function git(root: string, ...args: string[]) {
  execFileSync("git", ["-c", "user.name=S1 Web Spec", "-c", "user.email=web-spec@example.invalid", "-C", root, ...args], {
    env: { PATH: process.env.PATH ?? "", GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" },
    stdio: "ignore",
  });
}

test("Refresh in the Diff panel picks up a commit made outside the app", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  await page.goto("/");
  const title = (await page.getByTestId("thread-title").innerText()).trim();
  const snapshot = await call<Snapshot>(origin, "env.subscribe");
  const thread = snapshot.result?.threads.find((candidate) => candidate.title === title && !candidate.archived);
  const project = snapshot.result?.projects.find((candidate) => candidate.project_id === thread?.project_id);
  const root = thread?.worktree_path ?? project?.workspace_root;
  if (!root) throw new Error(`no checkout for ${title}`);
  git(root, "push", "--quiet", "--set-upstream", "origin", "HEAD");
  await page.reload();

  await page.getByTestId("toggle-details").click();
  await page.getByTestId("toggle-workbench").click();
  await page.getByTestId("launch-changes").click();
  await expect(page.getByTestId("diff-panel")).toBeVisible();
  await page.getByTestId("git-action-menu").click();
  await expect(page.getByTestId("git-action-push-only")).toBeDisabled();
  await page.keyboard.press("Escape");

  git(root, "commit", "--quiet", "--allow-empty", "-m", "Commit made outside s1code");
  await page.getByTestId("diff-refresh").click();
  await page.getByTestId("git-action-menu").click();
  await expect(page.getByTestId("git-action-push-only")).toBeEnabled();
  await page.keyboard.press("Escape");
  git(root, "push", "--quiet", "origin", "HEAD");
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
