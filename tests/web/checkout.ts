import type { Page } from "@playwright/test";
import { call } from "./daemon";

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
