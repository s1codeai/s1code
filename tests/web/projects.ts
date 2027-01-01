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

export async function createProject(page: Page, origin: string, name: string, goal = "", scenario = "project") {
  await page.goto("/");
  await page.getByTestId(/^workspace-prj_/).first().hover();
  await page.getByTestId(/^workspace-new-prj_/).first().click();
  await page.getByTestId("workspace-menu-new-project").click();
  await page.getByTestId("new-workstream-name").locator("input").fill(name);
  if (goal) {
    await page.getByTestId("new-workstream-goal").locator("textarea").fill(goal);
    await page.getByTestId("new-workstream-model").click();
    await pickScenario(page, scenario, "new-workstream-model");
  }
  await page.getByTestId("new-workstream-create").click();
  await expect(page.getByTestId("workstream-pill")).toHaveAccessibleName(name);
  await expect(page.getByTestId("project-pane")).toBeVisible();
  const { threadId } = await activeThread(page, origin);
  made.push(threadId);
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
