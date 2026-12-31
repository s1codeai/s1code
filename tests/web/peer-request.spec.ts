import { mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, test, type Page } from "@playwright/test";
import { startPeer, type Peer } from "./daemon";
import { connectedTo, newChatOn } from "./pairing";

async function askForLink(page: Page, source: Peer) {
  const origin = await newChatOn(page, source, "link-machine");
  await page.getByTestId("new-input").locator("textarea").fill("Use the build host");
  await page.getByTestId("new-send").click();
  const card = page.getByTestId(/^link-card-/);
  await expect(card).toContainText("Run the tests on another machine.", { timeout: 25000 });
  await expect(card).toContainText("Read only");
  return { card, origin };
}

test("an agent receives the decision without the pairing code and the card stays resolved on reload", async ({ page }) => {
  const source = await startPeer();
  const target = await startPeer();
  try {
    await target.run("environment", "name", "Build host");
    const repo = join(dirname(target.socket), "repository");
    mkdirSync(repo);
    await target.run("chat", "--agent", "fake", "--model", "profile", "--project", repo, "Build report");
    const { card, origin } = await askForLink(page, source);
    await page.getByTestId("link-request-choose").click();
    const dialog = page.getByTestId("peer-dialog");
    await expect(dialog).toBeVisible();
    await dialog.getByTestId("peer-target").click();
    await page.getByTestId("peer-target-manual").click();
    const invitation = target.invitation("orchestration:read");
    await dialog.getByTestId("peer-address").locator("input").fill(invitation.href);
    await dialog.getByTestId("peer-confirm").click();
    await expect(dialog).toBeHidden();
    await expect(card).toContainText("Linked");
    await expect(card).toContainText("Build host");
    await expect(card).toContainText("Read only");
    await expect(page.getByText("Received the machine link decision.", { exact: true }).filter({ visible: true })).toBeVisible();
    await expect(page.locator("body")).not.toContainText(invitation.hash.slice(7));
    const restored = connectedTo(page, new URL(origin).host);
    await page.reload();
    await restored;
    await expect(page.getByTestId("agent-menu")).toBeVisible();
    const row = page.getByTestId("sidebar").getByRole("button", { name: "Use the build host", exact: true });
    await row.click();
    await expect(page.getByTestId("thread-title")).toHaveAccessibleName("Use the build host");
    await expect(card).toContainText("Build host", { timeout: 20000 });
    await expect(page.getByTestId("link-request-choose")).toHaveCount(0);
    await expect(page.locator("body")).not.toContainText(invitation.hash.slice(7));
    const editor = page.getByTestId("composer-input");
    await editor.click();
    await page.keyboard.insertText("@Build");
    const option = page.getByTestId(/^mention-machine:/).filter({ hasText: "Build host" });
    await expect(option).toBeVisible();
    await option.click();
    const chip = editor.getByTestId(/^mention-chip-.*environment/);
    await expect(chip).toHaveText("Build host");
    const reference = await chip.getAttribute("data-testid");
    expect(reference).toMatch(/environment\/[a-f0-9-]{36}\)$/);
    expect(reference).not.toContain(invitation.hostname);
    await page.getByRole("link", { name: "Build report", exact: true }).click();
    const reader = page.getByTestId("linked-thread");
    await expect(reader).toContainText("Viewing through");
    await expect(reader).toContainText("Read only");
    await expect(reader.getByTestId(/^linked-item-/).first()).toBeVisible();
    await expect(reader.getByRole("textbox")).toHaveCount(0);
    await expect(reader.getByTestId("linked-thread-add")).toHaveCount(0);
    const devices = target.command("devices", "list");
    const device = devices.split("\n").find((line) => line.includes("\tpaired\ts1code"))!.split("\t")[0];
    await target.run("devices", "revoke", device);
    await expect(reader.getByTestId(/^linked-item-/)).toHaveCount(0);
    await page.getByTestId("linked-thread-close").click();
    await expect(reader).toBeHidden();
  } finally {
    await Promise.all([source.stop(), target.stop()]);
  }
});

test("closing the machine picker leaves the decision open until the user declines", async ({ page }) => {
  const source = await startPeer();
  try {
    const { card } = await askForLink(page, source);
    await page.getByTestId("link-request-choose").click();
    await page.getByTestId("peer-cancel").click();
    await expect(page.getByTestId("peer-dialog")).toBeHidden();
    await page.getByTestId("link-request-decline").click();
    await expect(card).toContainText("Machine link declined");
    await expect(page.getByTestId("link-request-choose")).toHaveCount(0);
    await expect(page.getByText("Received the machine link decision.", { exact: true }).filter({ visible: true })).toBeVisible();
  } finally {
    await source.stop();
  }
});
