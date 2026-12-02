import { expect, test } from "@playwright/test";

for (const locale of ["en", "zh-CN"]) {
  test(`model selection drives real tool results and follow-up scrolling in ${locale}`, async ({ page }, testInfo) => {
    await page.addInitScript((lang) => {
      localStorage.setItem("nsh:dev.s1code.app:locale", lang);
      localStorage.setItem("nsh:dev.s1code.app:theme", lang === "en" ? "light" : "dark");
    }, locale);
    await page.goto("/");
    await expect(page.getByTestId("agent-menu")).toBeVisible({ timeout: 20000 });
    await page.getByTestId("nav-new").click();
    await page.getByTestId("new-agent-menu").click();
    const search = () => page.getByPlaceholder(locale === "en" ? "Search test scenarios…" : "搜索测试场景…");
    await page.getByTestId("new-agent-fake").click();
    await expect(page.getByTestId("model-sidebar-development")).toBeVisible();
    await search().fill("tools-rich");
    await page.getByTestId("model-tools-rich").click();
    const prompt = "Review these changes";
    await page.locator("textarea").fill(prompt);
    await page.getByTestId("new-send").click();
    await expect(page.getByText("Tool inspection complete. One command failed.", { exact: true })).toBeVisible({ timeout: 15000 });
    if (locale === "zh-CN") await page.setViewportSize({ width: 440, height: 820 });
    await page.getByTestId("worked").click();
    const lookup = page.getByRole("button", { name: /docs\/lookup/ }).last();
    await expect(lookup).toBeVisible();
    await lookup.click();
    await expect(page.getByText("Two matches", { exact: false }).last()).toBeVisible();
    await expect(page.getByText(/"path": "tests\/parser.rs"/).last()).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("tool-trace.png") });
    await page.getByTestId("agent-menu").click();
    await search().fill("profile");
    await page.getByTestId("model-profile").click();
    const editor = page.locator("textarea").last();
    await editor.focus();
    await page.keyboard.insertText(prompt);
    await page.keyboard.press("Enter");
    await expect(page.getByText(/"profile":"fake"/).last()).toBeInViewport({ timeout: 15000 });
    await expect(page.getByTestId("worked")).toHaveCount(1);
  });
}

test("streaming keeps one command row and preserves its disclosure until cancellation", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  await expect(page.getByTestId("agent-menu")).toBeVisible();
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await page.getByPlaceholder("Search test scenarios…").fill("stream");
  await page.getByTestId("model-stream").click();
  await page.locator("textarea").fill("Stream the test output");
  await page.getByTestId("new-send").click();
  await page.getByTestId("trace-segment").click();
  const running = page.getByRole("button", { name: /Running cargo test/ });
  await expect(running).toHaveCount(1);
  await expect(page.getByText(/batch_2::parser_/).last()).toBeVisible();
  const original = await running.elementHandle();
  await running.focus();
  await running.press("Enter");
  await expect(running).toHaveAttribute("aria-expanded", "false");
  await expect(page.getByText(/batch_2::parser_/)).toHaveCount(0);
  await running.press("Space");
  await expect(page.getByText(/batch_4::parser_/).last()).toBeVisible();
  await expect(running).toHaveCount(1);
  expect(await original?.evaluate((element) => element.isConnected)).toBe(true);
  await page.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(page.getByTestId("worked")).toBeVisible();
  await expect(running).toHaveCount(0);
});

test("a terminal error stays visible when its trace is folded", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("nsh:dev.s1code.app:locale", "zh-CN"));
  await page.goto("/");
  await expect(page.getByTestId("agent-menu")).toBeVisible();
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await page.getByPlaceholder("搜索测试场景…").fill("error");
  await page.getByTestId("model-error").click();
  await page.locator("textarea").fill("检查失败状态");
  await page.getByTestId("new-send").click();
  const outcome = page.getByTestId(/^step-itm_/);
  await expect(page.getByTestId("worked")).toHaveAttribute("aria-expanded", "false");
  await expect(outcome).toHaveCount(1);
  await expect(outcome).toContainText(/[\u3400-\u9fff]/);
  await page.getByTestId("worked").click();
  await expect(outcome).toHaveCount(1);
});

test("an idle root can switch to an installed provider and return to Fake", async ({ page }) => {
  await page.goto("/");
  const picker = page.getByTestId("agent-menu");
  await picker.click();
  const codex = page.getByTestId("agent-codex");
  test.skip(!(await codex.isEnabled()), "Requires an installed Codex CLI");
  await codex.click();
  await expect(picker).toContainText("Codex");
  await picker.click();
  await page.getByTestId("agent-fake").click();
  await expect(picker).toContainText("Fake Agent");
  await expect(page.getByText("New context", { exact: true }).last()).toBeVisible();
});
