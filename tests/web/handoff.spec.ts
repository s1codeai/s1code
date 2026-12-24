import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { paste } from "./paste";
import { expect, test, type Page } from "@playwright/test";
import { startPeer, type Peer } from "./daemon";
import { connectedTo, newChatOn, pairInSettings } from "./pairing";

async function request(page: Page, source: Peer) {
  const origin = await newChatOn(page, source, "move-thread");
  await page.getByTestId("new-input").locator("textarea").fill("Continue this on the build machine");
  await page.getByTestId("new-send").click();
  const card = page.getByTestId(/^move-card-/);
  await expect(card).toContainText("Check the transferred workspace.", { timeout: 25000 });
  return { card, origin };
}

test("a move can be declined or started again from the thread menu", async ({ page }) => {
  const source = await startPeer();
  try {
    const { card } = await request(page, source);
    await page.getByTestId("move-choose").click();
    await expect(page.getByTestId("move-dialog")).toContainText("Link a machine");
    await expect(page.getByTestId("move-instructions")).toContainText("Check the transferred workspace.");
    await page.getByTestId("move-dialog-close").click();
    await page.getByTestId("move-decline").click();
    await expect(card).toContainText("Conversation kept here");
    await expect(page.getByTestId("composer-input")).toBeVisible();
    await page.getByTestId("thread-title").click({ button: "right" });
    await page.getByTestId("thread-menu-handoff").click();
    await expect(page.getByTestId("move-submit")).toBeDisabled();
    await expect(page.getByTestId("move-dialog")).toContainText("Continue this on the build machine");
    await page.getByTestId("move-dialog-close").click();
    await expect(page.getByTestId("composer-input")).toBeVisible();
    await page.getByTestId("nav-search").click();
    await page.getByTestId("search-command").getByRole("textbox").fill("handoff");
    await page.getByTestId("search-dialog").getByText("Continue on another machine", { exact: true }).click();
    await expect(page.getByTestId("move-dialog")).toContainText("Continue this on the build machine");
    await page.getByTestId("move-dialog-close").click();
    await expect(page.getByTestId("move-dialog")).toBeHidden();
  } finally {
    await source.stop();
  }
});

async function linkFromMove(page: Page, target: Peer, name = "Build machine") {
  const move = page.getByTestId("move-dialog");
  await expect(move).toContainText("Link a machine");
  await page.getByTestId("move-link").click();
  const link = page.getByTestId("peer-dialog");
  await link.getByTestId("peer-target").click();
  await page.getByTestId("peer-target-manual").click();
  await link.getByTestId("peer-access").click();
  await expect(page.getByTestId("peer-access-approvalRequired")).toBeVisible();
  await expect(page.getByTestId("peer-access-readOnly")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("peer-access-approvalRequired")).toHaveCount(0);
  const invitation = target.invitation("orchestration:read", "orchestration:operate");
  await link.getByTestId("peer-address").locator("input").fill(invitation.href);
  await link.getByTestId("peer-confirm").click();
  await expect(link).toBeHidden();
  await expect(move).toContainText(name);
  return invitation;
}

async function moveToLinkedMachine(page: Page, target: Peer) {
  await page.getByTestId("move-choose").click();
  const invitation = await linkFromMove(page, target);
  const move = page.getByTestId("move-dialog");
  await expect(move).toContainText("own folder");
  await expect(page.getByTestId("move-submit")).toBeEnabled();
  await page.getByTestId("move-submit").click();
  await expect(move).toBeHidden();
  return invitation;
}

test("moving a scratch chat closes the composer and opens the target over the link after a reload", async ({ page }) => {
  const source = await startPeer();
  const target = await startPeer();
  try {
    await target.run("environment", "name", "Build machine");
    const { card, origin } = await request(page, source);
    const invitation = await moveToLinkedMachine(page, target);
    await expect(page.getByTestId("move-moved")).toContainText("Build machine", { timeout: 20000 });
    await expect(card).toContainText("Conversation moved");
    await expect(page.getByTestId("composer-input")).toHaveCount(0);
    await expect(page.locator("body")).not.toContainText(invitation.hash.slice(7));
    const reader = page.getByTestId("linked-thread");
    await expect(reader).toContainText("Resumed with the conversation and its workspace.", { timeout: 15000 });
    await expect(reader.getByTestId(/^linked-answer-/).last()).toContainText("Resumed with the conversation");
    await expect(reader.getByTestId("move-divider")).toContainText("Moved from");
    await expect(reader).not.toContainText("Check the transferred workspace.");
    await expect(page.getByTestId("sidebar").getByRole("button", { name: "Continue this on the build machine", exact: true })).toHaveCount(1);
    await page.getByTestId("linked-thread-close").click();
    await expect(reader).toBeHidden();
    const reconnected = connectedTo(page, new URL(origin).host);
    await page.reload();
    await reconnected;
    await expect(page.getByTestId("agent-menu").or(reader)).toBeVisible();
    if (await page.getByTestId("agent-menu").isVisible()) {
      await page.getByTestId("sidebar").getByRole("button", { name: "Continue this on the build machine", exact: true }).click();
    }
    await expect(reader).toBeVisible();
    await expect(page.getByTestId("move-moved")).toContainText("Build machine");
    await expect(page.getByTestId("composer-input")).toHaveCount(0);

    await expect(reader).toContainText("Resumed with the conversation and its workspace.", { timeout: 15000 });
    await expect(reader).toContainText("Continue this on the build machine");
    await expect(reader.getByRole("textbox")).toHaveCount(0);
    await page.getByTestId("linked-thread-close").click();
    await expect(page.getByTestId("move-open")).toBeVisible();
    await page.getByTestId("move-open").click();
    await expect(reader).toContainText("Build machine");
  } finally {
    await Promise.all([source.stop(), target.stop()]);
  }
});

test("a limited move offers pairing and keeps the unsent text and image on the destination composer", async ({ page }) => {
  const source = await startPeer();
  const target = await startPeer();
  const id = (name: string) => page.getByTestId(name);
  try {
    await target.run("environment", "name", "Build machine");
    await request(page, source);
    const editor = id("composer-input");
    await editor.click();
    await paste(editor, "design.png");
    await expect(id("composer-bar-attachments").getByRole("img", { name: "design.png" })).toBeVisible();
    await page.keyboard.insertText("Keep this draft");
    await expect(editor).toContainText("Keep this draft");
    await moveToLinkedMachine(page, target);
    await expect(id("linked-thread")).toContainText("Resumed with the conversation", { timeout: 18000 });
    await id("linked-thread-connect").click();
    const pair = id("pair-dialog");
    await expect(pair).toBeVisible();
    const invitation = target.invitation();
    const address = pair.getByTestId("pair-link").locator("input");
    await expect(address).toHaveValue(invitation.origin);
    await address.fill(invitation.href);
    await pair.getByTestId("pair-continue").click();
    await expect(pair.getByTestId("pair-preview")).toBeVisible();
    await pair.getByTestId("pair-connect").click();
    await expect(pair).toBeHidden();
    await expect(id("linked-thread")).toBeHidden();
    await expect(id("move-received")).toBeVisible();
    await expect(editor).toContainText("Keep this draft");
    await expect(id("composer-bar-attachments").getByRole("img", { name: "design.png" })).toBeVisible();
    await id("move-adopt").click();
    await expect(id("move-received")).toBeHidden();
    await expect(editor).toContainText("Keep this draft");
    await expect(id("conversation")).not.toContainText("Keep this draft");
  } finally {
    await Promise.all([source.stop(), target.stop()]);
  }
});

test("the user who initiates a move between two paired machines continues on the destination immediately", async ({ page }) => {
  const source = await startPeer();
  const target = await startPeer();
  const id = (name: string) => page.getByTestId(name);
  try {
    await source.run("environment", "name", "Office");
    await target.run("environment", "name", "Build machine");
    await request(page, source);
    await pairInSettings(page, target.invitation().href);
    await expect(id("move-choose")).toBeVisible();
    const editor = id("composer-input");
    await editor.locator("textarea").fill("Draft for the other machine");
    await expect(editor).toContainText("Draft for the other machine");
    await moveToLinkedMachine(page, target);
    await expect(id("conversation")).toContainText("Resumed with the conversation", { timeout: 20000 });
    await expect(id("linked-thread")).toHaveCount(0);
    await expect(editor).toContainText("Draft for the other machine");
    await expect(id("move-received")).toHaveCount(0);
    await expect(id("thread-title")).toHaveAccessibleName("Continue this on the build machine");
    await expect(id("conversation")).not.toContainText("Draft for the other machine");
    const copies = id("sidebar").getByRole("button", { name: "Continue this on the build machine", exact: true });
    await expect(copies).toHaveCount(1);
    const divider = id("move-divider");
    await expect(divider).toContainText("Office");
    await expect(divider).toContainText("Build machine");
    await expect(id("conversation")).not.toContainText("Check the transferred workspace.");
    await divider.getByRole("button", { name: "Open original conversation" }).click();
    await expect(id("side-chat")).toContainText("Continued on Build machine");
    await expect(id("side-composer-input")).toHaveCount(0);
    await expect(editor).toContainText("Draft for the other machine");
    await id("close-workbench").click();
    await expect(id("side-chat")).toHaveCount(0);
    await id("thread-title").click({ button: "right" });
    await expect(id("thread-menu-handoff")).toBeEnabled();
    await id("thread-menu-handoff").click();
    await linkFromMove(page, source, "Office");
    await expect(id("move-submit")).toContainText("Office");
    await id("move-submit").click();
    await expect(divider).toContainText("Moved from Build machine", { timeout: 20000 });
    await expect(copies).toHaveCount(1);
    await id("nav-search").click();
    await id("search-command").getByRole("textbox").fill("continue this on the build machine");
    const result = id("search-dialog").getByText("Continue this on the build machine", { exact: true });
    await expect(result).toHaveCount(1);
    await expect(id("search-dialog").getByText("Office", { exact: true })).toBeVisible();
    await id("search-command").getByRole("textbox").fill("Office");
    await expect(result).toBeVisible();
    await result.click();
    await expect(id("search-dialog")).toBeHidden();
    await expect(id("move-received")).toHaveCount(0);
    await expect(editor).toContainText("Draft for the other machine");
  } finally {
    await Promise.all([source.stop(), target.stop()]);
  }
});

function repository(peer: Peer, name: string, key: string) {
  const folder = join(dirname(peer.socket), name);
  mkdirSync(folder);
  const git = (...args: string[]) => execFileSync("git", ["-C", folder, ...args], { encoding: "utf8" });
  git("init", "--quiet", "-b", "main");
  git("remote", "add", "origin", `https://example.test/team/${key}.git`);
  writeFileSync(join(folder, "test.txt"), "base");
  git("add", ".");
  git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.test", "-c", "commit.gpgSign=false", "commit", "--quiet", "-m", "seed");
  return folder;
}

test("a missing project can be added without losing the move and a different repository is never overwritten", async ({ page }) => {
  const source = await startPeer();
  const target = await startPeer();
  const id = (name: string) => page.getByTestId(name);
  try {
    await source.run("environment", "name", "Office");
    await target.run("environment", "name", "Build machine");
    const local = repository(source, "office", "same");
    const other = repository(target, "other", "unrelated");
    const checkout = repository(target, "matching", "same");
    await source.run("chat", "--agent", "fake", "--model", "profile", "--project", local, "Move the checkout");
    writeFileSync(join(local, "test.txt"), "private edit");
    await page.goto("/");
    await pairInSettings(page, source.invitation().href);
    await pairInSettings(page, target.invitation().href);
    await id("sidebar").getByRole("button", { name: "Move the checkout", exact: true }).click();
    await expect(id("thread-title")).toHaveAccessibleName("Move the checkout");
    await id("thread-title").click({ button: "right" });
    await id("thread-menu-handoff").click();
    await linkFromMove(page, target);
    await expect(id("move-submit")).toHaveText("Add project and move");
    await id("move-submit").click();
    const add = id("add-project");
    await expect(add).toBeVisible();
    await add.getByTestId("dialog-close").click();
    await expect(id("move-dialog")).toBeVisible();
    await expect(id("composer-input")).toHaveCount(1);
    await id("move-submit").click();
    await add.getByTestId("add-project-source-clone").click();
    await add.getByTestId("add-project-repository").click();
    const missing = `file://${join(dirname(target.socket), "missing.git")}`;
    await add.getByTestId("add-project-repository-search").getByRole("textbox").fill(missing);
    await add.getByTestId(`add-project-clone-${missing}`).click();
    await add.getByTestId("add-project-place").click();
    await add.getByTestId("folder-chooser-search").getByRole("textbox").fill(`${dirname(target.socket)}/`);
    await expect(add.getByTestId("folder-chooser-row-matching")).toBeVisible();
    await add.getByTestId("folder-chooser-choose").click();
    await add.getByTestId("add-project-submit").click();
    await expect(add).toBeHidden();
    await expect(id("move-dialog")).toContainText("Project setup did not finish");
    await expect(id("composer-input")).toHaveCount(1);
    const choose = async (folder: string) => {
      await id("move-submit").click();
      await expect(add).toBeVisible();
      await add.getByTestId("add-project-folder").click();
      await add.getByTestId("folder-chooser-search").getByRole("textbox").fill(`${folder}/`);
      await expect(add.getByTestId("folder-chooser-target")).toContainText(folder.split("/").at(-1)!);
      await add.getByTestId("folder-chooser-choose").click();
      await expect(add.getByTestId("add-project-folder")).toHaveAccessibleName(folder);
      await add.getByTestId("add-project-submit").click();
      await expect(add).toBeHidden();
    };
    await choose(other);
    await expect(id("move-dialog")).toContainText("Add this repository");
    await expect(id("composer-input")).toHaveCount(1);
    await choose(checkout);
    await expect(id("move-dialog")).toBeHidden();
    await expect(id("composer-input")).toBeVisible();
    await expect(id("composer-place")).toContainText("matching");
    await expect(id("conversation")).toContainText("Move the checkout");
    expect(readFileSync(join(other, "test.txt"), "utf8")).toBe("base");
    expect(readFileSync(join(checkout, "test.txt"), "utf8")).toBe("base");
    expect(readFileSync(join(local, "test.txt"), "utf8")).toBe("private edit");
  } finally {
    await Promise.all([source.stop(), target.stop()]);
  }
});
