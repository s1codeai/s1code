import { expect, test, type Page } from "@playwright/test";
import { openSeededThread, seededThread, type Snapshot } from "./checkout";
import { call } from "./daemon";

async function startedElsewhere(page: Page, origin: string, startedBy: (thisMachine: string) => string, startedIn?: string) {
  const threads = (await call<Snapshot>(origin, "env.subscribe")).result!.threads;
  const child = threads.find((thread) => thread.parent_thread_id)!;
  const parentId = child.parent_thread_id!;
  let machine = "";
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => server.send(data));
    server.onMessage((data) => route.send(JSON.stringify(JSON.parse(String(data), (key, value) => {
      if (key === "environment_id" && typeof value === "string") machine ||= value;
      if (key === "projects" && value[0]) return [...value, { ...value[0], project_id: "prj_scratch", name: "No workspace", kind: "scratch", workspace_root: "/tmp/scratch" }];
      if (value?.thread_id !== child.thread_id || !value.project_id) return value;
      const { parent_thread_id: _, ...thread } = value;
      return { ...thread, project_id: "prj_scratch", remote_parent: { environment_id: startedBy(machine), thread_id: startedIn ?? parentId } };
    }))));
  });
  await openSeededThread(page);
  const sidebar = page.getByTestId("sidebar");
  return {
    chats: sidebar.getByTestId("chats-section"),
    parent: sidebar.getByTestId(`thread-${parentId}`),
    row: sidebar.getByTestId(`thread-${child.thread_id}`),
    fold: sidebar.getByTestId(`thread-fold-${parentId}`),
  };
}

test("a subagent started from another machine's chat sits under that chat and opens beside it", async ({ page, baseURL }, testInfo) => {
  const { chats, parent, row, fold } = await startedElsewhere(page, baseURL!, (machine) => machine);
  await expect(chats).toHaveCount(0);
  await parent.hover();
  if (!await row.isVisible()) await fold.click();
  await expect(row).toBeVisible();
  await page.screenshot({ path: testInfo.outputPath("nested.png") });
  await row.click();
  await expect(page.getByTestId("thread-title")).toHaveAccessibleName(seededThread);
  await expect(page.getByTestId("side-chat")).toBeVisible();
  await parent.hover();
  await fold.click();
  await expect(row).toBeHidden();
});

test("a subagent from a machine this app does not know stays among the chats", async ({ page, baseURL }, testInfo) => {
  const { chats, row, fold } = await startedElsewhere(page, baseURL!, () => "b2c1f7a0-0000-4000-8000-000000000000");
  await expect(chats.getByTestId(/^thread-thr_/)).toHaveCount(1);
  await expect(row).toBeVisible();
  await expect(fold).toHaveCount(0);
  await page.screenshot({ path: testInfo.outputPath("listed.png") });
});

test("a subagent whose chat was deleted on the other machine is listed as a chat of its own", async ({ page, baseURL }) => {
  const { chats, row, fold } = await startedElsewhere(page, baseURL!, (machine) => machine, "thr_deleted");
  await expect(chats.getByTestId(/^thread-thr_/)).toHaveCount(1);
  await expect(row).toBeVisible();
  await expect(fold).toHaveCount(0);
});
