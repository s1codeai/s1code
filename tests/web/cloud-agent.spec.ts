import { expect, test, type Page } from "@playwright/test";
import type { Snapshot } from "./checkout";
import { call } from "./daemon";
import { chooseScenario, topmostWorked } from "./scenarios";

const prompt = "Test every connection in the cloud";

test.afterEach(async ({ baseURL }) => {
  const threads = (await call<Snapshot>(baseURL!, "env.subscribe")).result?.threads ?? [];
  const chats = threads.filter((thread) => thread.title === prompt);
  const tasks = threads.filter((thread) => chats.some((chat) => chat.thread_id === thread.parent_thread_id));
  for (const { thread_id } of [...tasks, ...chats]) {
    expect((await call(baseURL!, "thread.delete", { thread_id })).ok).toBe(true);
  }
});

async function delegate(page: Page, scenario: string) {
  await page.goto("/");
  await expect(page.getByTestId("agent-menu")).toBeVisible({ timeout: 20000 });
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, scenario);
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("permission-menu").filter({ visible: true }).click();
  await page.getByTestId("permission-fullAccess").click();
  await expect(page.getByTestId("permission-fullAccess")).toBeHidden();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("picker-panel")).toBeHidden();
  await page.getByTestId("new-input").locator("textarea").fill(prompt);
  await page.getByTestId("new-send").click();
  await expect(page.getByTestId("conversation")).toBeVisible({ timeout: 20000 });
  return (title: string) => page.getByTestId("conversation").getByRole("link", { name: title });
}

const cloudMark = (page: Page) => page.getByRole("img", { name: "Runs in the cloud" });

test("a cloud task looks like a subagent and takes messages while it runs", async ({ page }) => {
  const task = await delegate(page, "delegate-cloud");
  const running = task("Connection test on Windows");
  await expect(running.locator(cloudMark(page))).toBeVisible({ timeout: 20000 });
  await topmostWorked(page.getByTestId("conversation"));
  await expect(running).toHaveAccessibleName(/Runs in the cloud/);
  await running.click();
  const panel = page.getByTestId("side-chat");
  await expect(panel.getByTestId("side-chat-title")).toHaveText("Connection test on Windows");
  await expect(panel.getByTestId("side-chat-cloud")).toBeVisible();
  const draft = panel.getByTestId("side-composer-input").locator("textarea");
  await expect(panel.getByTestId("side-stop")).toBeVisible();
  await draft.fill("Check the firewall first");
  await panel.getByTestId("side-send").click();
  await panel.getByTestId("side-queue-send").click();
  await expect(panel).toContainText("Following the updated request: Check the firewall first");
  await expect(panel.getByTestId("side-stop")).toHaveCount(0);

  await draft.fill("Now try the tunnel");
  await panel.getByTestId("side-send").click();
  await expect(panel.getByTestId("side-stop")).toBeVisible();
  await panel.getByTestId("side-stop").click();
  await expect(panel.getByTestId("side-stop")).toHaveCount(0);
  await expect(panel).toContainText("Now try the tunnel");
  await panel.getByTestId("side-chat-open-main").click();
  const title = page.getByTestId("thread-title");
  await expect(title).toContainText("Connection test on Windows");
  await title.click({ button: "right" });
  await expect(page.getByTestId("thread-menu-cloud")).toBeVisible();
  await expect(page.getByTestId("thread-menu-handoff")).toHaveCount(0);
  await expect(page.getByTestId("thread-menu-move-worktree")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("thread-menu-cloud")).toHaveCount(0);
  await page.getByTestId("nav-search").click();
  await page.getByTestId("search-command").getByRole("textbox").fill("handoff");
  await expect(page.getByTestId("search-dialog")).not.toContainText("Continue on another machine");
});

test("a cloud task that never started says why and still leads to the cloud page", async ({ page }) => {
  const task = await delegate(page, "delegate-cloud");
  await expect(task("Connection test on Windows")).toBeVisible({ timeout: 20000 });
  await (await topmostWorked(page.getByTestId("conversation"))).click();
  await task("Connection test on Ubuntu").click();
  const panel = page.getByTestId("side-chat");
  await expect(panel).toContainText("The cloud agent did not start");
  await expect(panel).toContainText('branch "feature/panel" is not on origin');
  await expect(panel.getByTestId("side-chat-cloud")).toBeVisible();
});

test("files a cloud agent wrote or looked at open here, the rest points to its page", async ({ page }) => {
  const task = await delegate(page, "delegate-cloud-files");
  await page.getByTestId("conversation").getByTestId("worked").click({ timeout: 20000 });
  await expect(task("Review the connection code")).toBeVisible();
  await expect(task("Review the connection code").locator(cloudMark(page))).toHaveCount(0);
  await expect(task("Connection report from macOS").locator(cloudMark(page))).toBeVisible();
  await task("Connection report from macOS").click();
  const chat = page.getByTestId("side-chat");
  const shot = chat.getByRole("img", { name: "Desktop after the test" });
  await expect(shot).toBeVisible({ timeout: 20000 });
  await expect(chat.getByRole("link", { name: "Styled report" })).toBeVisible();

  await chat.getByRole("link", { name: "connection_test.mp4" }).click();
  await expect(page.getByTestId("file-cloud-only")).toHaveText("This file is still on the cloud machine");
  await expect(page.getByTestId("file-cloud-page")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("file-cloud-only")).toHaveCount(0);

  await chat.getByRole("link", { name: "/opt/cursor/artifacts/report.md" }).click();
  const report = page.getByTestId("file-markdown");
  await expect(report).toContainText("Refused by the firewall");
  await expect(report.getByRole("img", { name: "Desktop after the test" })).toBeVisible();
  await page.getByTestId("file-markdown-toggle").click();
  await expect(page.getByTestId("file-text")).toContainText("| Tunnel | Connected in 1.2 s |");

  await task("Connection report from macOS").click();
  await chat.getByRole("link", { name: "Styled report" }).click();
  await expect(page.getByTestId("file-html").frameLocator("iframe").getByRole("heading", { name: "Parser report" })).toBeVisible();
});
