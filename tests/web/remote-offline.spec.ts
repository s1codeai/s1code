import { expect, test } from "@playwright/test";
import { openSeededThread } from "./checkout";
import { startPeer } from "./daemon";
import { hostThatLeaves } from "./outage";
import { newChatOn, openMachines } from "./pairing";
import { markDone, deleteThread, pendingChats, startScenario } from "./scenarios";

const waiting = "Waiting for connection";

test("a chat started while the host is away can be edited again and begins by itself once it is back", async ({ page }) => {
  const launched: unknown[] = [];
  const host = await hostThatLeaves(page, ({ op, params }) => {
    if (op === "thread.launch") launched.push(params.initial_message);
  });
  await openSeededThread(page);
  await page.getByTestId("nav-new").click();
  const workspace = page.getByTestId("new-worktree-toggle");
  await expect(workspace).toBeVisible();
  await host.leave();
  await expect(page.getByTestId("new-project-menu")).toContainText("Reconnecting");
  await expect(workspace).toBeVisible();
  const text = "Begin when the host is back";
  const input = page.getByTestId("new-input");
  await input.locator("textarea").fill(text);
  await page.getByTestId("new-send").click();
  const stage = page.getByTestId("new-launch-stage");
  await expect(page.getByTestId("launch-bubble")).toHaveText(text);
  await expect(stage).toHaveText(waiting);
  await page.getByTestId("launch-preview").getByRole("button", { name: "Return to draft" }).click();
  await expect(input).toContainText(text);
  await page.getByTestId("new-send").click();
  await expect(stage).toHaveText(waiting);
  await page.getByTestId("nav-new").click();
  await expect(input).not.toContainText(text);
  await pendingChats(page).click();
  await expect(stage).toHaveText(waiting);
  expect(launched).toEqual([]);
  host.comeBack();
  await expect(page.getByTestId("conversation").getByTestId(/^bubble-text-/)).toHaveText(text);
  expect(launched).toEqual([text]);
  await deleteThread(page, text);
});

test("a message written while the host is away leaves once when it is back", async ({ page }) => {
  const sent: unknown[] = [];
  const host = await hostThatLeaves(page, ({ op, params }) => {
    if (op === "message.dispatch") sent.push(params.text);
  });
  const title = "A chat during an outage";
  await startScenario(page, "attach", title);
  const chat = page.getByTestId("conversation");
  await expect(chat).toContainText("No attachments or file mentions.");
  await host.leave();
  await expect(page.getByTestId("thread-env")).toHaveAccessibleDescription(/Reconnecting/);
  await expect(page.getByTestId("notice-chips")).toHaveCount(0);
  const text = "Written during the outage";
  await page.getByTestId("composer-input").locator("textarea").fill(text);
  await page.getByTestId("send").click();
  const bubble = chat.getByTestId(/^bubble-text-/).filter({ hasText: text, visible: true });
  await expect(bubble).toHaveCount(1);
  await expect(chat.getByTestId(/^delivery-/)).toHaveCount(0);
  await expect(page.getByTestId("composer-input")).not.toContainText(text);
  expect(sent).toEqual([]);
  host.comeBack();
  await expect.poll(() => sent).toEqual([text]);
  await expect(chat.getByTestId(/^delivery-/)).toHaveCount(0);
  await expect(bubble).toHaveCount(1);
  await markDone(page, title);
});

test("a message cut off on its way cannot be taken back and arrives once when the host returns", async ({ page }) => {
  const sent: unknown[] = [];
  const host = await hostThatLeaves(page, ({ op, params }) => {
    if (op !== "message.dispatch") return;
    sent.push(params.client_msg_id);
    if (sent.length === 1) void host.leave();
  });
  const title = "A chat with a cut connection";
  await startScenario(page, "attach", title);
  const chat = page.getByTestId("conversation");
  await expect(chat).toContainText("No attachments or file mentions.");
  const text = "Perhaps already there";
  await page.getByTestId("composer-input").locator("textarea").fill(text);
  await page.getByTestId("send").click();
  await expect(page.getByTestId("thread-env")).toHaveAccessibleDescription(/Reconnecting/);
  await expect(chat.getByTestId(/^delivery-/)).toHaveCount(0);
  await expect(chat.getByRole("button", { name: /^(Return to draft|Retry delivery)$/ })).toHaveCount(0);
  host.comeBack();
  await expect(page.getByTestId("thread-env")).toHaveAccessibleDescription("", { timeout: 20000 });
  await expect(chat.getByTestId("copy-answer").filter({ visible: true })).toHaveCount(2);
  await expect(chat.getByTestId(/^delivery-/)).toHaveCount(0);
  await expect(chat.getByTestId(/^bubble-text-/).filter({ hasText: text, visible: true })).toHaveCount(1);
  expect(new Set(sent).size).toBe(1);
  await markDone(page, title);
});

test("a chat waiting for a paired host goes away when that host is removed", async ({ page }) => {
  const peer = await startPeer();
  try {
    await newChatOn(page, peer, "attach");
    await peer.stop();
    await expect(page.getByTestId("new-project-menu")).toContainText("Reconnecting");
    const text = "Never leaves this device";
    const stored = () => page.evaluate(() => JSON.stringify({ ...localStorage }));
    await page.getByTestId("new-input").locator("textarea").fill(text);
    await page.getByTestId("new-send").click();
    await expect(page.getByTestId("new-launch-stage")).toHaveText(waiting);
    await expect(pendingChats(page)).toHaveCount(1);
    await expect.poll(stored).toContain(text);
    await openMachines(page);
      await page.getByTestId(/^env-map-node-[0-9a-f]{8}-/).click();
    await page.getByTestId(/^env-remote-menu-(?!local$)/).click();
    await page.getByTestId(/^env-remote-forget-/).click();
    await page.getByTestId("confirm-accept").click();
    await expect(page.getByTestId(/^env-map-node-[0-9a-f]{8}-/)).toHaveCount(0);
    await page.getByTestId("settings-back").click();
    await expect(page.getByTestId("new-input")).toBeVisible();
    await expect(pendingChats(page)).toHaveCount(0);
    await expect(page.getByTestId("launch-preview")).toHaveCount(0);
    await expect.poll(stored).not.toContain(text);
  } finally {
    await peer.stop();
  }
});
