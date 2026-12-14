import { execFileSync } from "node:child_process";
import { expect, type Page } from "@playwright/test";
import { call } from "./daemon";

export const seededThread = "Fix the workspace sidebar hover and context menu";

export async function openSeededThread(page: Page) {
  await page.goto("/");
  await page.getByTestId("sidebar").getByRole("button", { name: seededThread, exact: true }).click();
  await expect(page.getByTestId("thread-title")).toHaveText(seededThread);
}

export function git(root: string, ...args: string[]) {
  return execFileSync("git", ["-c", "user.name=S1 Web Spec", "-c", "user.email=web-spec@example.invalid", "-C", root, ...args], {
    env: { PATH: process.env.PATH ?? "", GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" },
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
}

export type Snapshot = {
  projects: { project_id: string; workspace_root: string }[];
  threads: { thread_id: string; project_id: string; title: string; archived?: boolean; worktree_path?: string | null }[];
};

export async function activeThread(page: Page, origin: string) {
  const title = (await page.getByTestId("thread-title").innerText()).trim();
  const snapshot = await call<Snapshot>(origin, "env.subscribe");
  const thread = snapshot.result?.threads.find((candidate) => candidate.title === title && !candidate.archived);
  const project = snapshot.result?.projects.find((candidate) => candidate.project_id === thread?.project_id);
  const root = thread?.worktree_path ?? project?.workspace_root;
  if (!thread || !root) throw new Error(`no checkout for ${title}`);
  return { threadId: thread.thread_id, root };
}

export async function activeCheckout(page: Page, origin: string) {
  return (await activeThread(page, origin)).root;
}
