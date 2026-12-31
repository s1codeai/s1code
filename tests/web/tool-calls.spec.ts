import { expect, type Locator, type Page } from "@playwright/test";
import { hostThatLeaves } from "./outage";
import { openSegments, scenarioTest as test, topmostWorked } from "./scenarios";

const speak = (page: Page, locale: string) => page.addInitScript((lang) => localStorage.setItem("nsh:dev.s1code.app:locale", lang), locale);

async function unfoldWorked(chat: Locator) {
  const worked = await topmostWorked(chat);
  if (await worked.getAttribute("aria-expanded") === "false") await worked.click();
}

for (const [locale, words] of [
  ["en", { found: "Searched for tools browser screenshot", none: "none found", issue: "Called acme tracker · create issue Parser keeps spaces around the separator",
    refused: "Called acme tracker · list issues parser, failed", s1: /^Searched chats parser/ }],
  ["zh-CN", { found: "搜索工具 browser screenshot", none: "没有找到", issue: "调用 acme tracker · create issue Parser keeps spaces around the separator",
    refused: "调用 acme tracker · list issues parser，失败", s1: /^已搜索对话 parser/ }],
] as const) {
  test(`tool calls read as sentences and open into typed results in ${locale}`, async ({ page, startChat }) => {
    await speak(page, locale);
    await startChat("tool-calls", `Call every kind of tool in ${locale}`);
    const chat = page.getByTestId("conversation");
    await expect(page.getByTestId("copy-answer")).toBeVisible();
    await unfoldWorked(chat);
    await openSegments(chat);
    const row = (name: string | RegExp) => chat.getByRole("button", { name, exact: typeof name === "string" }).filter({ visible: true });

    await row(words.found).click();
    const found = chat.getByTestId("found-tools").filter({ visible: true }).first();
    await expect(found).toContainText("s1code · preview snapshot");
    await expect(found).toContainText("acme tracker · attach image");
    await expect(found).not.toContainText("mcp__");
    await expect(found).not.toContainText("total_deferred_tools");
    await row(words.found).click();
    await expect(chat.getByTestId(/^step-/).filter({ hasText: "quantum billing", visible: true })).toContainText(words.none);

    await row(words.s1).click();
    await expect(chat.getByTestId("tool-input").filter({ visible: true }).first()).toContainText("limit");
    await expect(chat.getByTestId("tool-output-parts").filter({ visible: true })).toHaveCount(1);
    await row(words.s1).click();

    await row(words.issue).click();
    const input = chat.getByTestId("tool-input").filter({ visible: true }).first();
    for (const text of ["labels", "bug, parser", "priority", "2"]) await expect(input.getByText(text, { exact: true })).toBeVisible();
    const output = chat.getByTestId("tool-output-parts");
    await expect(output.getByTestId("tool-result-markdown").getByRole("heading", { name: "Created issue 48" })).toBeVisible();
    await expect(output.getByRole("button", { name: "Issue 48" })).toBeVisible();
    await expect(output.getByText("history", { exact: true })).toBeVisible();
    await expect(output).not.toContainText("structuredContent");
    await expect(chat.getByTestId("tool-output-image").filter({ visible: true })).not.toHaveCount(0);
    await row(words.issue).click();

    await row(words.refused).click();
    await expect(chat.getByTestId("tool-result-error").filter({ visible: true })).toHaveText("Try again in a minute");
  });
}

test("a delegated task that never started says why", async ({ page, startChat }) => {
  await startChat("tool-calls", "Delegate to a missing agent");
  const chat = page.getByTestId("conversation");
  await expect(page.getByTestId("copy-answer")).toBeVisible();
  await unfoldWorked(chat);
  const task = chat.getByRole("button", { name: "Review the parser, failed" });
  await expect(task).toHaveAttribute("aria-expanded", "false");
  await task.click();
  await expect(task).toHaveAttribute("aria-expanded", "true");
  await expect(task.getByTestId("subagent-result")).toContainText("missing-agent");
});

test("results that subtasks send back open below their line, also after leaving the chat, a reconnect and a reload", async ({ page, startChat }) => {
  const host = await hostThatLeaves(page, () => {});
  await startChat("subtask-results", "Wait for both subtasks");
  const chat = page.getByTestId("conversation");
  const line = (title: string) => chat.getByRole("button", { name: new RegExp(`^Delegated results arrived.*${title}`) }).filter({ visible: true });
  const finished = line("Review the notes");
  const failed = line("Check the build");
  const results = chat.getByTestId("delegated-result").filter({ visible: true });
  const settled = async () => {
    await expect(chat.getByText("Received the delegated task update.", { exact: true }).filter({ visible: true })).toHaveCount(2, { timeout: 20000 });
    await expect(chat.getByTestId("working")).toHaveCount(0, { timeout: 20000 });
  };
  const reveal = async () => {
    await expect.poll(async () => {
      const folded = chat.locator('[data-testid="worked"][aria-expanded="false"]').filter({ visible: true });
      if (await folded.count()) await folded.last().click();
      return await finished.count() > 0 && await failed.count() > 0;
    }, { timeout: 20000 }).toBe(true);
  };
  await settled();
  await reveal();
  await expect(results).toHaveCount(0);
  await finished.click();
  await expect(finished).toHaveAttribute("aria-expanded", "true");
  const notes = results.filter({ hasText: "Review the notes" });
  await expect(notes.getByTestId("delegated-result-text")).toContainText("Diagnostics keep the original line number");
  await expect(notes).not.toContainText("task_status");
  const above = await finished.boundingBox();
  const below = await notes.boundingBox();
  if (!above || !below) throw new Error("The delegated result is not on screen");
  expect(below.y).toBeGreaterThanOrEqual(above.y + above.height - 1);

  await page.getByTestId("nav-new").click();
  await expect(results).toHaveCount(0);
  await page.getByTestId("nav-back").click();
  await expect(notes).toContainText("Diagnostics keep the original line number");

  const reach = page.getByTestId("thread-env");
  await host.leave();
  await expect(reach).toHaveAccessibleDescription(/Reconnecting/);
  await expect(notes).toContainText("Diagnostics keep the original line number");
  host.comeBack();
  await expect(reach).toHaveAccessibleDescription("", { timeout: 20000 });
  await finished.click();
  await expect(notes).toHaveCount(0);

  await failed.click();
  const build = results.filter({ hasText: "Check the build" });
  await expect(build).toContainText("failed");
  await expect(build.getByTestId("delegated-result-text")).toContainText("Starting the next request.");

  await page.reload();
  await settled();
  await reveal();
  await finished.click();
  await expect(notes).toContainText("Diagnostics keep the original line number");
  const name = notes.getByTestId("delegated-result-open");
  await name.click({ button: "right" });
  await expect(page.getByTestId("subagent-open-main")).toBeVisible();
  await expect(page.getByTestId("subagent-copy")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toHaveCount(0);
  await name.click();
  await expect(page.getByTestId("workbench").getByTestId("side-chat-title")).toContainText("Review the notes");
});
