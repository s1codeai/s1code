import { expect, test, type Locator, type Page } from "@playwright/test";
import { afterFirstRun } from "./checkout";
import { holdRequests, savedInBrowser } from "./held";
import { daemonWithout, hostThatLeaves, refuse } from "./outage";
import { askCard, askLine, createProject, messages, removeProjects, tab } from "./projects";

test.beforeEach(({ page }) => afterFirstRun(page));

test.afterEach(({ baseURL }) => removeProjects(baseURL!));

const tall = { width: 1200, height: 1600 };

const input = (page: Page) => page.getByTestId("composer-input");
const words = (page: Page) => input(page).locator("textarea");
const bar = (page: Page) => page.getByTestId("reply-bar");
const chip = (page: Page) => page.getByTestId("asks-chip");
const status = (page: Page) => page.getByTestId("status").filter({ visible: true });
const bubble = (page: Page, text: string) => page.getByTestId(/^(bubble-text-|queued-message$)/).filter({ hasText: text, visible: true });

const choice = (page: Page) => askCard(page, "Which fix should go in?");
const chosen = (page: Page) => askLine(page, "Which fix should go in?");
const decision = (page: Page) => askCard(page, "The old file cache still takes 1.2 GB");
const question = (page: Page) => askCard(page, /Which parser cases should we investigate\?|What else should the tests cover\?/);
const approval = (page: Page) => askCard(page, "echo fake-inbox");

const option = (card: Locator, label: string) => card.getByTestId("ask-option").filter({ hasText: label });
const leaveInput = (page: Page) => page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());

async function noPanels(page: Page) {
  for (const id of ["approval-dock", "question-dock", "secret-dock", "question-chip"]) await expect(page.getByTestId(id)).toHaveCount(0);
}

async function untilKeyWorks(page: Page, key: string, result: Locator) {
  await expect(async () => {
    if (!(await result.count())) await page.keyboard.press(key);
    await expect(result).toBeVisible({ timeout: 500 });
  }).toPass();
}

async function lines(page: Page) {
  const found = await page.getByTestId("ask-line").filter({ visible: true }).evaluateAll((nodes) =>
    nodes.map((node) => ({ top: node.getBoundingClientRect().top, label: node.getAttribute("aria-label") })));
  return found.sort((a, b) => a.top - b.top).map(({ label }) => label);
}

const top = async (found: Locator) => (await found.boundingBox())?.y ?? NaN;

const inOrder = (...found: Locator[]) => expect.poll(async () => {
  const tops = await Promise.all(found.map(top));
  return tops.every((at, index) => index === 0 || at > tops[index - 1]!);
}).toBe(true);

test("what a project waits for stands in its chat where it came up and folds into a line that stays", async ({ page, baseURL }) => {
  await page.setViewportSize(tall);
  await createProject(page, baseURL!, "Performance", "Open in under a second");
  await expect(question(page).getByTestId("ask-from")).toHaveAccessibleName("Open Compare startup time");
  await expect(approval(page).getByTestId("ask-from")).toHaveAccessibleName("Open Check the long tables");
  await expect(decision(page).getByTestId("ask-from")).toHaveCount(0);
  await noPanels(page);
  await expect(chip(page)).toHaveCount(0);
  const sent = page.getByTestId("sent-chats").filter({ visible: true }).first();
  await inOrder(decision(page), sent, question(page));
  const place = await top(decision(page));

  await option(decision(page), "Keep it for a month").click();
  await expect(askLine(page, "The old file cache")).toContainText("Keep it for a month");
  await expect(decision(page)).toHaveCount(0);
  await expect.poll(() => top(askLine(page, "The old file cache"))).toBeCloseTo(place, -1);
  await expect(messages(page).filter({ hasText: "Done, the way you asked." })).toBeVisible();
  await expect(bubble(page, "Keep it for a month")).toHaveCount(0);

  await option(question(page), "Unicode").click();
  await question(page).getByTestId("question-submit").click();
  await expect(question(page).getByTestId("ask-progress")).toHaveText("2/2");
  await question(page).getByTestId("ask-write").click();
  await expect(bar(page)).toContainText("What else should the tests cover?");
  await words(page).fill("Empty files");
  await page.keyboard.press("Enter");
  await expect(askLine(page, "Which parser cases should we investigate?")).toContainText("Unicode · Empty files");
  await expect(bar(page)).toHaveCount(0);

  await approval(page).getByTestId("approval-deny").click();
  await expect(askLine(page, "echo fake-inbox")).toContainText("Denied");
  const kept = await lines(page);
  expect(kept).toHaveLength(3);
  await page.reload();
  await expect.poll(() => lines(page)).toEqual(kept);

  await askLine(page, "Which parser cases should we investigate?").click();
  await expect(page.getByTestId("ask-details").filter({ visible: true })).toContainText("What else should the tests cover?");
});

test("one press answers the project that stands still, and it goes on", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Choice", "Make the start fast", "choice");
  await expect(choice(page)).toBeVisible();
  await expect(messages(page)).toHaveCount(1);
  await expect(messages(page)).toContainText("Both fixes for the slow start work, at a different cost.");
  await expect(status(page)).toHaveCount(0);
  await noPanels(page);
  await expect(bar(page)).toContainText("Which fix should go in?");
  await expect(choice(page)).toContainText("Starts 480 ms sooner, 6 MB more memory");
  await option(choice(page), "Read the index once").click();
  await expect(chosen(page)).toContainText("Read the index once");
  await expect(bar(page)).toHaveCount(0);
  await expect(messages(page).filter({ hasText: "The fix is in: the app opens in 640 ms" })).toBeVisible();
  await page.reload();
  await expect(chosen(page)).toContainText("Read the index once");
  await expect(choice(page)).toHaveCount(0);
});

test("only words sent under the quote answer, and a draft outlasts the card", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Words", "Make the start fast", "choice");
  await expect(bar(page)).toBeVisible();
  await words(page).fill("Look at the tests too");
  await page.getByTestId("reply-bar-remove").click();
  await expect(bar(page)).toHaveCount(0);
  await expect(input(page)).toContainText("Look at the tests too");
  await page.getByTestId("send").click();
  await expect(bubble(page, "Look at the tests too")).toBeVisible();
  await expect(choice(page)).toBeVisible();
  await expect(bar(page)).toHaveCount(0);

  await words(page).fill("Half a thought");
  await option(choice(page), "Read it later").click();
  await expect(chosen(page)).toContainText("Read it later");
  await expect(input(page)).toContainText("Half a thought");
});

test("own words take the quote from the card, keep what was typed and leave no second copy", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Own words", "Make the start fast", "choice");
  await page.getByTestId("reply-bar-remove").click();
  await words(page).fill("Neither, measure again");
  await leaveInput(page);
  await choice(page).getByTestId("ask-write").click();
  await expect(bar(page)).toContainText("Answering: Which fix should go in?");
  await expect(words(page)).toBeFocused();
  await expect(input(page)).toContainText("Neither, measure again");
  await page.keyboard.press("Enter");
  await expect(chosen(page)).toContainText("Neither, measure again");
  await expect(input(page)).not.toContainText("Neither, measure again");
  await expect(messages(page).filter({ hasText: "Answer: Neither, measure again" })).toBeVisible();
  await expect(bubble(page, "Neither, measure again")).toHaveCount(0);
});

test("number keys reach only the newest card on screen, and never while someone types", async ({ page, baseURL }) => {
  await page.setViewportSize(tall);
  await createProject(page, baseURL!, "Keys", "Open in under a second");
  await expect(approval(page)).toBeVisible();
  await expect(messages(page).filter({ hasText: "all 212 tests pass" })).toBeVisible();
  const badge = (card: Locator, label: string) => option(card, label).getByText(/^\d$/).locator("xpath=../..");
  const plain = "rgba(0, 0, 0, 0)";
  await expect(badge(question(page), "Unicode")).not.toHaveCSS("background-color", plain);
  await expect(badge(decision(page), "Delete it")).toHaveCSS("background-color", plain);

  await words(page).fill("1");
  await page.keyboard.type("2");
  await expect(input(page)).toContainText("12");
  await expect(option(question(page), "Unicode")).not.toHaveAttribute("aria-selected", "true");
  await words(page).fill("");
  await leaveInput(page);
  await untilKeyWorks(page, "2", question(page).locator('[data-testid="ask-option"][aria-selected="true"]').filter({ hasText: "Whitespace" }));
  await expect(decision(page)).toBeVisible();

  await question(page).getByTestId("question-submit").click();
  await expect(question(page).getByTestId("ask-progress")).toHaveText("2/2");
  await question(page).getByTestId("ask-write").click();
  await words(page).fill("Empty files");
  await page.keyboard.press("Enter");
  await expect(askLine(page, "Which parser cases should we investigate?")).toBeVisible();
  await expect(badge(decision(page), "Delete it")).not.toHaveCSS("background-color", plain);
  await leaveInput(page);
  await untilKeyWorks(page, "2", askLine(page, "The old file cache").filter({ hasText: "Keep it for a month" }));
});

test("a refused answer comes back to the row that was pressed and can be given again", async ({ page, baseURL }) => {
  const answers = await refuse(page, "question.answer");
  await createProject(page, baseURL!, "Refused", "Make the start fast", "choice");
  const later = option(choice(page), "Read it later");
  await later.click();
  await expect.poll(() => answers.sent).toBe(1);
  await expect(later).toContainText("This machine is busy");
  await expect(option(choice(page), "Read the index once")).toContainText("Starts 480 ms sooner");

  await expect(bar(page)).toBeVisible();
  await words(page).fill("Neither of them");
  await page.keyboard.press("Enter");
  await expect.poll(() => answers.sent).toBe(2);
  await expect(choice(page).getByTestId("ask-write")).toContainText("This machine is busy");
  await expect(input(page)).toContainText("Neither of them");
  await expect(bar(page)).toBeVisible();

  answers.refuse = false;
  await option(choice(page), "Read the index once").click();
  await expect(chosen(page)).toContainText("Read the index once");
});

test("a card waits for the machine to come back, and another device can settle it", async ({ page, baseURL, browser }) => {
  const host = await hostThatLeaves(page, () => {});
  await createProject(page, baseURL!, "Away", "Make the start fast", "choice");
  await expect(choice(page)).toBeVisible();
  await host.leave();
  await expect(choice(page).getByTestId("ask-offline")).toHaveText("Available after reconnect");
  await expect(option(choice(page), "Read it later")).toBeDisabled();
  await leaveInput(page);
  await page.keyboard.press("2");

  const context = await browser.newContext({ baseURL, viewport: tall, reducedMotion: "reduce" });
  const other = await context.newPage();
  await afterFirstRun(other);
  await other.goto("/");
  await other.getByTestId("sidebar").getByRole("button", { name: "Away", exact: true }).click();
  await option(choice(other), "Read the index once").click();
  await expect(chosen(other)).toContainText("Read the index once");

  host.comeBack();
  await expect(chosen(page)).toContainText("Read the index once", { timeout: 20000 });
  await expect(choice(page)).toHaveCount(0);
  await expect(bar(page)).toHaveCount(0);
  await context.close();
});

test("a card opens from the copy on this device and is answered before the chat is read again", async ({ page, baseURL }) => {
  await page.setViewportSize(tall);
  const daemon = await holdRequests(page);
  await createProject(page, baseURL!, "Kept card", "Open in under a second");
  await expect(decision(page)).toBeVisible();
  await expect.poll(() => savedInBrowser(page, "Four chats are working on it.")).toBe(true);
  daemon.hold("thread.subscribe");
  await page.reload();
  await page.getByTestId("sidebar").getByRole("button", { name: "Kept card", exact: true }).click();
  await option(decision(page), "Keep it for a month").click();
  await expect(askLine(page, "The old file cache")).toContainText("Keep it for a month");
  daemon.release("thread.subscribe");
  await expect(messages(page).filter({ hasText: "Done, the way you asked." })).toBeVisible();
  await expect(askLine(page, "The old file cache")).toContainText("Keep it for a month");
  await expect(decision(page)).toHaveCount(0);
});

test("a sign-in is typed into its card and kept out of everything else", async ({ page, baseURL }) => {
  await createProject(page, baseURL!, "Sign in", "Check the staging site", "secret");
  const card = askCard(page, "Staging login");
  await expect(card.getByTestId("secret-privacy")).toBeVisible();
  await noPanels(page);
  await expect(bar(page)).toHaveCount(0);
  const fields = card.getByTestId("secret-input").locator("input");
  await fields.nth(0).fill("qa@example.com");
  await fields.nth(1).fill("hunter2-staging");
  await page.getByTestId("nav-new").click();
  await expect(card).toHaveCount(0);
  await page.getByTestId("sidebar").getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(fields.nth(0)).toHaveValue("");
  await expect(fields.nth(1)).toHaveValue("");

  await fields.nth(0).fill("qa@example.com");
  await fields.nth(1).fill("hunter2-staging");
  await expect(input(page)).not.toContainText("hunter2");
  await card.getByTestId("secret-save").click();
  await expect(askLine(page, "Staging login")).toContainText("Saved");
  await expect(page.getByText("Finished the staging sign-in step.").filter({ visible: true })).toBeVisible();
  await askLine(page, "Staging login").click();
  await expect(page.getByTestId("ask-details").filter({ visible: true })).toBeVisible();
  await expect(page.getByText(/hunter2|qa@example/)).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }))).not.toContain("hunter2");
});

test("cards that scrolled away are one press off, the oldest first", async ({ page, baseURL }) => {
  await page.setViewportSize({ width: 390, height: 640 });
  await page.goto("/");
  await page.setViewportSize({ width: 1200, height: 860 });
  await createProject(page, baseURL!, "Trail", "Open in under a second");
  await expect(chip(page)).toHaveAccessibleName("3 waiting for you");
  await chip(page).click();
  await expect(decision(page)).toBeInViewport({ ratio: 1 });
  await expect(question(page)).not.toBeInViewport({ ratio: 1 });
  await chip(page).click();
  await expect(question(page)).toBeInViewport({ ratio: 1 });

  await page.setViewportSize({ width: 1200, height: 560 });
  await tab(page, "chats");
  await page.getByTestId("project-tasks").getByTestId(/^project-chat-thr_/).filter({ hasText: "Check the long tables" }).click();
  await page.getByTestId("project-chat-answer").click();
  await expect(approval(page)).toBeInViewport({ ratio: 0.9 });

  await page.setViewportSize({ width: 390, height: 640 });
  await page.getByTestId("workstream-pill").click();
  await page.getByTestId("project-tasks").getByTestId(/^project-chat-thr_/).filter({ hasText: "Check the long tables" }).click();
  await page.getByTestId("project-chat-answer").click();
  await approval(page).getByTestId("approval-once").click();
  await expect(askLine(page, "echo fake-inbox")).toContainText("Allowed once");
  await expect(chip(page)).toHaveAccessibleName("2 waiting for you");
  await chip(page).click();
  await option(decision(page), "Delete it").click();
  await expect(askLine(page, "The old file cache")).toContainText("Delete it");
});

test("a daemon that keeps no cards leaves the requests above the message box", async ({ page, baseURL }) => {
  await daemonWithout(page, "projectAsks", "project_asks");
  await createProject(page, baseURL!, "Performance", "Open in under a second");
  const approvals = page.getByTestId("approval-dock");
  await expect(approvals).toContainText("Check the long tables");
  await approvals.getByTestId("approval-once").click();
  await expect(approvals).toHaveCount(0);
  const questions = page.getByTestId("question-dock");
  await expect(questions).toContainText("The old file cache still takes 1.2 GB");
  await questions.getByTestId("question-option").filter({ hasText: "Keep it for a month" }).click();
  await expect(questions).toContainText("Which parser cases should we investigate?");
  await expect(page.getByTestId(/^ask-(card|line)$/)).toHaveCount(0);
  await expect(chip(page)).toHaveCount(0);
});
