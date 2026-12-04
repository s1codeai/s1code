import { expect, test, type Locator, type Page } from "@playwright/test";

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
    await expect(page.getByTestId("model-import-stream")).toBeVisible();
    await search().fill("tools-rich");
    await page.getByTestId("model-tools-rich").click();
    const prompt = "Review these changes";
    await page.locator("textarea").fill(prompt);
    await page.getByTestId("new-send").click();
    await expect(page.getByText("Tool inspection complete. One command failed.", { exact: true }).filter({ visible: true })).toBeVisible({ timeout: 15000 });
    if (locale === "zh-CN") await page.setViewportSize({ width: 440, height: 820 });
    const worked = page.getByTestId("worked");
    await expect(worked).toHaveAttribute("aria-expanded", "false");
    const thumbnail = page.getByTestId("viewed-image-thumbnail").filter({ visible: true });
    await expect(thumbnail).toHaveCount(1);
    expect((await thumbnail.boundingBox())?.height).toBeLessThanOrEqual(160);
    await thumbnail.screenshot({ path: testInfo.outputPath("thumbnail.png") });
    await expect(worked).not.toContainText(/failed|失败/i);
    await worked.click();
    await expect(page.getByTestId("conversation").getByText(locale === "en" ? /exit 1/ : /退出码 1/)).toBeVisible();
    const tasks = page.getByRole("button", { name: locale === "en" ? "Tasks 1/2 · Review failure" : "任务 1/2 · Review failure" });
    const searchRow = page.getByRole("button", { name: /parser documentation/ });
    const imageRow = page.getByRole("button", {
      name: locale === "en" ? "Read parser-flow.svg" : "读取 parser-flow.svg",
      exact: true,
    });
    for (const [row, detail, image] of [
      [tasks, page.getByText("Inspect results", { exact: true }), "tasks"],
      [searchRow, page.getByTestId("tool-web-results"), "web-search"],
      [imageRow, page.getByTestId("viewed-image"), "workspace-image"],
      [page.getByRole("button", { name: /https:\/\/example.com\/parser/ }), page.getByText("Parser reference", { exact: true }), "web-fetch"],
      [page.getByRole("button", { name: /images\/preview/ }), page.getByTestId("tool-image"), "mcp-image"],
    ] as const) {
      await expect(detail).toHaveCount(0);
      await row.click();
      await expect(detail).toBeVisible();
      if (row === searchRow) {
        await expect(detail.getByText("Convert a source line into a key and value.")).toBeVisible();
        await expect(detail.getByText(locale === "en" ? "Search result" : "搜索结果", { exact: true })).toBeVisible();
        const url = "https://example.com/parser";
        await page.context().route(url, route => route.fulfill({ body: "Parser reference" }));
        const popup = page.context().waitForEvent("page");
        await detail.getByRole("button", { name: "Parser documentation" }).click();
        const result = await popup;
        await result.waitForURL(url);
        await result.close();
      }
      if (row === imageRow) expect((await detail.boundingBox())?.height).toBeLessThanOrEqual(256);
      await detail.scrollIntoViewIfNeeded();
      await page.screenshot({ path: testInfo.outputPath(`${image}.png`) });
      await row.click();
      await expect(detail).toHaveCount(0);
    }
    const lookup = page.getByRole("button", { name: /docs\/lookup/ }).last();
    await expect(lookup).toBeVisible();
    await lookup.click();
    await expect(page.getByText("Two matches", { exact: false }).filter({ visible: true }).last()).toBeVisible();
    await expect(page.getByText(/"path": "tests\/parser.rs"/).filter({ visible: true }).last()).toBeVisible();
    await page.screenshot({ path: testInfo.outputPath("tool-trace.png") });
    await page.getByTestId("agent-menu").click();
    await search().fill("profile");
    await page.getByTestId("model-profile").click();
    const editor = page.locator("textarea").last();
    await editor.focus();
    await page.keyboard.insertText(prompt);
    await page.keyboard.press("Enter");
    await expect(page.getByText(/"profile":"fake"/).filter({ visible: true }).last()).toBeInViewport({ timeout: 15000 });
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
  const running = page.getByRole("button", { name: /Running cargo test/ });
  await expect(running).toHaveCount(1);
  await expect(page.getByText(/batch_2::parser_/).last()).toBeVisible();
  await expect(page.getByTestId("conversation").getByText("cargo test", { exact: true }).filter({ visible: true })).toHaveCount(1);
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
  const before = await picker.textContent();
  const boundaries = page.getByText("New context", { exact: true });
  const initialCount = await boundaries.count();
  await codex.click();
  await expect(picker).toHaveText(before ?? "");
  const model = page.getByTestId(/^model-/).first();
  if (await model.count()) {
    await model.click();
    const effort = page.getByTestId(/^effort-/).first();
    if (await effort.isVisible()) await effort.click();
  } else {
    await page.getByRole("button", { name: "Use Codex", exact: true }).click();
  }
  await expect(page.getByTestId("picker-search")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("picker-search")).toHaveCount(0);
  await expect(picker).not.toHaveText(before ?? "");
  await expect(boundaries).toHaveCount(initialCount);
  await picker.click();
  await page.getByTestId("agent-fake").click();
  await page.getByPlaceholder("Search test scenarios…").fill("delegate");
  await page.getByTestId("model-delegate").click();
  await expect(picker).toContainText("delegate");
  await expect(boundaries).toHaveCount(initialCount);
});

async function startScenario(page: Page, model: string, prompt: string) {
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await page.getByPlaceholder("Search test scenarios…").fill(model);
  await page.getByTestId(`model-${model}`).click();
  await page.locator("textarea").fill(prompt);
  await page.getByTestId("new-send").click();
}

async function expandWorked(worked: Locator) {
  await expect(worked).toHaveAttribute("aria-expanded", "false", { timeout: 15000 });
  await worked.click();
}

test("short delegated results are readable without a disclosure", async ({ page }) => {
  await startScenario(page, "tools", "Review parser cases");
  const convo = page.getByTestId("conversation");
  const task = convo.getByTestId(/^subagent-itm/);
  await page.setViewportSize({ width: 360, height: 780 });
  await expect(page.getByRole("button", { name: "Open sidebar" })).toBeVisible();
  await expandWorked(convo.getByTestId("worked"));
  await expect(task).toContainText("Reviewed all three cases.");
  await task.scrollIntoViewIfNeeded();
  await expect(task).toBeInViewport();
  await expect(task).not.toHaveAttribute("aria-expanded", /./);
  await expect(convo.getByRole("button", { name: /Review parser cases, completed/ })).toHaveCount(0);
});

test("delegated results expand in place and keep their state when the right panel opens", async ({ page }, testInfo) => {
  await startScenario(page, "tools-rich", "Review parser cases");
  const transcript = page.getByTestId("conversation");
  const worked = transcript.getByTestId("worked");
  const task = transcript.getByRole("button", { name: "Review parser cases, completed" });
  const title = task.getByText("Review parser cases", { exact: true });
  const result = task.getByTestId("subagent-result");
  await expandWorked(worked);
  await expect(result).toHaveText("Reviewed all three cases.");
  await expect(task).not.toContainText("Whitespace around the");
  await expect(result).not.toContainText("**");
  const titleBefore = await title.boundingBox();
  const previewBefore = await result.boundingBox();
  if (!previewBefore) throw new Error("Result preview missing");
  await page.mouse.move(1, 1);
  await page.screenshot({ path: testInfo.outputPath("subagent-preview.png") });
  await task.click();
  await expect(task).toHaveAttribute("aria-expanded", "true");
  await expect(task).toContainText("Whitespace around the");
  await expect(task).not.toContainText("**");
  await expect(transcript.getByText(/^Reviewed all three cases\./)).toHaveCount(1);
  expect(await title.boundingBox()).toEqual(titleBefore);
  const expanded = await result.boundingBox();
  expect(expanded?.x).toBe(previewBefore.x);
  expect(expanded?.y).toBe(previewBefore.y);
  expect(expanded?.height).toBeGreaterThan(previewBefore.height);
  await page.mouse.move(1, 1);
  await page.screenshot({ path: testInfo.outputPath("subagent-full-result.png") });
  await worked.click();
  await expect(task).toHaveCount(0);
  await expect(transcript.getByTestId("trace-segment")).toHaveCount(0);
  await expandWorked(worked);
  await expect(task).toHaveAttribute("aria-expanded", "true");
  await page.getByTestId("toggle-workbench").click();
  await expect(page.getByTestId("workbench-launcher")).toBeVisible();
  await expect(task).toHaveAttribute("aria-expanded", "true");
});

test("a subagent group keeps its header in place and opens each child thread", async ({ page }, testInfo) => {
  await startScenario(page, "worktree", "Review both sandbox edits");
  const convo = page.getByTestId("conversation");
  const group = convo.getByTestId("subagent-group");
  const first = convo.getByRole("link", { name: "Sandbox worktree A, completed" });
  const second = convo.getByRole("link", { name: "Sandbox worktree B, completed" });
  await expect(convo.getByText("Received the delegated task update.", { exact: true }).first()).toBeVisible();
  await expandWorked(convo.getByTestId("worked").first());
  await expect(first).toBeVisible({ timeout: 15000 });
  await expect(second).toBeVisible();
  await group.scrollIntoViewIfNeeded();
  await expect(group).toHaveAttribute("aria-expanded", "true");
  await expect(group).not.toContainText("completed");
  const title = group.getByText("2 subagents", { exact: true });
  const before = await title.boundingBox();
  await group.click();
  await expect(first).toHaveCount(0);
  await expect(second).toHaveCount(0);
  await expect(group).toContainText("2 completed");
  expect(await title.boundingBox()).toEqual(before);
  await page.screenshot({ path: testInfo.outputPath("subagents-folded.png") });
  await group.click();
  await expect(first).toBeVisible();
  expect(await title.boundingBox()).toEqual(before);
  await page.screenshot({ path: testInfo.outputPath("subagents-expanded.png") });
  await first.click();
  await expect(page.getByTestId("workbench").getByTestId("side-chat-title")).toContainText("Sandbox worktree A");
  await expect(page.getByTestId("thread-title")).toContainText("Review both sandbox edits");
});
