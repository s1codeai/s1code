import { expect, type Locator, type Page } from "@playwright/test";
import { activeThread } from "./checkout";
import { call } from "./daemon";
import { pickScenario } from "./scenarios";

const made: string[] = [];

export async function removeProjects(origin: string) {
  for (const thread_id of made.splice(0)) {
    const deleted = async () => {
      const reply = await call(origin, "thread.delete", { thread_id });
      return reply.ok || reply.error?.code === "not_found";
    };
    await expect.poll(deleted, { timeout: 15000 }).toBe(true);
  }
}

type Listed = { thread_id: string; parent_thread_id?: string; workstream?: { icon?: string; color?: string; unread?: number; work_models?: { review?: { model_id: string } } } };

export const threadsOf = async (origin: string) => (await call<{ threads: Listed[] }>(origin, "env.subscribe")).result?.threads ?? [];

export const tab = (page: Page, name: "feed" | "files" | "chats") => page.getByTestId(`project-tab-${name}`).click();

export async function openDialog(page: Page, name: string) {
  await page.goto("/");
  await page.getByTestId(/^workspace-prj_/).first().hover();
  await page.getByTestId(/^workspace-new-prj_/).first().click();
  await page.getByTestId("workspace-menu-new-project").click();
  await page.getByTestId("new-workstream-name").locator("input").fill(name);
}

export async function remember(page: Page, origin: string) {
  const { threadId } = await activeThread(page, origin);
  made.push(threadId);
  return threadId;
}

export async function createProject(page: Page, origin: string, name: string, goal = "", scenario = "project") {
  await openDialog(page, name);
  if (goal) {
    await page.getByTestId("new-workstream-goal").locator("input").fill(goal);
    await page.getByTestId("new-workstream-model").click();
    await pickScenario(page, scenario, "new-workstream-model");
  }
  await page.getByTestId("new-workstream-create").click();
  await expect(page.getByTestId("workstream-pill")).toHaveAccessibleName(name);
  await expect(page.getByTestId("project-pane")).toBeVisible();
  const threadId = await remember(page, origin);
  await tab(page, "feed");
  if (goal) {
    const opened = async () => (await call<{ turns: { ended_at?: number | null }[] }>(origin, "thread.subscribe", { thread_id: threadId })).result?.turns.some((turn) => turn.ended_at);
    await expect.poll(opened).toBe(true);
    await page.getByTestId("composer-input").locator("textarea").fill(goal);
    await page.getByTestId("send").click();
    await expect(page.getByTestId(/^bubble-text-/).filter({ hasText: goal, visible: true })).toBeVisible();
    await expect(page.getByTestId("queued-message").filter({ visible: true })).toHaveCount(0);
  }
  return threadId;
}

export const messages = (page: Page) => page.getByTestId(/^said-itm_/).filter({ visible: true });

export async function toolsOf(message: Locator) {
  const id = (await message.getAttribute("data-testid"))!.slice("said-".length);
  return message.page().getByTestId(`tools-${id}`).filter({ visible: true });
}

export const inFeed = (page: Page, text: string) => page.getByTestId(/^feed-post-pst_[^-]+$/).filter({ hasText: text });

export const askCard = (page: Page, text: string | RegExp) => page.getByTestId("ask-card").filter({ hasText: text, visible: true });

export const askLine = (page: Page, text: string | RegExp) => page.getByTestId("ask-line").filter({ hasText: text, visible: true });
