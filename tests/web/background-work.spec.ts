import { expect, test, type Page } from "@playwright/test";
import { call } from "./daemon";
import { pickScenario } from "./scenarios";

type Locale = "en" | "zh-CN";

const copy = {
  en: {
    search: "Search test scenarios…",
    waiting: "Waiting",
    resumed: "Resumed after the daemon restarted",
    dialog: "Background work",
    mixed: { title: "Waiting on 1 command and 1 monitor", detail: "Watch CI for pull request #105, npm run dev" },
    server: { title: "Running · npm run dev" },
    subagent: { title: "Waiting · Parser reviewer", detail: "Reading the parser change.", open: "Open subagent", badge: "1 subagent running" },
  },
  "zh-CN": {
    search: "搜索测试场景…",
    waiting: "等待",
    resumed: "守护进程重启后已继续对话",
    dialog: "后台工作",
    mixed: { title: "等待 1 个命令、1 个监控", detail: "Watch CI for pull request #105、npm run dev" },
    server: { title: "运行中 · npm run dev" },
    subagent: { title: "等待 · Parser reviewer", detail: "Reading the parser change.", open: "打开子任务", badge: "1 个子任务运行中" },
  },
} as const;

const subagentBadge = (page: Page, prompt: string) =>
  page.getByRole("button", { name: prompt, exact: true }).locator('[data-testid^="thread-subagents-"]').filter({ visible: true });

const waitingMark = (page: Page, prompt: string) =>
  page.getByRole("button", { name: prompt, exact: true }).locator('[data-testid^="thread-waiting-"]').filter({ visible: true });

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
  await page.getByPlaceholder(copy[locale].search).fill(scenario);
  await pickScenario(page, scenario);
  await page.locator("textarea").fill(prompt);
  await page.getByTestId("new-send").click();
  await expect(page.getByTestId("background-work")).toBeVisible({ timeout: 15000 });
  return waitingMark(page, prompt);
}

async function archive(page: Page, prompt: string) {
  const row = page.getByTestId("sidebar").getByRole("button", { name: prompt, exact: true });
  await row.click({ button: "right" });
  await page.getByTestId("thread-menu-archive").click();
  await expect(row).toHaveCount(0);
}

for (const locale of ["en", "zh-CN"] as const) {
  const text = copy[locale];

  test(`a monitor and a dev server stay visible after the turn, survive a reload and stop in ${locale}`, async ({ page }, testInfo) => {
    const waiting = await start(page, locale, "background", "Watch CI and keep the dev server up");
    await expect(page.getByTestId("background-work")).toContainText(text.mixed.title);
    await expect(page.getByTestId("background-work")).toContainText(text.mixed.detail);
    await expect(waiting).toHaveText(text.waiting);
    await page.screenshot({ path: testInfo.outputPath("line.png") });
    await page.reload();
    await expect(page.getByTestId("background-work")).toContainText(text.mixed.title, { timeout: 20000 });
    await expect(waiting).toHaveText(text.waiting);
    await page.getByTestId("background-work-details").click();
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
    await expect(waiting).toHaveCount(0);
    await archive(page, `Watch CI and keep the dev server up (${locale})`);
  });

  test(`lost CI work resumes once after the daemon restarts in ${locale}`, async ({ page, baseURL }) => {
    const waiting = await start(page, locale, "background", "Continue CI after a restart");
    await expect(waiting).toHaveText(text.waiting);
    const restart = await call(baseURL ?? "", "daemon.restart");
    expect(restart.ok).toBe(true);
    await expect(page.getByText(text.resumed, { exact: true })).toBeVisible({ timeout: 20000 });
    await expect(page.getByTestId("background-work")).toHaveCount(0);
    await expect(waiting).toHaveCount(0);
    await archive(page, `Continue CI after a restart (${locale})`);
  });

  test(`a dev server alone runs without holding the thread in ${locale}`, async ({ page }, testInfo) => {
    const waiting = await start(page, locale, "background-server", "Start the dev server");
    await expect(page.getByTestId("background-work")).toContainText(text.server.title);
    await expect(waiting).toHaveCount(0);
    await page.getByTestId("background-work-details").click();
    await expect(page.getByTestId("background-work-dialog").getByText(locale === "en" ? "Running" : "运行中", { exact: true })).toBeVisible();
    await expect(page.getByTestId("background-work-dialog").getByText("Server ready", { exact: true })).toBeVisible();
    await page.getByTestId("dialog-close").click();
    await page.screenshot({ path: testInfo.outputPath("server.png") });
    await page.getByTestId("background-work-stop").click();
    await expect(page.getByTestId("background-work")).toHaveCount(0);
    await archive(page, `Start the dev server (${locale})`);
  });

  test(`a background subagent shows its progress, opens and is cancelled by Stop in ${locale}`, async ({ page }, testInfo) => {
    const waiting = await start(page, locale, "background-subagent", "Review the parser in the background");
    await expect(page.getByTestId("background-work")).toContainText(text.subagent.title);
    await expect(page.getByTestId("background-work")).toContainText(text.subagent.detail);
    await expect(page.getByTestId("background-elapsed")).toBeVisible();
    await expect(waiting).toHaveText(text.waiting);
    const badge = subagentBadge(page, `Review the parser in the background (${locale})`);
    await expect(badge).toHaveText("1");
    await expect(badge).toHaveAttribute("aria-label", text.subagent.badge);
    await page.screenshot({ path: testInfo.outputPath("subagent.png") });
    await page.getByTestId("background-work-details").click();
    const dialog = page.getByTestId("background-work-dialog");
    await expect(dialog.getByText("Server ready")).toHaveCount(0);
    const open = dialog.getByRole("button", { name: text.subagent.open });
    await expect(open).toBeVisible();
    await open.click();
    await expect(dialog).toHaveCount(0);
    await expect(page.getByTestId("workbench").getByTestId("side-chat-title")).toContainText("Parser reviewer");
    await expect(page.getByTestId("background-work")).toBeVisible();
    await page.getByTestId("background-work-stop").click();
    await expect(page.getByTestId("background-work")).toHaveCount(0);
    await expect(waiting).toHaveCount(0);
    await expect(badge).toHaveCount(0);
    await archive(page, `Review the parser in the background (${locale})`);
  });
}
