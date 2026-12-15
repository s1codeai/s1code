import { expect, type Locator, type Page } from "@playwright/test";

export async function pickScenario(page: Page, model: string, trigger: "new-agent-menu" | "agent-menu" = "new-agent-menu") {
  await page.getByTestId("picker-open-search").click();
  await page.getByTestId("picker-search").locator("input").fill(model);
  await page.getByTestId(`model-${model}`).click();
  await expect(page.getByTestId(trigger)).toContainText(model);
  await expect(page.getByTestId("picker-card")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("picker-panel")).toBeHidden();
}

export async function startScenario(page: Page, model: string, prompt: string) {
  await page.goto("/");
  await page.getByTestId("nav-new").click();
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await pickScenario(page, model);
  const input = page.getByTestId("new-input");
  await input.locator("textarea").fill(prompt);
  await expect(input).toContainText(prompt);
  const send = page.getByTestId("new-send");
  await expect(send).toBeEnabled();
  await send.click();
  await expect(page.getByTestId("conversation")).toBeVisible({ timeout: 15000 });
}

export async function archiveThread(page: Page, title: string) {
  const row = page.getByTestId("sidebar").getByRole("button", { name: title, exact: true });
  await row.click({ button: "right" });
  await page.getByTestId("thread-menu-archive").click();
  await expect(row).toHaveCount(0);
}

export async function topmostWorked(transcript: Locator) {
  const rows = transcript.getByTestId("worked").filter({ visible: true });
  await expect(rows.first()).toBeVisible();
  const tops = await rows.evaluateAll((nodes) => nodes.map((node) => node.getBoundingClientRect().top));
  return rows.nth(tops.indexOf(Math.min(...tops)));
}

export async function openSegments(transcript: Locator) {
  const folded = transcript.locator('[data-testid="trace-segment"][aria-expanded="false"]').filter({ visible: true });
  await expect(folded.first()).toBeVisible();
  for (let left = await folded.count(); left > 0; left--) {
    await folded.first().click();
    await expect(folded).toHaveCount(left - 1);
  }
}
