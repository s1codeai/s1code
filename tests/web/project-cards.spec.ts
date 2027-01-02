import { expect, test, type Locator, type Page } from "@playwright/test";
import { afterFirstRun } from "./checkout";
import { createProject, inFeed, messages, removeProjects, tab } from "./projects";

test.beforeEach(({ page }) => afterFirstRun(page));
test.afterEach(({ baseURL }) => removeProjects(baseURL!));

const report = "Startup time.html";
const card = (page: Page, path: string) => page.getByTestId(`chat-file-${path}`).filter({ visible: true });
const older = (page: Page, path: string) => page.getByTestId(`chat-older-${path}`).filter({ visible: true });
const title = (page: Page) => page.getByTestId("project-viewer-title");
const box = async (target: Locator) => (await target.boundingBox())!;

async function renameFirst(page: Page, name: string) {
  await page.getByTestId("project-file-rename").click();
  const input = page.getByTestId("project-file-name").locator("input");
  await input.fill(name);
  await input.press("Enter");
}

test("one file is one card in the chat, in Activity and in the library, and keeps its place under a new name", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Cards", "Open in under a second");
  const post = inFeed(page, "Opening the app now takes 250 ms").getByTestId(`feed-file-${report}`);
  await expect(card(page, report)).toBeVisible();
  await expect(post).toBeVisible();
  for (const shown of [card(page, report), post]) {
    await expect(shown).toHaveAccessibleName("Startup time");
    await shown.click();
    await expect(title(page)).toHaveText(report);
    await page.getByTestId("project-viewer-close").click();
  }
  await card(page, report).click({ button: "right" });
  await renameFirst(page, "Cold start.html");
  await expect(card(page, "Cold start.html")).toBeVisible();
  await expect(inFeed(page, "Opening the app now takes 250 ms").getByTestId("feed-file-Cold start.html")).toBeEnabled();
  await tab(page, "files");
  await page.getByTestId("project-page-open-Cold start.html").click();
  await expect(title(page)).toHaveText("Cold start.html");
  await page.getByTestId("project-viewer-close").click();

  await page.getByTestId("project-page-open-Cold start.html").click({ button: "right" });
  await page.getByTestId("project-file-remove").click();
  await page.getByTestId("confirm-accept").click();
  await expect(card(page, report)).toBeDisabled();
  await expect(card(page, report)).toContainText("Deleted");
});

test("a replaced page folds its older card, and files saved together share a row", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Versions", "Measure it", "cards");
  await expect(messages(page).filter({ hasText: "from one machine only" })).toBeVisible();
  const whole = await box(card(page, report));
  const table = (shown: Locator) => shown.frameLocator("iframe").getByText("Read the settings");
  const cover = (shown: Locator) => shown.getByTestId("item-html");
  await expect(cover(card(page, report))).toBeVisible({ timeout: 20000 });
  await expect(older(page, report)).toHaveCount(0);

  await page.getByTestId("composer-input").locator("textarea").fill("Now on all three");
  await page.getByTestId("send").click();
  await expect(messages(page).filter({ hasText: "Three machines agree" })).toBeVisible();
  await expect(older(page, report)).toContainText("Updated later");
  await expect(card(page, report)).toHaveCount(1);
  await expect.poll(async () => (await box(older(page, report))).height).toBeLessThan(whole.height / 4);
  await expect(cover(card(page, report))).toBeVisible();
  await older(page, report).click();
  await expect(title(page)).toHaveText(report);
  await expect(table(page.getByTestId("project-viewer"))).toBeVisible();
  await page.getByTestId("project-viewer-close").click();

  const [before, after] = [await box(card(page, "Before.svg")), await box(card(page, "After.svg"))];
  expect(before.y).toBe(after.y);
  expect(before.width).toBe(after.width);
  expect(after.x).toBeGreaterThan(before.x + before.width);
  expect(after.x + after.width).toBeCloseTo(whole.x + whole.width, 0);
  await expect(card(page, "Release note.md")).toBeVisible();
});

test("the buttons of a card answer with it and download it", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Actions", "Measure it", "cards");
  await card(page, report).hover();
  const loaded = page.waitForEvent("download");
  await page.getByTestId("chat-file-download").filter({ visible: true }).click();
  expect((await loaded).suggestedFilename()).toBe(report);
  await page.getByTestId("chat-file-reply").filter({ visible: true }).click();
  await expect(page.getByTestId("composer-input")).toContainText(report);
  await expect(page.getByTestId("composer-input").locator("textarea")).toBeFocused();
});
