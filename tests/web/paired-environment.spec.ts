import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";

test("pairing through the dialog adds a remote environment that restores after reload and disconnects when revoked", async ({ page }) => {
  const home = mkdtempSync("/tmp/s1-paired-");
  const socket = join(home, "d.sock");
  const binary = resolve("../../target/debug/s1-daemon");
  const env = { ...process.env, S1_HOME: home, S1_SOCKET: socket, S1_FAKE_AGENT: "1", S1_LOG: "info", S1_REMOTE_BIND: "127.0.0.1:0" };
  mkdirSync(join(home, "web"));
  writeFileSync(join(home, "web/index.html"), "<!doctype html><title>s1code fixture</title>");
  const peer = spawn(binary, ["--socket", socket, "serve"], { env, stdio: ["ignore", "pipe", "pipe"] });
  const exited = once(peer, "exit");
  const command = (...args: string[]) => execFileSync(binary, ["--socket", socket, ...args], { env, encoding: "utf8" });

  try {
    await new Promise<void>((ready, fail) => {
      let startup = "";
      const receive = (chunk: Buffer) => {
        startup = (startup + chunk.toString()).slice(-4096);
        if (startup.includes("remote origin listening")) ready();
      };
      peer.stdout.on("data", receive);
      peer.stderr.on("data", receive);
      peer.once("error", fail);
      peer.once("exit", () => fail(new Error("Fixture daemon stopped before listening")));
    });
    const line = command("pair").split("\n").find(line => line.startsWith("Pairing URL: "));
    expect(line).toBeDefined();
    const invitation = new URL(line!.slice("Pairing URL: ".length));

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
    await page.getByTestId("sidebar").getByRole("button", { name: "New Chat", exact: true }).click();
    await page.getByTestId("new-project-menu").click();
    await page.getByTestId("new-add-environment").click();
    const dialog = page.getByTestId("pair-dialog");
    const link = dialog.getByTestId("pair-link").locator("input");
    await expect(link).toBeFocused();
    await link.fill("not a link");
    await dialog.getByTestId("pair-continue").click();
    await expect(dialog.getByTestId("pair-error")).toHaveText("That is not a valid pairing link");

    await link.fill(invitation.href);
    await dialog.getByTestId("pair-continue").click();
    await expect(dialog.getByTestId("pair-preview")).toContainText(invitation.origin);
    await dialog.getByTestId("pair-device-name").locator("input").fill("Browser fixture");
    const observer = await page.context().newPage();
    await observer.goto("/");
    await expect(observer.getByTestId("sidebar")).toBeVisible();
    const registered = observer.waitForEvent("websocket", ws => new URL(ws.url()).host === invitation.host)
      .then(ws => ws.waitForEvent("framereceived", frame => frame.payload.toString().includes('"projects"')));
    await dialog.getByTestId("pair-connect").click();
    await registered;
    await observer.close();
    await expect(dialog).toBeHidden();
    await expect(page.getByText(/^Connected to /)).toBeVisible();

    await page.getByTestId("new-project-menu").click();
    const remoteItem = page.getByTestId(/^new-env-(?!local$)/);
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
    const synchronized = page.waitForEvent("websocket", ws => new URL(ws.url()).host === invitation.host)
      .then(async ws => {
        await ws.waitForEvent("framereceived", frame => frame.payload.toString().includes('"projects"'));
        return ws;
      });
    await page.reload();
    const remote = await synchronized;
    expect(new URL(remote.url()).searchParams.has("dpop")).toBe(true);
    const device = command("devices", "list").split("\n").find(line => line.includes("Browser fixture"));
    expect(device).toContain("\tpaired\t");
    const closed = remote.waitForEvent("close");
    command("devices", "revoke", device!.split("\t")[0]);
    await closed;
  } finally {
    peer.kill("SIGTERM");
    await exited;
    rmSync(home, { recursive: true, force: true });
  }
});
