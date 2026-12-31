import { expect, test, type Page } from "@playwright/test";
import { call } from "./daemon";
import { markDone, pickScenario, startScenario } from "./scenarios";

type Locale = "en" | "zh-CN";

const copy = {
  en: {
    waiting: "Waiting",
    working: "Working",
    resumed: "Resumed after s1code restarted",
    dialog: "Background work",
    several: "2 background tasks",
    running: "Running",
    stopped: "Stopped",
    badge: "1 subagent running",
    held: "Queue for when this subagent finishes",
  },
  "zh-CN": {
    waiting: "等待",
    working: "进行中",
    resumed: "s1code 重启后已继续对话",
    dialog: "后台工作",
    several: "2 个后台任务",
    running: "运行中",
    stopped: "已停止",
    badge: "1 个子任务运行中",
    held: "等这个子任务结束后再发送",
  },
} as const;

async function subagentLine(page: Page, prompt: string) {
  await page.getByTestId("sidebar").getByRole("button", { name: prompt, exact: true }).hover();
  await expect(page.getByTestId("thread-hint-status")).toBeVisible();
  return page.getByTestId("thread-hint-subagents");
}

const statusMark = (page: Page, prompt: string) =>
  page.getByRole("button", { name: prompt, exact: true }).locator('[data-testid^="glyph-"]').filter({ visible: true });

async function start(page: Page, locale: Locale, scenario: string, task: string) {
  const prompt = `${task} (${locale})`;
  await page.addInitScript((lang) => {
    localStorage.setItem("nsh:dev.s1code.app:locale", lang);
    localStorage.setItem("nsh:dev.s1code.app:theme", lang === "en" ? "light" : "dark");
  }, locale);
  await page.goto("/");
  await expect(page.getByTestId("agent-menu")).toBeVisible({ timeout: 20000 });
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await pickScenario(page, scenario);
  await page.locator("textarea").fill(prompt);
  await page.getByTestId("new-send").click();
  await expect(page.getByTestId("background-work")).toBeVisible({ timeout: 15000 });
  return statusMark(page, prompt);
}

for (const locale of ["en", "zh-CN"] as const) {
  const text = copy[locale];

  test(`a watcher and a dev server stay visible after the turn, survive a reload and stop in ${locale}`, async ({ page }, testInfo) => {
    const mark = await start(page, locale, "background", "Watch CI and keep the dev server up");
    await expect(page.getByTestId("background-work")).toContainText(text.several);
    await expect(mark).toHaveAttribute("aria-label", text.waiting);
    await page.screenshot({ path: testInfo.outputPath("line.png") });
    await page.reload();
    await expect(page.getByTestId("background-work")).toContainText(text.several, { timeout: 20000 });
    await expect(mark).toHaveAttribute("aria-label", text.waiting);
    await page.getByTestId("background-work").click();
    const list = page.getByTestId("background-work-list");
    await expect(list.getByText("npm run dev", { exact: true })).toBeVisible();
    await list.getByText("Watch CI for pull request #105", { exact: true }).click();
    await expect(list).toHaveCount(0);
    const dialog = page.getByTestId("background-work-dialog");
    await expect(dialog.getByTestId("dialog-title")).toHaveText(text.dialog);
    await expect(dialog.getByText("gh pr checks 105 --watch", { exact: true })).toBeVisible();
    await expect(dialog.getByText("npm run dev", { exact: true })).toBeVisible();
    await expect(dialog.getByTestId("background-task-server-1-2").getByText("Server ready", { exact: true })).toBeVisible();
    await expect(dialog.getByTestId("background-task-monitor-1-1")).not.toContainText("Server ready");
    await expect(dialog.getByText(text.waiting, { exact: true })).toHaveCount(1);
    await dialog.screenshot({ path: testInfo.outputPath("details.png") });
    await dialog.getByTestId("background-work-dialog-stop").click();
    await expect(dialog).toHaveCount(0);
    await expect(page.getByTestId("background-work")).toHaveCount(0);
    await expect(mark).not.toHaveAttribute("aria-label", text.waiting);
    await markDone(page, `Watch CI and keep the dev server up (${locale})`);
  });

  test(`lost CI work resumes once after the daemon restarts in ${locale}`, async ({ page, baseURL }) => {
    const mark = await start(page, locale, "background", "Continue CI after a restart");
    await expect(mark).toHaveAttribute("aria-label", text.waiting);
    const restart = await call(baseURL ?? "", "daemon.restart");
    expect(restart.ok).toBe(true);
    await expect(page.getByText(text.resumed, { exact: true })).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("background-work")).toHaveCount(0);
    await expect(mark).not.toHaveAttribute("aria-label", text.waiting);
    await markDone(page, `Continue CI after a restart (${locale})`);
  });

  test(`a dev server alone runs without holding the thread in ${locale}`, async ({ page }, testInfo) => {
    const mark = await start(page, locale, "background-server", "Start the dev server");
    await expect(page.getByTestId("background-work")).toContainText("npm run dev");
    await expect(mark).not.toHaveAttribute("aria-label", text.waiting);
    await page.getByTestId("background-work").click();
    await page.getByTestId("background-work-list").getByText("npm run dev", { exact: true }).click();
    await expect(page.getByTestId("background-work-dialog").getByText(text.running, { exact: true })).toBeVisible();
    await expect(page.getByTestId("background-work-dialog").getByText("Server ready", { exact: true })).toBeVisible();
    await page.getByTestId("dialog-close").click();
    await page.screenshot({ path: testInfo.outputPath("server.png") });
    await page.getByTestId("background-work").click();
    await page.getByTestId("background-work-stop").click();
    await expect(page.getByTestId("background-work")).toContainText(text.stopped);
    await expect(page.getByTestId("background-work")).toHaveCount(0);
    await markDone(page, `Start the dev server (${locale})`);
  });

  test(`a background subagent shows its progress, opens and is cancelled by Stop in ${locale}`, async ({ page }, testInfo) => {
    const mark = await start(page, locale, "background-subagent", "Review the parser in the background");
    await expect(page.getByTestId("background-work")).toContainText("Parser reviewer");
    await expect(page.getByTestId("background-elapsed")).toBeVisible();
    await expect(mark).toHaveAttribute("aria-label", text.working);
    const subagents = await subagentLine(page, `Review the parser in the background (${locale})`);
    await expect(subagents).toHaveText(text.badge);
    await page.screenshot({ path: testInfo.outputPath("subagent.png") });
    await page.getByTestId("background-work").click();
    const list = page.getByTestId("background-work-list");
    await expect(list.getByText("Reading the parser change.", { exact: true })).toBeVisible();
    await list.getByText("Parser reviewer", { exact: true }).click();
    await expect(list).toHaveCount(0);
    await expect(page.getByTestId("workbench").getByTestId("side-chat-title")).toContainText("Parser reviewer");
    const side = page.getByTestId("side-chat");
    await expect(side.getByTestId("side-composer-input")).toContainText(text.held);
    await expect(side.getByTestId("side-stop")).toBeVisible();
    await side.getByTestId("side-composer-input").locator("textarea").fill("Check empty input too");
    await side.getByTestId("side-send").click();
    const queued = side.getByTestId("side-queued-message").filter({ visible: true });
    await expect(queued).toContainText("Check empty input too");
    await expect(side.getByTestId("side-queue-send")).toHaveCount(0);
    await side.getByTestId("side-queue-remove").click();
    await expect(queued).toHaveCount(0);
    await page.getByTestId(/^tab-chat-/).first().hover();
    await page.getByTestId(/^tab-chat-.*-close$/).click();
    await expect(side).toHaveCount(0);
    await expect(page.getByTestId("confirm-accept")).toHaveCount(0);
    await expect(page.getByTestId("background-work")).toBeVisible();
    await page.getByTestId("background-work").click();
    await page.getByTestId("background-work-stop").click();
    await expect(page.getByTestId("background-work")).toHaveCount(0);
    await expect(mark).not.toHaveAttribute("aria-label", text.working);
    await expect(mark).not.toHaveAttribute("aria-label", text.waiting);
    await expect(await subagentLine(page, `Review the parser in the background (${locale})`)).toHaveCount(0);
    await markDone(page, `Review the parser in the background (${locale})`);
  });
}

test("one background subagent stops alone, and continuing it brings the result back to the main chat", async ({ page }) => {
  await start(page, "en", "background-subagent", "Review the parser and stop it");
  const main = page.getByTestId("conversation");
  const list = page.getByTestId("background-work-list");
  const row = list.getByTestId(/^background-row-/);
  await page.getByTestId("background-work").click();
  await row.click();
  const side = page.getByTestId("side-chat");
  await expect(side.getByTestId("side-stop")).toBeVisible();
  await page.getByTestId("background-work").click();
  await row.hover();
  await list.getByRole("button", { name: "Stop subagent", exact: true }).click();
  await expect(page.getByTestId("background-work")).toHaveCount(0);
  await expect(side.getByTestId("side-stop")).toHaveCount(0);
  await side.getByTestId("side-agent-menu").click();
  await pickScenario(page, "profile", "side-agent-menu");
  await side.getByTestId("side-composer-input").locator("textarea").fill("Carry on");
  await side.getByTestId("side-send").click();
  await expect(side).toContainText('"profile":"fake"');
  await expect(main.getByText("Received the delegated task update.", { exact: true })).toBeVisible({ timeout: 15000 });
  await expect(page.getByTestId("background-work")).toHaveCount(0);
  await markDone(page, "Review the parser and stop it (en)");
});

test("the jump to the latest message shares the row with background work and steps aside when they would meet", async ({ page }) => {
  const title = "Read a long answer while CI runs";
  await startScenario(page, "markdown", title);
  await expect(page.getByTestId("copy-answer")).toBeVisible();
  await page.getByTestId("agent-menu").click();
  await pickScenario(page, "background", "agent-menu");
  await page.getByTestId("composer-input").locator("textarea").fill("Watch CI");
  await page.getByTestId("send").click();
  const work = page.getByTestId("background-work");
  await expect(work).toContainText(copy.en.several, { timeout: 15000 });
  const jump = page.getByTestId("scroll-bottom");
  await expect(jump).toHaveCount(0);
  await page.getByTestId("conversation").hover();
  await page.mouse.wheel(0, -900);
  await expect(jump).toBeVisible();
  const row = () => page.evaluate(() => {
    const at = (id: string) => document.querySelector(`[data-testid="${id}"]`)!.getBoundingClientRect();
    const [chip, button, bar] = [at("background-work"), at("scroll-bottom"), at("composer-bar")];
    const middle = (box: DOMRect) => box.x + box.width / 2;
    const send = document.querySelector('[data-testid="send"], [data-testid="stop"]')!.getBoundingClientRect();
    const icons = ["background-work", "plus-menu", "composer-place"].map((id) => middle(document.querySelector(`[data-testid="${id}"] :is(img, [data-testid="machine-mark"])`)!.getBoundingClientRect()));
    return {
      level: Math.abs(chip.y + chip.height / 2 - (button.y + button.height / 2)) <= 1,
      centred: Math.abs(middle(button) - middle(bar)) <= 1,
      overSend: Math.abs(middle(button) - middle(send)) <= 0.5,
      apart: button.x - chip.right >= 7,
      iconsInLine: Math.max(...icons) - Math.min(...icons) <= 0.5,
    };
  });
  await expect.poll(row).toEqual({ level: true, centred: true, overSend: false, apart: true, iconsInLine: true });
  await page.setViewportSize({ width: 300, height: 800 });
  await expect.poll(row).toEqual({ level: true, centred: false, overSend: true, apart: true, iconsInLine: true });
  await page.setViewportSize({ width: 1200, height: 800 });
  await expect.poll(row).toEqual({ level: true, centred: true, overSend: false, apart: true, iconsInLine: true });
  await jump.click();
  await expect(jump).toHaveCount(0);
  await work.click();
  await page.getByTestId("background-work-stop").click();
  await expect(work).toHaveCount(0);
  await markDone(page, title);
});
