import { mkdirSync, readdirSync, symlinkSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, test } from "@playwright/test";
import { openSeededThread } from "./checkout";
import { startPeer } from "./daemon";
import {
  closeAddMachine, connectedTo, deviceName, openLinkWay, pairFromMachines, pairInSettings,
  openMachines,
  startOnPairedMachine,
} from "./pairing";
import { chooseScenario } from "./scenarios";

const remoteNode = /^env-map-node-[0-9a-f]{8}-/;

test("pairing through the dialog adds a remote environment that restores after reload and disconnects when revoked", async ({ page }) => {
  const peer = await startPeer();
  const command = peer.command;
  try {
    const invitation = peer.invitation();

    const landing = await page.context().newPage();
    await landing.goto(invitation.href);
    const openApp = landing.getByRole("link", {name: "Open s1code"});
    await expect.poll(async () => new URL(await openApp.getAttribute("href") ?? "").searchParams.get("pairingUrl")).toBe(invitation.href);
    expect(new URL(landing.url()).hash).toBe("");
    const browser = landing.getByRole("link", {name: "Continue in browser"});
    await browser.click();
    expect(new URL(landing.url()).origin).toBe(invitation.origin);
    expect(new URL(landing.url()).hash).toBe(invitation.hash);
    await landing.close();
    await page.goto("/");
    await openMachines(page);
    await page.getByTestId("machines-add").click();
    const dialog = page.getByTestId("add-machine");
    const link = await openLinkWay(page);
    const submit = dialog.getByTestId("add-machine-submit");
    const passcode = dialog.getByTestId("add-machine-code").locator("input");
    await expect(link).toBeFocused();
    await link.fill("not a link");
    await expect(submit).toBeDisabled();
    await passcode.fill("ABCD2345EFGH");
    await submit.click();
    await expect(dialog.getByTestId("add-machine-error")).toHaveText("That is not a valid pairing link");

    await link.fill(invitation.origin);
    await expect(passcode).toHaveValue("");
    await expect(submit).toBeDisabled();
    await link.fill(`s1code://pair?pairingUrl=${encodeURIComponent(invitation.href)}`);
    await expect(link).toHaveAttribute("type", "password");
    await expect(passcode).toHaveCount(0);
    await expect(submit).toBeEnabled();
    await link.fill(invitation.href);
    await expect(link).toHaveAttribute("type", "password");
    await expect(passcode).toHaveCount(0);
    const observer = await page.context().newPage();
    await observer.goto("/");
    await expect(observer.getByTestId("sidebar")).toBeVisible();
    const registered = connectedTo(observer, invitation.host);
    await submit.click();
    await registered;
    await observer.close();
    await expect(dialog.getByTestId("add-machine-ready")).toBeVisible();
    await closeAddMachine(page);

    await page.getByTestId("settings-back").click();
    await page.getByTestId("nav-new").click();
    await page.getByTestId("new-project-menu").hover();
    await page.getByTestId("new-project-clear").click();
    await page.getByTestId("new-project-menu").click();
    const remoteItem = page.getByTestId(/^new-run-on-(?!local$)/);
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
    const device = command("devices", "list").split("\n").find(line => line.includes(deviceName));
    expect(device).toContain("\tpaired\t");
    const closed = remote.waitForEvent("close");
    command("devices", "revoke", device!.split("\t")[0]);
    await closed;
  } finally {
    await peer.stop();
  }
});

test("cancelling while a machine is being added leaves nothing behind and the same machine can be added later", async ({ page }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    const { host, href } = peer.invitation();
    const reached = Promise.withResolvers<void>();
    let hold = true;
    await page.routeWebSocket((url) => url.host === host, (route) => {
      if (!hold) return void route.connectToServer();
      reached.resolve();
    });
    await page.goto("/");
    await openMachines(page);
    await expect(id("env-remote-local")).toBeVisible();
    await id("machines-add").click();
    await (await openLinkWay(page)).fill(href);
    await id("add-machine-submit").click();
    await reached.promise;
    await expect(id("add-machine-review")).toBeVisible();
    await expect(id("add-machine-submit")).toHaveAttribute("aria-busy", "true");
    await page.mouse.click(6, 6);
    await id("add-machine-dismiss").click();
    await expect(id("add-machine-link-form")).toBeVisible();
    await expect(id("add-machine-error")).toHaveCount(0);
    await closeAddMachine(page);
    await expect(id("env-map")).toHaveCount(0);
    await page.reload();
    await openMachines(page);
    await expect(id("env-remote-local")).toBeVisible();
    await expect(id("env-map")).toHaveCount(0);

    hold = false;
    await pairFromMachines(page, peer.invitation().href);
    await expect(page.getByTestId(remoteNode)).toHaveCount(1);
  } finally {
    await peer.stop();
  }
});

test("a link nobody answers says what to check, and a local-only link points to another way", async ({ page }) => {
  const peer = await startPeer();
  const { href } = peer.invitation();
  await peer.stop();
  const id = (key: string) => page.getByTestId(key);
  await page.route("http://192.168.1.20:4100/**", (route) => route.abort("connectionrefused"));
  await page.goto("/");
  await openMachines(page);
  await id("machines-add").click();
  const link = await openLinkWay(page);
  await link.fill(href);
  await id("add-machine-submit").click();
  await expect(id("add-machine-error")).toHaveText("This link only works on that machine itself. Choose another way above.");
  const [text, button] = await Promise.all(["add-machine-error", "add-machine-submit"].map(async (key) => (await id(key).boundingBox())!));
  expect(text.x + text.width).toBeLessThanOrEqual(button.x + button.width + 0.5);
  await link.fill("http://192.168.1.20:4100/pair#token=ABCD2345EFGH");
  await expect(id("add-machine-error")).toHaveCount(0);
  await id("add-machine-submit").click();
  await expect(id("add-machine-error")).toHaveText("No answer. Check that the machine is on, and that both are on the same network or Tailscale.");
});

test("a machine that was reached but did not answer can be tried again without a new link", async ({ page }) => {
  const peer = await startPeer();
  const id = (key: string) => page.getByTestId(key);
  try {
    const { host, href } = peer.invitation();
    let away = true;
    await page.routeWebSocket((url) => url.host === host, (route) => {
      if (away) void route.close({ code: 1011 });
      else route.connectToServer();
    });
    await page.goto("/");
    await openMachines(page);
    await id("machines-add").click();
    await (await openLinkWay(page)).fill(href);
    await id("add-machine-submit").click();
    await expect(id("add-machine-error")).toBeVisible({ timeout: 30_000 });
    await expect(id("add-machine-review")).toBeVisible();
    await expect(id("add-machine-submit")).toBeEnabled();
    away = false;
    await id("add-machine-submit").click();
    await expect(id("add-machine-ready")).toBeVisible();
    await closeAddMachine(page);
    await expect(page.getByTestId(remoteNode)).toHaveCount(1);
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
  const dialog = page.getByTestId("add-machine");
  await expect(dialog).toBeVisible();
  expect(new URL(page.url()).hash).toBe("");
  await expect(dialog.getByTestId("add-machine-submit")).toBeDisabled();
  await expect(dialog.getByTestId("add-machine-submit")).toHaveAttribute("aria-busy", "true");
  await page.mouse.click(6, 6);
  await closeAddMachine(page);
  await fail();
  await page.getByTestId("nav-settings").click();
  await expect(page.getByTestId("settings-nav-general")).toBeVisible();
  await expect(dialog).toHaveCount(0);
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
    await startOnPairedMachine(page);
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
    await id("file-tree-shot.png").filter({ visible: true }).click();
    await expect(id("asset-unavailable")).toHaveText("This device is not allowed to do that");
    await expect(page.getByRole("button", { name: "Retry", exact: true })).toHaveCount(0);
  } finally {
    await peer.stop();
  }
});
