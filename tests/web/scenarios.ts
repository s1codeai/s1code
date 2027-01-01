import { expect, test, type Locator, type Page } from "@playwright/test";
import { activeThread, type Snapshot } from "./checkout";
import { call } from "./daemon";

export async function clickAndWaitForHistory(item: Locator) {
  await Promise.all([
    item.page().evaluate(() => new Promise<void>((resolve) => {
      window.addEventListener("popstate", () => resolve(), { once: true });
    })),
    item.click(),
  ]);
}

export async function pickScenario(page: Page, model: string, trigger: "new-agent-menu" | "agent-menu" | "side-agent-menu" | "new-workstream-model" | "project-work-review" = "new-agent-menu") {
  await page.getByTestId("picker-open-search").click();
  await page.getByTestId("picker-search").locator("input").fill(model);
  await page.getByTestId(`model-${model}`).click();
  await expect(page.getByTestId(trigger)).toContainText(model);
  await expect(page.getByTestId("picker-card")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("picker-panel")).toBeHidden();
}

export async function chooseScenario(page: Page, model: string) {
  await page.getByTestId("new-agent-menu").click();
  await page.getByTestId("new-agent-fake").click();
  await pickScenario(page, model);
}

export async function startScenario(page: Page, model: string, prompt: string) {
  await page.goto("/");
  await expect(page.getByTestId("agent-menu")).toBeVisible({ timeout: 20000 });
  await page.getByTestId("nav-new").click();
  await chooseScenario(page, model);
  const input = page.getByTestId("new-input");
  await input.locator("textarea").fill(prompt);
  await expect(input).toContainText(prompt);
  const send = page.getByTestId("new-send");
  await expect(send).toBeEnabled();
  await send.click();
  await expect(page.getByTestId("conversation")).toBeVisible({ timeout: 15000 });
}

export async function say(page: Page, text: string) {
  await page.getByTestId("composer-input").locator("textarea").fill(text);
  await page.getByTestId("send").click();
  const transcript = page.getByTestId("conversation");
  const bottom = async (found: Locator) => Math.max(-Infinity, ...await found.evaluateAll((nodes) => nodes.map((node) => node.getBoundingClientRect().bottom)));
  await expect.poll(async () => {
    const asked = await bottom(transcript.getByTestId(/^bubble-text-/).filter({ hasText: text, visible: true }));
    const answered = await bottom(transcript.getByTestId(/^(copy-answer|worked)$/).filter({ visible: true }));
    return answered > (Number.isFinite(asked) ? asked : 0);
  }).toBe(true);
}

export async function sendImages(page: Page, shapes: Record<string, [width: number, height: number]>) {
  const names = Object.keys(shapes);
  const chat = page.getByTestId("conversation");
  await expect(chat).toContainText("No attachments or file mentions.");
  const input = page.getByTestId("composer-input");
  await input.click();
  await input.locator("textarea").evaluate(async (field, entries) => {
    const data = new DataTransfer();
    for (const [index, [name, [width, height]]] of entries.entries()) {
      const canvas = new OffscreenCanvas(width, height);
      const brush = canvas.getContext("2d")!;
      brush.fillStyle = `hsl(${index * 80} 60% 50%)`;
      brush.fillRect(0, 0, width, height);
      data.items.add(new File([await canvas.convertToBlob({ type: "image/png" })], name, { type: "image/png" }));
    }
    field.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
  }, Object.entries(shapes));
  for (const name of names) await expect(input).toContainText(name);
  await page.getByTestId("send").click();
  for (const name of names) await expect(chat).toContainText(`${name} (image/png`);
  return page.getByRole("button", { name: `Preview ${names[0]}` });
}

export const pendingChats = (page: Page) => page.getByTestId("pending-chat").filter({ visible: true });

const threadRow = (page: Page, title: string) => page.getByTestId("sidebar").getByRole("button", { name: title, exact: true });

export const scenarioTest = test.extend<{ startChat: (model: string, prompt: string, title?: string) => Promise<void> }>({
  startChat: async ({ page, baseURL }, use) => {
    const created: string[] = [];
    await use(async (model, prompt, title = prompt) => {
      await startScenario(page, model, prompt);
      await expect(threadRow(page, title)).toHaveAttribute("aria-selected", "true");
      const { threadId } = await activeThread(page, baseURL!);
      created.push(threadId);
    });
    for (const threadId of created) {
      expect((await call(baseURL!, "thread.delete", { thread_id: threadId })).ok).toBe(true);
    }
  },
});

async function runningChats(page: Page, title: string) {
  const { result } = await call<Snapshot>(new URL(page.url()).origin, "env.subscribe");
  return result?.threads.filter((thread) => thread.title === title && ["running", "waiting_approval"].includes(thread.status));
}

export async function markDone(page: Page, title: string) {
  const row = threadRow(page, title);
  const message = "a chat that is still running cannot be marked done, stop it or delete it instead";
  await expect.poll(() => runningChats(page, title), { message }).toEqual([]);
  await row.click({ button: "right" });
  await page.getByTestId("thread-menu-archive").click();
  await expect(row).toHaveCount(0);
  await expect(page.getByRole("status", { name: title }).getByTestId("notice-action")).toBeVisible();
}

export async function deleteThread(page: Page, title: string) {
  const row = threadRow(page, title);
  await row.click({ button: "right" });
  await page.getByTestId("thread-menu-delete").click();
  const confirm = page.getByTestId("confirm-accept");
  await confirm.click();
  await expect(confirm).toHaveCount(0);
  await expect(row).toHaveCount(0);
}

export async function topmostWorked(transcript: Locator) {
  const rows = transcript.getByTestId("worked").filter({ visible: true });
  await expect(rows.first()).toBeVisible();
  await rows.evaluateAll((nodes) => {
    for (const marked of document.querySelectorAll("[data-topmost-worked]")) marked.removeAttribute("data-topmost-worked");
    const top = (node: Element) => node.getBoundingClientRect().top;
    nodes.reduce((first, node) => top(node) < top(first) ? node : first).setAttribute("data-topmost-worked", "");
  });
  return transcript.locator("[data-topmost-worked]");
}

export async function unfoldWorked(transcript: Locator) {
  const worked = await topmostWorked(transcript);
  if (await worked.getAttribute("aria-expanded") === "false") await worked.click();
}

export const arrivedResult = (transcript: Locator, title: string) =>
  transcript.getByRole("button", { name: new RegExp(`^Delegated results arrived.*${title}`) }).filter({ visible: true });

export async function resultsArrived(transcript: Locator, titles: string[]) {
  const folded = transcript.locator('[data-testid="worked"][aria-expanded="false"]').filter({ visible: true });
  const reveal = () => expect.poll(async () => {
    if (await folded.count()) await folded.last().click();
    const lines = await Promise.all(titles.map((title) => arrivedResult(transcript, title).count()));
    return lines.every((count) => count > 0);
  }, { timeout: 20000 }).toBe(true);
  await reveal();
  await expect(transcript.getByTestId("working")).toHaveCount(0, { timeout: 20000 });
  await reveal();
}

export async function openSegments(transcript: Locator) {
  const folded = transcript.locator('[data-testid="trace-segment"][aria-expanded="false"]').filter({ visible: true });
  await expect(folded.first()).toBeVisible();
  for (let left = await folded.count(); left > 0; left--) {
    await folded.first().click();
    await expect(folded).toHaveCount(left - 1);
  }
}
