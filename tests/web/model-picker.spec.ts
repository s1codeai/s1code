import { resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { call } from "./daemon";

test("a narrow permission sheet leaves the model picker open after selection", async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 820 });
  await page.goto("/");
  await page.getByTestId("agent-menu").click();
  await page.getByTestId("permission-menu").click();
  const mode = page.getByTestId("permission-approvalRequired");
  await expect(mode).toBeInViewport({ ratio: 1 });
  await mode.click();
  await expect(mode).toBeHidden();
  await expect(page.getByTestId("picker-search")).toBeVisible();
});

async function useProvider(origin: string, id: string, instance: object, run: () => Promise<void>) {
  const mutate = async (change: object) => {
    const response = await call(origin, "settings.update", { provider_instance_mutation: { instance_id: id, ...change } });
    expect(response.ok).toBe(true);
  };
  await mutate({ operation: "create", instance });
  try {
    await run();
  } finally {
    await mutate({ operation: "remove" });
  }
}

test("a long Claude catalog reopens at the selected model and preserves its own levels", async ({ page, baseURL }) => {
  await useProvider(baseURL!, "picker-claude", {
    driver: "claude", display_name: "Claude Snapshot",
    config: { binary_path: resolve("../../crates/s1-claude/tests/support/catalog.py") },
  }, async () => {
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("nav-new").click();
    const picker = id("new-agent-menu");
    await picker.click();
    await id("new-agent-picker-claude").click();
    await expect(id("model-haiku")).toContainText("Haiku 5.5");
    await expect(id("picker-model-count")).toHaveText(`${await id("picker-models").getByTestId(/^model-/).count()} models`);
    const older = id("model-claude-sonnet-4-6");
    await older.scrollIntoViewIfNeeded();
    await older.click();
    await expect(picker).toContainText("Sonnet 4.6");
    await expect(id("effort-xhigh")).toHaveCount(0);
    await id("effort-max").click();
    await expect(picker).toContainText("Max");
    await page.keyboard.press("Escape");
    await expect(id("picker-search")).toBeHidden();
    await picker.click();
    await expect(older).toBeInViewport({ ratio: 1 });
    await expect(id("effort-max")).toHaveAttribute("aria-selected", "true");
    await id("effort-default").click();
    await expect(picker).toContainText("Default");
  });
});

for (const locale of ["en", "zh-CN"]) {
  test(`model and reasoning stay independent across browsing and resizing in ${locale}`, async ({ page, baseURL }, testInfo) => {
    await useProvider(baseURL!, "picker-fixture", {
      driver: "acp", display_name: "Fixture",
      config: { binary_path: resolve("../../crates/s1-daemon/tests/fixtures/acp-registry/agent.py"), launch_args: "--picker" },
    }, async () => {
      await page.addInitScript((lang) => {
        localStorage.setItem("nsh:dev.s1code.app:locale", lang);
        localStorage.setItem("nsh:dev.s1code.app:theme", lang === "en" ? "light" : "dark");
      }, locale);
      await page.goto("/");
      const id = (name: string) => page.getByTestId(name);
      await id("nav-new").click();
      const picker = id("new-agent-menu");
      await picker.click();
      await id("new-agent-picker-fixture").click();
      const hint = id("hint-text").filter({ visible: true });
      await id("model-fixture").hover();
      await expect(hint).toHaveCount(1);
      await expect(hint).toContainText("Fixture Model");
      await id("favorite-fixture").hover();
      await expect(hint).toHaveCount(1);
      await expect(hint).toHaveText(locale === "en" ? "Favorite model" : "收藏模型");
      await page.screenshot({ path: testInfo.outputPath("favorite.png") });
      await id("model-fixture").hover();
      await expect(hint).toContainText("Fixture Model");
      await id("model-fixture").click();
      await expect(picker).toContainText("Fixture Model");
      await expect(id("effort-low")).toContainText(locale === "en" ? "Low" : "低");
      await expect(id("effort-low")).toBeFocused();
      await id("effort-deliberate").hover();
      await expect(id("picker-effort-description")).toHaveText("Spend more time on difficult tasks.");
      await page.screenshot({ path: testInfo.outputPath("hover.png") });
      await page.keyboard.press("ArrowDown");
      await expect(id("effort-deliberate")).toBeFocused();
      await page.keyboard.press("Enter");
      await expect(picker).toContainText("Think longer");
      await expect(picker.locator("img")).toHaveCount(0);
      const label = picker.getByText("Fixture Model", { exact: true });
      const effort = picker.getByText("Think longer", { exact: true });
      const metrics = (text: typeof label) => text.evaluate(node => {
        const { y, height } = node.getBoundingClientRect();
        const { fontSize, lineHeight } = getComputedStyle(node);
        return { y, height, fontSize, lineHeight };
      });
      expect(await metrics(effort)).toEqual(await metrics(label));
      await expect(id("picker-search")).toBeVisible();
      await page.screenshot({ path: testInfo.outputPath("reasoning.png") });
      await id("new-agent-fake").click();
      await expect(id("model-import-stream")).toBeVisible();
      await expect(picker).toContainText("Fixture Model");
      await expect(id("effort-deliberate")).toBeVisible();
      const search = id("picker-search").locator("input");
      await search.fill("import-stream");
      await page.setViewportSize({ width: 390, height: 720 });
      await expect(id("nav-new")).toBeHidden();
      await expect(search).toHaveValue("import-stream");
      await expect(id("model-import-stream")).toBeVisible();
      await expect(id("effort-low")).toBeInViewport();
      await id("effort-low").click();
      await expect(picker).toContainText(locale === "en" ? "Low" : "低");
      await expect(picker).toContainText("Fixture Model");
      await page.screenshot({ path: testInfo.outputPath("reasoning-narrow.png") });
      await id("picker-close").click();
      await expect(id("picker-search")).toBeHidden();
      await picker.click();
      await expect(search).toHaveValue("");
      await expect(id("effort-deliberate")).toBeVisible();
      await id("new-agent-fake").click();
      await id("model-import-stream").click();
      await expect(id("effort-low")).toHaveCount(0);
      await expect(picker).toContainText("import-stream");
    });
  });
}
