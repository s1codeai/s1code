import { mkdirSync, readdirSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, test } from "@playwright/test";
import { openSeededThread } from "./checkout";
import { startPeer } from "./daemon";
import { connectedTo, pairInSettings } from "./pairing";
import { chooseScenario } from "./scenarios";

test("pairing through the dialog adds a remote environment that restores after reload and disconnects when revoked", async ({ page }) => {
  const peer = await startPeer();
  const command = peer.command;
  try {
    const invitation = peer.invitation();

    const landing = await page.context().newPage();
    await landing.goto(invitation.href);
    const openApp = landing.getByRole("link", {name: "Open s1code"});
    expect(new URL(await openApp.getAttribute("href") ?? "").searchParams.get("pairingUrl")).toBe(invitation.href);
    expect(new URL(landing.url()).hash).toBe("");
    const browser = landing.getByRole("link", {name: "Continue in browser"});
    await browser.click();
    expect(new URL(landing.url()).origin).toBe(invitation.origin);
    expect(new URL(landing.url()).hash).toBe(invitation.hash);
    await landing.close();
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "New chat", exact: true }).click();
    await page.getByTestId("new-project-menu").click();
    await page.getByTestId("new-add-environment").click();
    const dialog = page.getByTestId("pair-dialog");
    const link = dialog.getByTestId("pair-link").locator("input");
    await expect(link).toBeFocused();
    await link.fill("not a link");
    await expect(dialog.getByTestId("pair-continue")).toBeDisabled();
    await dialog.getByTestId("pair-code").locator("input").fill("ABCD2345EFGH");
    await dialog.getByTestId("pair-continue").click();
    await expect(dialog.getByTestId("pair-error")).toHaveText("That is not a valid pairing link");

    const passcode = dialog.getByTestId("pair-code").locator("input");
    await link.fill(invitation.origin);
    await expect(passcode).toHaveValue("");
    await expect(passcode).toHaveAttribute("type", "password");
    await expect(dialog.getByTestId("pair-continue")).toBeDisabled();
    await link.fill(`s1code://pair?pairingUrl=${encodeURIComponent(invitation.href)}`);
    await expect(link).toHaveAttribute("type", "password");
    await expect(passcode).toHaveCount(0);
    await expect(dialog.getByTestId("pair-continue")).toBeEnabled();
    await link.fill(invitation.href);
    await expect(link).toHaveAttribute("type", "password");
    await expect(passcode).toHaveCount(0);
    await dialog.getByTestId("pair-continue").click();
    await expect(dialog.getByTestId("pair-preview")).toContainText(invitation.origin);
    await dialog.getByTestId("pair-device-name").locator("input").fill("Browser fixture");
    const observer = await page.context().newPage();
    await observer.goto("/");
    await expect(observer.getByTestId("sidebar")).toBeVisible();
    const registered = connectedTo(observer, invitation.host);
    await dialog.getByTestId("pair-connect").click();
    await registered;
    await observer.close();
    await expect(dialog).toBeHidden();

    await page.getByTestId("new-project-menu").click();
    const remoteItem = page.getByTestId(/^new-(machine|add-project)-(?!local$)/);
    await expect(remoteItem).toHaveCount(1);
    await page.keyboard.press("Escape");

    await page.evaluate(async () => {
      const open = indexedDB.open("s1code:remote", 1);
      const db = await new Promise<IDBDatabase>((resolve, reject) => {
        open.onsuccess = () => resolve(open.result);
        open.onerror = () => reject(open.error);
      });
      const tx = db.transaction(["environments", "keys"], "readwrite");
      const done = new Promise<void>((resolve, reject) => {
        tx.oncomplete = () => resolve();
        tx.onabort = () => reject(tx.error ?? new Error("Missing browser proof key or bound session"));
      });
      const key = tx.objectStore("keys").get("direct");
      key.onsuccess = () => {
        if (key.result?.privateKey?.extractable !== false) tx.abort();
      };
      const cursor = tx.objectStore("environments").openCursor();
      cursor.onsuccess = () => {
        const row = cursor.result?.value;
        const saved = row && JSON.parse(row.value);
        if (!saved?.proof_expires_at) {
          tx.abort();
          return;
        }
        saved.proof_expires_at = 1;
        cursor.result!.update({ ...row, value: JSON.stringify(saved) });
      };
      await done;
      db.close();
    });
    const restored = connectedTo(page, invitation.host);
    await page.reload();
    const remote = await restored;
    expect(new URL(remote.url()).searchParams.has("dpop")).toBe(true);
    const device = command("devices", "list").split("\n").find(line => line.includes("Browser fixture"));
    expect(device).toContain("\tpaired\t");
    const closed = remote.waitForEvent("close");
    command("devices", "revoke", device!.split("\t")[0]);
    await closed;
  } finally {
    await peer.stop();
  }
});

test("a page served over plain HTTP connects without the calls browsers keep for secure pages", async ({ page }) => {
  await page.addInitScript(() => {
    for (const reserved of ["randomUUID", "subtle"]) Object.defineProperty(Crypto.prototype, reserved, { value: undefined });
  });
  await openSeededThread(page);
  await expect(page.getByTestId("composer-input")).toBeVisible();
});

test("an incoming pairing link opens and clears the URL before the host descriptor arrives", async ({ page }) => {
  const started = Promise.withResolvers<() => Promise<void>>();
  await page.route("**/.well-known/s1/environment", route => {
    started.resolve(() => route.fulfill({ status: 503 }));
  });
  await page.goto("/#token=ABCD2345EFGH");
  const fail = await started.promise;
  const dialog = page.getByTestId("pair-dialog");
  await expect(dialog).toBeVisible();
  expect(new URL(page.url()).hash).toBe("");
  await expect(dialog.getByTestId("pair-connect")).toBeDisabled();
  await expect(dialog.getByTestId("pair-checking")).toContainText("Checking the machine");
  await expect(dialog.getByTestId("pair-cancel")).toBeEnabled();
  await expect(dialog.getByTestId("pair-device-name").locator("input")).toBeEditable();
  await dialog.getByTestId("pair-cancel").click();
  await expect(dialog).toBeHidden();
  await fail();
  await page.getByTestId("nav-settings").click();
  await expect(page.getByTestId("settings-nav-general")).toBeVisible();
  await expect(dialog).toBeHidden();
});

test("a paired machine opens a linked worktree in its data directory and explains a preview it may not send", async ({ page }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    const home = dirname(peer.socket);
    const other = join(home, "worktrees/other");
    mkdirSync(other, { recursive: true });
    writeFileSync(join(other, "report.txt"), "Made by another chat");
    await page.goto("/");
    await pairInSettings(page, peer.invitation("orchestration:read", "orchestration:operate", "filesystem:read").href);
    await id("nav-new").click();
    await id("new-project-menu").click();
    await page.getByTestId(/^new-machine-(?!local$)/).click();
    await chooseScenario(page, "attach");
    await id("new-input").locator("textarea").fill("Write a report");
    await id("new-send").click();
    await expect(id("conversation")).toContainText("Received attachments");
    const [folder] = readdirSync(join(home, "scratch"));
    symlinkSync(other, join(home, "scratch", folder, "other"));
    writeFileSync(join(home, "scratch", folder, "shot.png"), "pixels");
    await page.keyboard.press("ControlOrMeta+Shift+f");
    await id("file-dir-other").click();
    await id("file-tree-other/report.txt").click();
    await expect(id("file-text")).toContainText("Made by another chat");
    await id("files-back").click();
    await id("file-tree-shot.png").click();
    await expect(id("asset-unavailable")).toHaveText("This device is not allowed to do that");
    await expect(page.getByRole("button", { name: "Retry", exact: true })).toHaveCount(0);
  } finally {
    await peer.stop();
  }
});
