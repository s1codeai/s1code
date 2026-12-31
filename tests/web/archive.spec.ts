import { expect, test, type Page } from "@playwright/test";
import { mapRpcFrames } from "../connect/session.mjs";
import { call, startPeer } from "./daemon";
import { pairInSettings } from "./pairing";

const DAY = 86_400_000;

type Chat = { id: string; title: string; done?: boolean; archivedDays?: number; project?: string };
type Row = Record<string, unknown> & { thread_id: string };
type Listing = { threads: Row[]; projects: (Record<string, unknown> & { project_id: string })[] };

const chats: Chat[] = [
  { id: "thr_kept", title: "Open chat" },
  { id: "thr_done", title: "Finished chat", done: true },
  { id: "thr_recent", title: "Shelf layout", archivedDays: 3 },
  { id: "thr_old", title: "Login timeout", archivedDays: 120 },
];

async function archive(origin: string, listed: Chat[]) {
  const { threads, projects } = (await call<Listing>(origin, "env.subscribe")).result!;
  const seed = threads.find((row) => !row.archived && !row.parent_thread_id)!;
  const own = {
    ...projects.find((project) => project.project_id === seed.project_id)!,
    repository_identity: { canonical_key: "example.com/team/repo", root_path: "/w/repo" },
  };
  const added = listed.flatMap(({ project }) => project ? [{ ...own, project_id: project, name: project, repository_identity: undefined, workspace_root: `/w/${project}` }] : []);
  const rows = new Map(listed.map((chat): [string, Row] => {
    const at = Date.now() - (chat.archivedDays ?? 0) * DAY;
    return [chat.id, {
      ...seed, thread_id: chat.id, title: chat.title, updated_at: at, created_at: at, latest_user_message_at: at,
      project_id: chat.project ?? seed.project_id,
      organization: chat.done || chat.archivedDays ? { settled_override: "settled", settled_at: at } : {},
      archived: chat.archivedDays !== undefined, archived_at: chat.archivedDays === undefined ? undefined : at,
    }];
  }));
  const fill = (listing: Partial<Listing>) => {
    listing.threads = [...rows.values()];
    listing.projects = [own, ...(listing.projects ?? []).filter((project) => project.project_id !== own.project_id), ...added];
  };
  return { rows, fill };
}

async function withArchive(page: Page, origin: string) {
  const asked: { op: string; params: Record<string, unknown> }[] = [];
  const { rows, fill } = await archive(origin, chats);
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    const send = (frame: unknown) => route.send(JSON.stringify(frame));
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.result?.threads) fill(frame.result);
      if (frame.event?.type === "thread_upserted" && !rows.has(frame.event.thread.thread_id)) return;
      send(frame);
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (!rows.has(params?.thread_id) || !["thread.update", "thread.delete"].includes(op)) return server.send(data);
      asked.push({ op, params });
      const row = { ...rows.get(params.thread_id), archived: false, archived_at: undefined, organization: {} };
      return send({ id, ok: true, result: op === "thread.delete" ? {} : row });
    });
  });
  return asked;
}

async function withPeerArchive(page: Page, origin: string, host: string, listed: Chat[]) {
  const limits: unknown[] = [];
  const { fill } = await archive(origin, listed);
  await page.routeWebSocket((url) => url.host === host, (route) => {
    const server = route.connectToServer();
    server.onMessage(mapRpcFrames((data: Buffer) => route.send(data), ({ result }: { result?: Record<string, unknown> }) => {
      if (!result?.snapshot) return false;
      fill(result.snapshot as Partial<Listing>);
      Object.assign(result, { changes: undefined, reused: [], count: listed.length });
      return true;
    }));
    route.onMessage(mapRpcFrames((data: Buffer) => server.send(data), (frame: { op?: string; params?: { chat_retention?: unknown } }) => {
      if (frame.op === "settings.update") limits.push(frame.params?.chat_retention);
      return false;
    }));
  });
  return limits;
}

async function openArchive(page: Page) {
  await page.goto("/");
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("settings-nav-archive").click();
}

test("archived chats leave the sidebar, are searched in Settings and come back or go for good", async ({ page, baseURL }) => {
  const id = (key: string) => page.getByTestId(key).filter({ visible: true });
  const asked = await withArchive(page, baseURL!);
  await page.goto("/");
  await expect(id("done-toggle")).toContainText("1");
  await id("done-toggle").click();
  await expect(id("thread-thr_done")).toBeVisible();
  await expect(id("thread-thr_recent")).toHaveCount(0);

  await openArchive(page);
  await expect(id("archived-thr_recent")).toContainText("Archived 3d ago");
  await expect(id("archived-thr_old")).toBeVisible();
  await expect(id("archived-thr_done")).toHaveCount(0);
  await id("archive-search").locator("input").fill("login");
  await expect(id("archived-thr_recent")).toHaveCount(0);
  await expect(id("archived-thr_old")).toBeVisible();
  await id("archive-search").locator("input").fill("");

  await id("archived-restore-thr_recent").click();
  await expect(id("archived-thr_recent")).toHaveCount(0);
  expect(asked.at(-1)).toMatchObject({ op: "thread.update", params: { thread_id: "thr_recent", settled: false, archived: false } });
  await id("archived-delete-thr_old").click();
  await page.getByRole("button", { name: "Delete", exact: true }).last().click();
  await expect.poll(() => asked.at(-1)).toEqual({ op: "thread.delete", params: { thread_id: "thr_old" } });
});

test("retention days are saved, and deleting asks first when chats are already past the limit", async ({ page, baseURL }) => {
  const id = (key: string) => page.getByTestId(key);
  const saved = async () => (await call(baseURL!, "settings.get", {})).result.chat_retention;
  await withArchive(page, baseURL!);
  try {
    await openArchive(page);
    await expect(id("archive-after-days")).toContainText("After 30 days");
    await expect(id("archive-delete-days")).toContainText("Never");
    await id("archive-after-days").click();
    await id("archive-after-days-7").click();
    await expect(id("archive-after-days")).toContainText("After 7 days");
    await expect.poll(saved).toEqual({ archive_after_days: 7, delete_after_days: null });

    await id("archive-delete-days").click();
    await id("archive-delete-days-90").click();
    await expect(page.getByText("Delete 1 archived chat now?")).toBeVisible();
    await page.getByRole("button", { name: "Cancel" }).click();
    await expect(id("archive-delete-days")).toContainText("Never");
    await expect.poll(() => saved()).toEqual({ archive_after_days: 7, delete_after_days: null });

    await id("archive-delete-days").click();
    await id("archive-delete-days-180").click();
    await expect(id("archived-thr_old")).toContainText("Deletes in 60 days");
    await expect.poll(saved).toEqual({ archive_after_days: 7, delete_after_days: 180 });
  } finally {
    expect((await call(baseURL!, "settings.update", { chat_retention: { archive_after_days: 30, delete_after_days: null } })).ok).toBe(true);
  }
});

test("one pair of limits covers every machine and the list narrows to a workspace", async ({ page, baseURL }, testInfo) => {
  const id = (key: string) => page.getByTestId(key).filter({ visible: true });
  const peer = await startPeer();
  const saved = async () => (await call(baseURL!, "settings.get", {})).result.chat_retention;
  try {
    const { href, host } = peer.invitation();
    await withArchive(page, baseURL!);
    const limits = await withPeerArchive(page, baseURL!, host, [
      { id: "thr_far", title: "Remote cleanup", archivedDays: 100, project: "atlas" },
      { id: "thr_same", title: "Same repository", archivedDays: 5 },
    ]);
    expect((await call(baseURL!, "settings.update", { chat_retention: { archive_after_days: 7 } })).ok).toBe(true);
    await page.goto("/");
    await pairInSettings(page, href);
    await page.getByTestId("nav-settings").click();
    await page.getByTestId("settings-nav-archive").click();

    await expect(id("settings-scope")).toHaveCount(0);
    await expect(id("archived-env-thr_far")).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("every-machine.png") });
    await expect(id("archived-env-thr_old")).toHaveCount(0);
    await id("archive-workspace").click();
    await expect(page.getByRole("menuitemradio")).toHaveText(["All workspaces", "repo", "atlas"]);
    await page.getByRole("menuitemradio", { name: "atlas" }).click();
    await expect(id("archived-thr_far")).toContainText("atlas");
    await expect(id("archived-thr_old")).toHaveCount(0);
    await expect(id("archived-thr_same")).toHaveCount(0);
    await id("archive-workspace").click();
    await id("archive-workspace-default").click();
    await expect(id("archived-thr_old")).toBeVisible();

    await expect(id("archive-after-days")).toContainText("Mixed");
    await id("archive-after-days").click();
    await id("archive-after-days-60").click();
    await expect(id("archive-after-days")).toContainText("After 60 days");
    await expect.poll(saved).toEqual({ archive_after_days: 60, delete_after_days: null });
    expect(limits).toEqual([{ archive_after_days: 60 }]);

    await id("archive-delete-days").click();
    await id("archive-delete-days-90").click();
    await expect(page.getByText("Delete 2 archived chats now?")).toBeVisible();
    await page.getByRole("button", { name: "Cancel" }).click();
    await expect(id("archive-not-applied")).toHaveCount(0);

    await peer.stop();
    await expect(id("archive-not-applied")).toContainText("(offline)");
    await expect(id("archived-delete-thr_far")).toBeDisabled();
    await expect(id("archived-delete-thr_old")).toBeEnabled();
    await page.screenshot({ path: testInfo.outputPath("offline.png") });
    await id("archive-delete-days").click();
    await id("archive-delete-days-90").click();
    await expect(page.getByText("Delete 1 archived chat now?")).toBeVisible();
    await expect(page.getByText(/permanently deleted\. Not applied to .+ \(offline\)/)).toBeVisible();
    await page.getByRole("button", { name: "Cancel" }).click();
  } finally {
    await peer.stop();
    expect((await call(baseURL!, "settings.update", { chat_retention: { archive_after_days: 30, delete_after_days: null } })).ok).toBe(true);
  }
});
