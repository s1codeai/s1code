import { expect, test, type Page } from "@playwright/test";
import { afterFirstRun } from "./checkout";
import { call, type Reply } from "./daemon";
import { holdRequests } from "./held";
import { daemonWithout } from "./outage";
import { askCard, askLine, messages, openDialog, remember, removeProjects } from "./projects";
import { pickScenario } from "./scenarios";

test.beforeEach(({ page }) => afterFirstRun(page));

test.afterEach(({ baseURL }) => removeProjects(baseURL!));

const question = "What should this project look after?";
const goal = (page: Page) => page.getByTestId("project-goal").filter({ visible: true });
type Threads = { threads: { thread_id: string; workstream?: { goal?: string } }[] };
const goalIn = ({ result }: Reply<Threads>, id: string) => result?.threads.find((thread) => thread.thread_id === id)?.workstream?.goal;
const composer = (page: Page) => page.getByTestId("composer-input").locator("textarea");

async function create(page: Page, origin: string, name: string) {
  await openDialog(page, name);
  await page.getByTestId("new-workstream-model").click();
  await pickScenario(page, "opening", "new-workstream-model");
  await page.getByTestId("new-workstream-create").click();
  await expect(page.getByTestId("workstream-pill")).toHaveAccessibleName(name);
  return remember(page, origin);
}

test("a new project speaks first and its goal comes from the answer", async ({ page, baseURL }) => {
  await create(page, baseURL!, "Opening");
  await expect(page.getByTestId("project-tab-chats")).toHaveAttribute("aria-selected", "true");
  await expect(askCard(page, question)).toBeVisible();
  await expect(messages(page).filter({ hasText: "waits for every chat" })).toBeVisible();
  await expect(page.getByTestId(/^bubble-text-/)).toHaveCount(0);
  await expect(goal(page)).toHaveCount(0);

  await askCard(page, question).getByTestId("ask-option").filter({ hasText: "A faster start" }).click();
  await expect(askLine(page, question)).toContainText("A faster start");
  await expect(page.getByTestId("goal-saved").filter({ visible: true })).toHaveText("Goal changed to: A faster start");
  await expect(goal(page)).toContainText("A faster start");

  await page.reload();
  await expect(page.getByTestId("goal-saved").filter({ visible: true })).toHaveText("Goal changed to: A faster start");
  await expect(goal(page)).toContainText("A faster start");
});

test("the button of the sidebar opens the same dialog, and a narrow window keeps the question in view", async ({ page, baseURL }) => {
  await create(page, baseURL!, "First");
  await expect(askCard(page, question)).toBeVisible();
  await page.getByTestId("nav-settings").click();
  await page.getByTestId("setting-projects-in").click();
  await page.getByTestId("setting-projects-in-section").click();
  await page.keyboard.press("Escape");
  await page.getByTestId("projects-section").hover();
  await page.getByTestId("projects-new").click();
  await expect(page.getByTestId("new-workstream-goal")).toBeVisible();
  await expect(page.getByTestId("new-workstream-fallback")).toHaveCount(0);

  await page.setViewportSize({ width: 420, height: 800 });
  await expect(page.getByRole("alertdialog")).toHaveCount(0);
  await page.getByTestId("new-workstream-name").locator("input").fill("Narrow");
  await page.getByTestId("new-workstream-model").click();
  await pickScenario(page, "opening", "new-workstream-model");
  await page.getByTestId("new-workstream-create").click();
  await expect(page.getByTestId("workstream-pill")).toHaveAccessibleName("Narrow");
  await expect(askCard(page, question)).toBeInViewport();
  await expect(page.getByTestId("project-pane")).toHaveCount(0);
  await page.getByTestId("workstream-pill").click();
  await expect(page.getByTestId("project-tab-chats")).toHaveAttribute("aria-selected", "true");
  await page.setViewportSize({ width: 1200, height: 800 });
  await remember(page, baseURL!);
});

test("a message of the user closes the question of the opening", async ({ page, baseURL }) => {
  await create(page, baseURL!, "Interrupted");
  await expect(askCard(page, question)).toBeVisible();
  await composer(page).fill("Fix the sidebar");
  await page.getByTestId("send").click();
  await expect(askCard(page, question)).toHaveCount(0);
  await expect(askLine(page, question)).toBeVisible();
});

test("a goal is edited and cleared in the settings, and a refused one goes back", async ({ page, baseURL }) => {
  const daemon = await holdRequests(page);
  const thread_id = await create(page, baseURL!, "Settings");
  await expect(askCard(page, question)).toBeVisible();
  await page.getByTestId("workstream-pill").click({ button: "right" });
  await page.getByTestId("workstream-menu-settings").click();
  const field = page.getByTestId("project-goal-field").locator("input");
  daemon.hold("workstream.update");
  await field.fill("Start in one second");
  await field.press("Enter");
  await expect(goal(page)).toContainText("Start in one second");
  await (await daemon.next("workstream.update")).accept();
  expect(goalIn(await call<Threads>(baseURL!, "env.subscribe"), thread_id)).toBe("Start in one second");
  daemon.release("workstream.update");

  await field.fill("x".repeat(301));
  await field.press("Enter");
  await expect(field).toHaveAccessibleDescription("A goal can be up to 300 characters");
  await expect(field).toHaveValue("x".repeat(301));
  await expect(goal(page)).toContainText("Start in one second");

  daemon.hold("workstream.update");
  await field.fill("");
  await field.press("Enter");
  await expect(goal(page)).toHaveCount(0);
  await (await daemon.next("workstream.update")).accept();
  expect(goalIn(await call<Threads>(baseURL!, "env.subscribe"), thread_id)).toBeUndefined();
});

test("the dialog has no fallback model and says what an older machine does with the goal", async ({ page }) => {
  await daemonWithout(page, "projectOpening", "project_opening");
  await openDialog(page, "Older");
  await expect(page.getByTestId("new-workstream-fallback")).toHaveCount(0);
  await expect(page.getByTestId("new-workstream")).toContainText("the goal is sent as your first message");
});
