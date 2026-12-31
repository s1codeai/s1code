import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { paste } from "./paste";
import { expect, test, type Page } from "@playwright/test";
import { call, observePeer, startPeer, type Peer } from "./daemon";
import { closeAddMachine, connectedTo, newChatOn, pairInSettings } from "./pairing";
import { chooseScenario } from "./scenarios";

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
    await page.getByTestId("thread-menu-move").click();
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
    const invitation = target.invitation();
    const address = id("add-machine-link").locator("input");
    await expect(address).toHaveValue(invitation.origin);
    await address.fill(invitation.href);
    await id("add-machine-submit").click();
    await expect(id("add-machine-ready")).toBeVisible();
    await closeAddMachine(page);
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
    await id("thread-menu-move").click();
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

async function chooseFolder(page: Page, folder: string) {
  const add = page.getByTestId("add-project");
  await expect(add).toBeVisible();
  await add.getByTestId("add-project-folder").click();
  await add.getByTestId("folder-chooser-search").getByRole("textbox").fill(`${folder}/`);
  await expect(add.getByTestId("folder-chooser-target")).toContainText(folder.split("/").at(-1)!);
  await add.getByTestId("folder-chooser-choose").click();
  await expect(add.getByTestId("add-project-folder")).toHaveAccessibleName(folder);
  await add.getByTestId("add-project-submit").click();
}

test("one repository can run on either machine without handing off or losing the draft", async ({ page }) => {
  const laptop = await startPeer();
  const studio = await startPeer();
  const a = await observePeer(laptop);
  const b = await observePeer(studio);
  const id = (name: string) => page.getByTestId(name);
  try {
    const checkout = repository(laptop, "atlas", "atlas");
    const other = repository(studio, "atlas-studio", "atlas");
    await laptop.run("environment", "name", "Work MacBook Pro");
    await studio.run("environment", "name", "Studio Mac mini");
    await laptop.run("chat", "--agent", "fake", "--model", "profile", "--project", checkout, "On laptop");
    await studio.run("chat", "--agent", "fake", "--model", "profile", "--project", other, "On studio");
    writeFileSync(join(checkout, "test.txt"), "Laptop only");
    await page.goto("/");
    await pairInSettings(page, laptop.invitation().href);
    await pairInSettings(page, studio.invitation().href);
    await id("nav-new").click();
    await id("new-project-menu").click();
    await id("new-project-picker").getByRole("textbox").fill("mbp");
    const project = page.getByTestId(new RegExp("^new-project-" + a.environmentId + "/"));
    await expect(project).toContainText("atlas");
    await project.click();
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    await chooseScenario(page, "profile");
    await id("new-project-menu").click();
    await expect(id("new-run-on-" + a.environmentId)).toHaveText("Work MacBook Pro");
    await expect(id("new-run-on-" + b.environmentId)).toHaveText("Studio Mac mini");
    await expect(id("new-run-on-add")).toHaveText("Add to another machine…");
    await page.setViewportSize({ width: 390, height: 760 });
    await expect(id("new-run-on-add")).toBeInViewport({ ratio: 0.98 });
    await page.keyboard.press("Escape");
    await expect(id("new-run-on-add")).toBeHidden();
    await expect(id("new-worktree-toggle")).toBeVisible();
    const row = async () => (await Promise.all(["new-project-menu", "new-branch-menu", "new-worktree-toggle", "new-agent-menu"].map((name) => id(name).boundingBox()))).map((box) => box!);
    await expect.poll(async () => (await row()).every((box, index, all) => index === 0 || all[index - 1]!.x + all[index - 1]!.width <= box.x + 1)).toBe(true);
    await expect.poll(async () => (await row()).at(-1)?.x + (await row()).at(-1)?.width).toBeLessThanOrEqual(390);
    await page.setViewportSize({ width: 1200, height: 800 });
    await id("new-input").locator("textarea").fill("Check this repo");
    await id("new-project-menu").click();
    await expect(id("new-run-on-" + a.environmentId)).toHaveAttribute("aria-checked", "true");
    await id("new-run-on-" + b.environmentId).click();
    await expect(id("new-project-menu").getByRole("img", { name: /Studio Mac mini$/ })).toHaveCount(1);
    await expect(id("new-project-menu")).toContainText("atlas");
    await id("new-project-menu").click();
    await expect(id("new-project-list").getByRole("option", { name: "atlas", exact: true })).toHaveCount(1);
    await expect(id("new-project-list")).toContainText("2 machines");
    await page.keyboard.press("Escape");
    await expect(id("new-project-picker")).toHaveCount(0);
    await expect(id("new-input")).toContainText("Check this repo");
    await expect(id("new-agent-menu")).not.toContainText("profile");
    await chooseScenario(page, "attach");
    await id("new-project-menu").click();
    await id("new-run-on-" + a.environmentId).click();
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    await expect(id("new-agent-menu")).toContainText("profile");
    await id("new-project-menu").click();
    await id("new-run-on-" + b.environmentId).click();
    await expect(id("new-agent-menu")).toContainText("attach");
    await expect(id("new-input")).toContainText("Check this repo");
    await chooseScenario(page, "profile");
    await id("new-send").click();
    await expect(id("conversation")).toContainText("Check this repo");
    await expect(id("composer-place").getByRole("img", { name: /Studio Mac mini$/ })).toHaveCount(1);
    await expect(id("new-run-on")).toHaveCount(0);
    const matches = (row: { title: string }) => row.title === "Check this repo";
    expect((await a.call("env.subscribe")).threads.some(matches)).toBe(false);
    const snapshot = await b.call("env.subscribe");
    const created = snapshot.threads.find(matches);
    expect(created.model_id).toBe("profile");
    expect(created.project_id).toBe(snapshot.projects.find((p: { workspace_root: string }) => p.workspace_root.endsWith("atlas-studio")).project_id);
    expect(readFileSync(join(checkout, "test.txt"), "utf8")).toBe("Laptop only");
    expect(readFileSync(join(other, "test.txt"), "utf8")).toBe("base");
    await id("nav-search").click();
    await id("search-command").getByRole("textbox").fill("mbp");
    await id("search-dialog").getByText("New chat in atlas on Work MacBook Pro", { exact: true }).click();
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    await expect(id("new-agent-menu")).toContainText("parser");
    const group = id("sidebar").getByRole("button", { name: "atlas", exact: true });
    await group.hover();
    await page.getByTestId(/^workspace-new-repo:/).click();
    await id("workspace-menu-new").click();
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    await group.click({ button: "right" });
    await id("workspace-menu-at-" + b.environmentId).hover();
    await id("workspace-menu-reveal").or(id("workspace-menu-copy")).first().waitFor();
    await id("workspace-menu-new").last().click();
    await expect(id("new-project-menu").getByRole("img", { name: /Studio Mac mini$/ })).toHaveCount(1);
    await group.hover();
    await page.getByTestId(/^workspace-new-repo:/).click();
    await id("workspace-menu-new").click();
    await expect(id("new-project-menu").getByRole("img", { name: /Studio Mac mini$/ })).toHaveCount(1);
    await expect(id("move-dialog")).toHaveCount(0);
  } finally {
    a.close();
    b.close();
    await Promise.all([laptop.stop(), studio.stop()]);
  }
});

test("a known GitHub checkout can be cloned on another machine without signing in to the forge again", async ({ page }) => {
  const laptop = await startPeer();
  const id = (name: string) => page.getByTestId(name);
  const checkout = repository(laptop, "atlas", "atlas");
  const attempts: string[] = [];
  try {
    execFileSync("git", ["-C", checkout, "remote", "set-url", "origin", "git@github.com:example/atlas.git"]);
    await laptop.run("environment", "name", "Work MacBook Pro");
    await laptop.run("chat", "--agent", "fake", "--model", "profile", "--project", checkout, "On laptop");
    await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
      const server = route.connectToServer();
      route.onMessage((data) => {
        const frame = JSON.parse(String(data));
        if (frame.op === "sourceControl.lookupRepository" || frame.op === "projectClone.start") {
          attempts.push(frame.params.remoteUrl ?? frame.op);
          route.send(JSON.stringify({ id: frame.id, ok: false, error: { code: "invalid_params", params: { reason: "clone_destination_not_empty" } } }));
          return;
        }
        server.send(data);
      });
    });
    await page.goto("/");
    await pairInSettings(page, laptop.invitation().href);
    await id("sidebar").getByRole("button", { name: "On laptop", exact: true }).click();
    await expect(id("thread-title")).toHaveAccessibleName("On laptop");
    await id("nav-new").click();
    await id("new-input").locator("textarea").fill("Do not lose this");
    await id("new-project-menu").click();
    await id("new-run-on-add").click();
    await expect(id("add-project-machine")).toHaveCount(0);
    await expect(id("add-project")).toContainText("Add atlas to another machine");
    await expect(id("add-project-clone-into")).toContainText("example/atlas");
    await expect(id("add-project-source")).toHaveCount(0);
    await expect(id("add-project-name")).toHaveCount(0);
    await id("add-checkout-source").click();
    await expect(id("add-project-folder")).toBeVisible();
    await id("add-checkout-source").click();
    await id("add-project-leaf").getByRole("textbox").fill("atlas-" + Date.now());
    await id("add-project-submit").click();
    await expect(id("add-project-error")).toBeVisible();
    expect(attempts).toEqual(["https://github.com/example/atlas.git"]);
    await id("add-project").getByTestId("dialog-close").click();
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    await expect(id("new-input")).toContainText("Do not lose this");
  } finally {
    await laptop.stop();
  }
});

test("a paired read-only machine is searchable but cannot take the draft", async ({ page }) => {
  const laptop = await startPeer();
  const target = await observePeer(laptop);
  const id = (name: string) => page.getByTestId(name);
  try {
    await laptop.run("environment", "name", "Work MacBook Pro");
    await page.goto("/");
    await pairInSettings(page, laptop.invitation("orchestration:read").href);
    await id("nav-new").click();
    await id("new-project-menu").click();
    await id("new-project-picker").getByRole("textbox").fill("MacBookPro");
    await expect(id("new-machine-" + target.environmentId)).toContainText("Read only");
    await page.keyboard.press("Escape");
    await expect(id("new-project-picker")).toBeHidden();
    await id("new-project-clear").click();
    await expect(id("new-project-menu")).toContainText("Choose workspace");
    await id("new-project-menu").click();
    await expect(id("new-add-project")).toBeVisible();
    await expect(id("new-run-on")).toHaveCount(0);
  } finally {
    target.close();
    await laptop.stop();
  }
});

test("a remote-only folder names its machine and offers no machine choice", async ({ page }) => {
  const laptop = await startPeer();
  const id = (name: string) => page.getByTestId(name);
  try {
    const folder = join(dirname(laptop.socket), "local-notes");
    mkdirSync(folder);
    await laptop.run("environment", "name", "Work MacBook Pro");
    await laptop.run("chat", "--agent", "fake", "--model", "profile", "--project", folder, "Local notes");
    await page.goto("/");
    await pairInSettings(page, laptop.invitation().href);
    await id("sidebar").getByRole("button", { name: "Local notes", exact: true }).click();
    await expect(id("thread-title")).toHaveAccessibleName("Local notes");
    await id("nav-new").click();
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    await expect(id("new-project-menu")).toContainText("local-notes");
    await id("new-project-menu").click();
    await expect(id("new-add-project")).toBeVisible();
    await expect(id("new-run-on")).toHaveCount(0);
  } finally {
    await laptop.stop();
  }
});

test("adding an existing checkout on a second machine carries the draft only to the same repository", async ({ page }) => {
  const laptop = await startPeer();
  const studio = await startPeer();
  const machine = await observePeer(studio);
  const id = (name: string) => page.getByTestId(name);
  try {
    const original = repository(laptop, "atlas", "atlas");
    const unrelated = repository(studio, "different", "different");
    const checkout = repository(studio, "studio-copy", "atlas");
    await laptop.run("environment", "name", "Work MacBook Pro");
    await studio.run("environment", "name", "Studio Mac mini");
    await laptop.run("chat", "--agent", "fake", "--model", "profile", "--project", original, "On laptop");
    await page.goto("/");
    await pairInSettings(page, laptop.invitation().href);
    await pairInSettings(page, studio.invitation().href);
    await id("sidebar").getByRole("button", { name: "On laptop", exact: true }).click();
    await expect(id("thread-title")).toHaveAccessibleName("On laptop");
    await id("nav-new").click();
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    await id("new-input").locator("textarea").fill("Draft for the studio");
    await id("new-project-menu").click();
    await id("new-run-on-add").click();
    await expect(id("add-project")).toBeVisible();
    await id("add-project-machine").click();
    await expect(id("add-project-machines")).not.toContainText("Work MacBook Pro");
    await id("add-project-machine-" + machine.environmentId).click();
    await expect(id("add-project-machines")).toBeHidden();
    await expect(id("add-project")).toContainText("Studio Mac mini");
    await chooseFolder(page, unrelated);
    await expect(id("add-project-error")).toContainText("different repository");
    expect((await machine.call("env.subscribe")).projects.some((project: { workspace_root: string }) => project.workspace_root.endsWith("/different"))).toBe(false);
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    await chooseFolder(page, checkout);
    await expect(id("add-project")).toBeHidden();
    await expect(id("new-project-menu").getByRole("img", { name: /Studio Mac mini$/ })).toHaveCount(1);
    await expect(id("new-project-menu")).toContainText("atlas");
    await expect(id("new-input")).toContainText("Draft for the studio");
    await expect(id("move-dialog")).toHaveCount(0);
    await page.reload();
    await expect(id("draft-chat")).toContainText("Draft for the studio");
    await id("draft-chat").click();
    await expect(id("new-project-menu").getByRole("img", { name: /Studio Mac mini$/ })).toHaveCount(1);
  } finally {
    machine.close();
    await Promise.all([laptop.stop(), studio.stop()]);
  }
});

test("a scratch draft asks before uploading to another host and a cancelled change keeps the attachment", async ({ page }) => {
  const laptop = await startPeer();
  const studio = await startPeer();
  const target = await observePeer(studio);
  const id = (name: string) => page.getByTestId(name);
  try {
    await laptop.run("environment", "name", "Work MacBook Pro");
    await studio.run("environment", "name", "Studio Mac mini");
    await newChatOn(page, laptop, "profile");
    await pairInSettings(page, studio.invitation().href);
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    const editor = id("new-input");
    await editor.click();
    await page.keyboard.insertText("Check the image");
    await paste(editor, "sketch.png");
    const file = id("new-composer-bar-attachments").getByRole("img", { name: "sketch.png" });
    await expect(file).toBeVisible();
    const change = async () => {
      await id("new-project-menu").click();
      await id("new-run-on-" + target.environmentId).click();
      await expect(id("confirm-dialog")).toContainText("Studio Mac mini");
    };
    await change();
    await id("confirm-cancel").click();
    await expect(id("confirm-dialog")).toBeHidden();
    await expect(id("new-project-menu").getByRole("img", { name: /Work MacBook Pro$/ })).toHaveCount(1);
    await expect(file).toBeVisible();
    await change();
    await id("confirm-accept").click();
    await expect(id("new-project-menu").getByRole("img", { name: /Studio Mac mini$/ })).toHaveCount(1);
    await expect(file).toBeVisible();
    await expect(editor).toContainText("Check the image");
    await chooseScenario(page, "profile");
    await id("new-send").click();
    await expect(id("conversation").getByTestId("sent-attachment")).toHaveAccessibleName("Open sketch.png");
    await expect(id("thread-env")).toHaveAccessibleName(/Studio Mac mini$/);
  } finally {
    target.close();
    await Promise.all([laptop.stop(), studio.stop()]);
  }
});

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
    await id("thread-menu-move").click();
    await id("thread-menu-handoff").click();
    await linkFromMove(page, target);
    await expect(id("move-submit")).toHaveText("Add workspace and move");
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
    await expect(id("move-dialog")).toContainText("Workspace setup did not finish");
    await expect(id("composer-input")).toHaveCount(1);
    const choose = async (folder: string) => {
      await id("move-submit").click();
      await chooseFolder(page, folder);
      await expect(add).toBeHidden();
    };
    await choose(other);
    await expect(id("move-dialog")).toContainText("Add this repository");
    await expect(id("composer-input")).toHaveCount(1);
    await choose(checkout);
    await expect(id("move-dialog")).toBeHidden();
    await expect(id("composer-input")).toBeVisible();
    await expect(id("composer-place").getByRole("img", { name: /Build machine$/ })).toHaveCount(1);
    await expect(id("conversation")).toContainText("Move the checkout");
    expect(readFileSync(join(other, "test.txt"), "utf8")).toBe("base");
    expect(readFileSync(join(checkout, "test.txt"), "utf8")).toBe("base");
    expect(readFileSync(join(local, "test.txt"), "utf8")).toBe("private edit");
  } finally {
    await Promise.all([source.stop(), target.stop()]);
  }
});

test("a project added from the draft joins that draft instead of starting another one", async ({ page }) => {
  const laptop = await startPeer();
  const id = (name: string) => page.getByTestId(name);
  try {
    await laptop.run("environment", "name", "Work MacBook Pro");
    const folder = repository(laptop, "compass", "compass");
    await newChatOn(page, laptop, "profile");
    await id("new-input").locator("textarea").fill("Written before the project existed");
    await id("new-project-menu").click();
    await id("new-add-project").click();
    await expect(id("add-project-machine")).toContainText("Work MacBook Pro");
    await chooseFolder(page, folder);
    await expect(id("add-project")).toBeHidden();
    await expect(id("new-project-menu")).toContainText("compass");
    await expect(id("new-input")).toContainText("Written before the project existed");
    await expect(id("draft-chat")).toHaveCount(0);
  } finally {
    await laptop.stop();
  }
});

test("the cloud sits on the folder when every checkout is remote and on the chats when only some are", async ({ page, baseURL }) => {
  const laptop = await startPeer();
  const id = (name: string) => page.getByTestId(name);
  const local = await startPeer();
  let project: string | undefined;
  try {
    await laptop.run("chat", "--agent", "fake", "--model", "profile", "--project", repository(laptop, "harbor", "harbor"), "Remote harbor chat");
    await page.goto("/");
    await pairInSettings(page, laptop.invitation().href);
    const folder = page.getByTestId(/^workspace-env-/);
    const chat = page.getByTestId(/^thread-env-/);
    await expect(folder).toHaveCount(1);
    await expect(chat).toHaveCount(0);
    const created = await call<{ project_id: string }>(baseURL!, "project.create", { name: "harbor", workspace_root: repository(local, "harbor", "harbor"), default_agent_id: "fake" });
    project = created.result?.project_id;
    await expect(chat).toHaveCount(1);
    await expect(folder).toHaveCount(0);
    await id("sidebar").getByRole("button", { name: "Remote harbor chat", exact: true }).click();
    await expect(id("composer-place")).toContainText("harbor");
  } finally {
    if (project) expect.soft((await call(baseURL!, "project.remove", { project_id: project })).ok).toBe(true);
    await Promise.all([laptop.stop(), local.stop()]);
  }
});
