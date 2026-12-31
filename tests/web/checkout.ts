import { execFileSync } from "node:child_process";
import { expect, type Page } from "@playwright/test";
import { call } from "./daemon";

export const seededThread = "Fix the workspace sidebar hover and context menu";

export const afterFirstRun = (page: Page) => page.addInitScript(() => {
  localStorage.setItem("nsh:dev.s1code.app:prefs", JSON.stringify({ onboarding_completed_at: "2026-01-01T00:00:00.000Z" }));
});

export async function openSeededThread(page: Page) {
  await page.goto("/");
  return selectSeededThread(page);
}

export async function selectSeededThread(page: Page) {
  const row = page.getByTestId("sidebar").getByRole("button", { name: seededThread, exact: true });
  await row.click();
  await expect(page.getByTestId("thread-title")).toHaveAccessibleName(seededThread);
  return row;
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
  threads: { thread_id: string; project_id: string; title: string; status: string; archived?: boolean; worktree_path?: string | null; parent_thread_id?: string | null }[];
};

export async function activeThread(page: Page, origin: string) {
  const selected = page.getByTestId("sidebar").locator('[data-testid^="thread-thr_"][aria-selected="true"]');
  const threadId = (await selected.getAttribute("data-testid"))?.slice("thread-".length);
  const snapshot = await call<Snapshot>(origin, "env.subscribe");
  const thread = snapshot.result?.threads.find((candidate) => candidate.thread_id === threadId && !candidate.archived);
  const project = snapshot.result?.projects.find((candidate) => candidate.project_id === thread?.project_id);
  const root = thread?.worktree_path ?? project?.workspace_root;
  if (!thread || !root) throw new Error(`no checkout for ${threadId}`);
  return { threadId: thread.thread_id, root, worktree: thread.worktree_path, project };
}

export async function activeCheckout(page: Page, origin: string) {
  return (await activeThread(page, origin)).root;
}

export type FixtureThread = {
  thread_id: string;
  title: string;
  archived?: boolean;
  parent_thread_id?: string;
  created_at: number;
  updated_at: number;
  latest_user_message_at?: number;
};

export function includeChats(threads: FixtureThread[] | undefined, chats: { id: string; title: string }[]) {
  const seed = threads?.find((chat) => !chat.archived && !chat.parent_thread_id);
  if (!threads || !seed) return;
  const latest = threads.reduce((at, chat) => Math.max(at, chat.created_at, chat.updated_at, chat.latest_user_message_at ?? 0), 0);
  for (const [i, { id, title }] of chats.entries()) {
    const at = latest + i + 1;
    threads.push({ ...seed, thread_id: id, title, created_at: at, updated_at: at, latest_user_message_at: at });
  }
}
