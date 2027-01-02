import { expect, test, type Page } from "@playwright/test";
import { afterFirstRun } from "./checkout";
import { createProject, messages, removeProjects, tab } from "./projects";

test.beforeEach(({ page }) => afterFirstRun(page));
test.afterEach(({ baseURL }) => removeProjects(baseURL!));

const order = "Fix what people trip over every day";
const list = (page: Page) => page.getByTestId("project-tasks");
const group = (page: Page, name: "you" | "working" | "queued" | "idea" | "done" | "chats") => list(page).getByTestId(`tasks-${name}`);
const rows = (page: Page, name: Parameters<typeof group>[1]) => group(page, name).getByTestId(/^project-task-ptk_/);
const sheet = (page: Page) => page.getByTestId("task-page");
const input = (page: Page) => page.getByTestId("composer-input").locator("textarea");

async function startNew(page: Page) {
  await page.getByTestId("project-task-new").click();
  await expect(sheet(page)).toHaveCount(0);
  await expect(page.getByTestId("task-talk")).toContainText("New task");
  await expect(input(page)).toBeFocused();
}

async function listed(page: Page, origin: string) {
  await createProject(page, origin, "Polish", order, "tasks");
  await tab(page, "chats");
  await expect(rows(page, "idea")).toHaveCount(2, { timeout: 20000 });
}

test("an order runs by itself, is checked and waits for the user, and only then counts as done", async ({ page, baseURL }) => {
  await listed(page, baseURL!);
  await expect(rows(page, "working").first()).toBeVisible();
  const drag = list(page).getByTestId(/^project-task-ptk_/).filter({ hasText: "The sidebar jumps while you drag it" });
  await drag.click();
  await expect(sheet(page).getByTestId("task-steps")).toContainText("Read the code");
  await expect(sheet(page).getByTestId("task-check")).toHaveCount(2);
  await expect(list(page)).toBeVisible();

  await expect(sheet(page).getByTestId("task-summary")).toBeVisible({ timeout: 25000 });
  await expect(sheet(page).getByTestId("task-steps")).toHaveCount(0);
  await expect(rows(page, "you").filter({ hasText: "The sidebar jumps" })).toContainText("Ready");
  await expect(sheet(page).getByTestId("task-check").nth(1)).toContainText("For you to judge");
  await sheet(page).getByTestId("task-past").click();
  await expect(sheet(page).getByTestId("task-history")).toContainText(`You said: ${order}`);
  await sheet(page).getByTestId("task-accept").click();
  await expect(rows(page, "you").filter({ hasText: "The sidebar jumps" })).toHaveCount(0);

  await page.keyboard.press("Escape");
  await expect(sheet(page)).toHaveCount(0);
  const done = group(page, "done").getByTestId("tasks-done-toggle");
  await expect(rows(page, "done")).toHaveCount(0);
  await done.click();
  await expect(rows(page, "done")).toHaveCount(1);
  await expect(rows(page, "done").first()).toBeInViewport();
});

test("the main chat says once what waits for the user and shows the picture to look at", async ({ page, baseURL }) => {
  await listed(page, baseURL!);
  const news = messages(page).filter({ hasText: "“The sidebar jumps while you drag it” is ready" });
  await expect(news).toHaveCount(1, { timeout: 40000 });
  await expect(news).toContainText("Drag it once yourself, does it feel right?");
  await expect(news).toContainText("Merge it on the task’s page");
  const picture = news.getByTestId("markdown-image").locator("img");
  await expect.poll(() => picture.evaluate((image: HTMLImageElement) => image.complete && image.naturalWidth > 0)).toBe(true);
  await page.reload();
  await expect(news).toHaveCount(1);
  await expect(news.getByTestId("markdown-image")).toHaveCount(1);
});

test("a task that only read says that nobody else checked it", async ({ page, baseURL }) => {
  await listed(page, baseURL!);
  await rows(page, "idea").filter({ hasText: "A new app icon" }).click();
  await sheet(page).getByTestId("task-start").click();
  await expect(sheet(page).getByTestId("task-summary")).toBeVisible({ timeout: 40000 });
  await expect(sheet(page).getByTestId("task-check").first().getByTestId("task-check-alone")).toHaveText("Done, not checked by anyone else");
  await expect(sheet(page).getByTestId("task-check").nth(1)).toContainText("For you to judge");
});

test("a question is answered on the page of its task, by a press or in words", async ({ page, baseURL }) => {
  await listed(page, baseURL!);
  const save = list(page).getByTestId(/^project-task-ptk_/).filter({ hasText: "Save a chat to a file" });
  await expect(rows(page, "you").filter({ hasText: "Save a chat" })).toContainText("Your call");
  await save.click();
  await expect(sheet(page).getByTestId("task-option-0")).toContainText("Suggested");
  await sheet(page).getByTestId("task-option-1").click();
  await expect(sheet(page).getByTestId("task-question")).toHaveCount(0);
  await expect(sheet(page).getByTestId("task-words")).toContainText("What should happen to pictures? Text only, one file");
});

test("a note is an idea at once, gets completed, and a list of things becomes tasks", async ({ page, baseURL }) => {
  await listed(page, baseURL!);
  await startNew(page);
  await page.keyboard.type("The button hides the last line");
  await page.keyboard.press("Enter");
  await expect(sheet(page).getByTestId("task-title")).toHaveAccessibleName("The button hides the last line");
  await expect(sheet(page).getByTestId("task-words")).toContainText("The button hides the last line");
  await expect(sheet(page).getByTestId("task-check")).toHaveCount(2, { timeout: 15000 });
  await expect(rows(page, "idea").filter({ hasText: "The button hides" })).toHaveCount(1);
  await expect(input(page)).toHaveValue("");

  await startNew(page);
  await page.keyboard.type("Icons have different sizes");
  await page.keyboard.press("Shift+Enter");
  await page.keyboard.type("The print is black");
  await page.keyboard.press("Enter");
  const batch = sheet(page).getByTestId("task-batch");
  await expect(batch.getByTestId(/^task-part-/)).toHaveCount(2, { timeout: 15000 });
  await batch.getByTestId("task-join").click();
  await expect(batch).toHaveCount(0);
  await expect(sheet(page).getByTestId("task-words")).toContainText("The print is black");
  await sheet(page).getByTestId("task-start").click();
  await expect(rows(page, "idea").filter({ hasText: "Icons have" })).toHaveCount(0);
});

test("what is said on a task goes to the one chat and names the task", async ({ page, baseURL }) => {
  await listed(page, baseURL!);
  await rows(page, "idea").filter({ hasText: "A new app icon" }).click();
  await expect(page.getByTestId("task-talk")).toContainText("A new app icon");
  await input(page).fill("Make it green");
  await page.keyboard.press("Enter");
  await expect(sheet(page)).toHaveCount(0);
  const tag = page.getByTestId("conversation").getByRole("link", { name: "A new app icon" });
  await expect(messages(page).filter({ hasText: "It is on the list." })).toBeVisible({ timeout: 15000 });
  await tag.click();
  await expect(sheet(page).getByTestId("task-words")).toContainText("You said later.");
});

test("a narrow window shows the state of a task beside its menu", async ({ page, baseURL }) => {
  await listed(page, baseURL!);
  await page.setViewportSize({ width: 420, height: 800 });
  await page.getByTestId("workstream-pill").click();
  const asks = rows(page, "you").filter({ hasText: "Save a chat to a file" });
  await expect(asks.getByText("Your call")).toHaveCount(1);
  await expect(asks.getByTestId(/^project-task-menu-/)).toBeVisible();
});

test("a page is written with its format showing and saved as the same words", async ({ page, baseURL }) => {
  await listed(page, baseURL!);
  await rows(page, "idea").filter({ hasText: "A new app icon" }).click();
  await sheet(page).getByTestId("task-edit").click();
  const text = sheet(page).getByTestId("task-text");
  await expect(text.locator("textarea")).toBeFocused();
  await page.keyboard.press("Enter");
  await page.keyboard.type("reads well at 16 px");
  await page.keyboard.press("Enter");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Where it shows");
  await sheet(page).getByTestId("task-style").click();
  await page.getByTestId("task-style-heading").click();
  await expect(text.locator("textarea")).toBeFocused();
  await page.keyboard.press("ControlOrMeta+Enter");
  await expect(sheet(page).getByTestId("task-writing")).toHaveCount(0);
  await expect(sheet(page).getByTestId("task-check").filter({ hasText: "reads well at 16 px" })).toHaveCount(1);
  await expect(sheet(page).getByTestId("task-words").getByText("Where it shows", { exact: true })).toBeVisible();
});

test("a message and the command menu start a task too", async ({ page, baseURL }) => {
  await listed(page, baseURL!);
  await page.getByTestId(/^bubble-itm_/).filter({ hasText: order }).first().click({ button: "right" });
  await page.getByTestId(/message-task/).click();
  await expect(page.getByTestId("task-talk")).toContainText("New task");
  await expect(page.getByTestId("composer-input")).toContainText(order);
  await expect(input(page)).toBeFocused();
  await page.getByTestId("task-talk").getByRole("button", { name: "Close" }).click();
  await expect(page.getByTestId("task-talk")).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByTestId("search-dialog");
  await palette.getByPlaceholder("Search chats, workspaces and actions…").fill("New task");
  await palette.getByText("New task", { exact: true }).click();
  await expect(page.getByTestId("task-talk")).toContainText("New task");
  await expect(page.getByTestId("composer-input")).toContainText(order);
  await expect(input(page)).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(rows(page, "idea").filter({ hasText: order })).toHaveCount(1);
});

test("a list of hundreds mounts a handful of rows and shows twenty more on request", async ({ page, baseURL }) => {
  let seed: Record<string, unknown> | undefined;
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      const { tasks, order: kept, done } = frame.result ?? {};
      if (Array.isArray(tasks) && done !== undefined && (seed ??= tasks[0])) {
        for (const [stage, count] of [["idea", 300], ["queue", 150], ["done", 50]] as const) {
          for (let at = 0; at < count; at++) {
            const task_id = `ptk_${stage}${at}`;
            tasks.push({ ...seed, task_id, title: `More ${stage} ${at}`, stage, question: undefined, stuck: undefined });
            kept?.push(task_id);
          }
        }
      }
      route.send(JSON.stringify(frame));
    });
  });
  await listedMany(page, baseURL!);
  const all = list(page).getByTestId(/^project-task-ptk_/);
  await expect(rows(page, "idea")).toHaveCount(5);
  await expect(rows(page, "queued")).toHaveCount(5);
  await expect.poll(() => all.count()).toBeLessThanOrEqual(20);
  await group(page, "idea").getByTestId("tasks-idea-more").click();
  await expect(rows(page, "idea")).toHaveCount(25);
  await expect.poll(() => all.count()).toBeLessThanOrEqual(40);
});

async function listedMany(page: Page, origin: string) {
  await createProject(page, origin, "Many", order, "tasks");
  await tab(page, "chats");
  await expect(group(page, "idea")).toBeVisible({ timeout: 20000 });
}
