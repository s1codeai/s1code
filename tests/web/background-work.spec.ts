import { expect, test } from "@playwright/test";

const copy = {
  en: { title: "Waiting on 1 command and 1 monitor", detail: "Watch CI for pull request #105, npm run dev", waiting: "Waiting", dialog: "Background work", stop: "Stop" },
  "zh-CN": { title: "等待 1 个命令、1 个监控", detail: "Watch CI for pull request #105、npm run dev", waiting: "等待", dialog: "后台工作", stop: "停止" },
} as const;

for (const locale of ["en", "zh-CN"] as const) {
  test(`background work stays visible after the turn and stops in ${locale}`, async ({ page }, testInfo) => {
    const text = copy[locale];
    await page.addInitScript((lang) => {
      localStorage.setItem("nsh:dev.s1code.app:locale", lang);
      localStorage.setItem("nsh:dev.s1code.app:theme", lang === "en" ? "light" : "dark");
    }, locale);
    await page.goto("/");
    await expect(page.getByTestId("agent-menu")).toBeVisible({ timeout: 20000 });
    await page.getByTestId("nav-new").click();
    await page.getByTestId("new-agent-menu").click();
    await page.getByTestId("new-agent-fake").click();
    await page.getByPlaceholder(locale === "en" ? "Search test scenarios…" : "搜索测试场景…").fill("background");
    await page.getByTestId("model-background").click();
    await page.locator("textarea").fill("Watch CI and keep the dev server up");
    await page.getByTestId("new-send").click();
    const line = page.getByTestId("background-work");
    await expect(line).toBeVisible({ timeout: 15000 });
    await expect(page.getByTestId("background-work-title")).toHaveText(text.title);
    await expect(page.getByTestId("background-work-detail")).toHaveText(text.detail);
    const row = page.locator('[data-testid^="thread-waiting-"]').filter({ visible: true }).filter({ hasText: text.waiting });
    await expect(row.first()).toBeVisible();
    const held = await row.count();
    await page.screenshot({ path: testInfo.outputPath("line.png") });
    await page.getByTestId("background-work-details").click();
    const dialog = page.getByTestId("background-work-dialog");
    await expect(dialog.getByTestId("dialog-title")).toHaveText(text.dialog);
    await expect(dialog.getByText("gh pr checks 105 --watch", { exact: true })).toBeVisible();
    await expect(dialog.getByTestId("background-work-dialog-stop")).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("details.png") });
    await page.getByTestId("dialog-close").click();
    await expect(dialog).toHaveCount(0);
    await page.getByTestId("background-work-stop").click();
    await expect(line).toHaveCount(0);
    await expect(row).toHaveCount(held - 1);
  });
}
