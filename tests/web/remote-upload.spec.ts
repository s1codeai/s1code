import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";
import { startPeer, type Peer } from "./daemon";
import { newChatOn } from "./pairing";

const request = "Look at this picture";
const digest = (bytes: Uint8Array) => createHash("sha256").update(bytes).digest("hex");

async function pasteNoise(editor: Locator, name: string) {
  const bytes = await editor.locator("textarea").evaluate(async (input, file) => {
    const canvas = new OffscreenCanvas(1024, 768);
    const noise = new ImageData(canvas.width, canvas.height);
    for (let at = 0; at < noise.data.length; at += 65536) crypto.getRandomValues(noise.data.subarray(at, at + 65536));
    canvas.getContext("2d")!.putImageData(noise, 0, 0);
    const blob = await canvas.convertToBlob();
    const data = new DataTransfer();
    data.items.add(new File([blob], file, { type: "image/png" }));
    input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
    return [...new Uint8Array(await blob.arrayBuffer())];
  }, name);
  return Uint8Array.from(bytes);
}

function storedOn(peer: Peer) {
  const files = join(dirname(peer.socket), "attachments");
  return readdirSync(files, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => digest(readFileSync(join(entry.parentPath, entry.name))));
}

async function expectReceived(page: Page, peer: Peer, name: string, image: Uint8Array) {
  const chat = page.getByTestId("conversation");
  await expect(chat).toContainText(`${name} (image/png, ${image.length} bytes)`);
  await expect(chat.getByTestId(/^bubble-text-/)).toContainText(request);
  await expect(chat.getByRole("img", { name }).filter({ visible: true })).toHaveCount(1);
  expect(storedOn(peer)).toContain(digest(image));
}

test("an image for a paired host travels in its own requests and arrives whole", async ({ page }) => {
  const peer = await startPeer();
  try {
    const origin = await newChatOn(page, peer, "attach");
    const upload = `${origin}/api/attachments/upload`;
    const pieces: { url: string; offset: number; size: number }[] = [];
    page.on("request", (sent) => {
      if (sent.method() !== "POST" || !sent.url().startsWith(`${origin}/api/`)) return;
      pieces.push({ url: sent.url(), offset: Number(sent.headers()["x-s1-upload-offset"]), size: sent.postDataBuffer()?.length ?? 0 });
    });
    const editor = page.getByTestId("new-input");
    await editor.click();
    const image = await pasteNoise(editor, "noise.png");
    await page.keyboard.insertText(request);
    await page.getByTestId("new-send").click();
    await expectReceived(page, peer, "noise.png", image);
    const tile = page.getByTestId("conversation").getByRole("button", { name: "Preview noise.png" });
    const photo = tile.locator("img").last();
    await expect(photo).toHaveAttribute("src", /\/s1-dev\/assets\//);
    const width = await photo.evaluate(async (node: HTMLImageElement) => {
      await node.decode();
      return node.naturalWidth;
    });
    expect(width).toBe(1024);
    await tile.click();
    const downloading = page.waitForEvent("download");
    await page.getByTestId("result-download").click();
    const downloaded = await downloading;
    expect(downloaded.suggestedFilename()).toBe("noise.png");
    expect(digest(readFileSync(await downloaded.path()))).toBe(digest(image));
    expect(new Set(pieces.map(({ url }) => url))).toEqual(new Set([upload]));
    expect(pieces.length).toBeGreaterThan(1);
    expect(Math.max(...pieces.map(({ offset, size }) => offset + size))).toBe(image.length);
  } finally {
    await peer.stop();
  }
});

test("an image on its way to a paired host shows progress and outlives a broken request", async ({ page }) => {
  const peer = await startPeer();
  try {
    const upload = `${await newChatOn(page, peer, "attach")}/api/attachments/upload`;
    const gate = Promise.withResolvers<void>();
    let broken = false;
    await page.route(upload, async (route) => {
      const offset = Number(route.request().headers()["x-s1-upload-offset"]);
      if (offset > 0 && !broken) {
        broken = true;
        return route.abort("connectionreset");
      }
      if (offset > 400_000) await gate.promise;
      await route.continue();
    });
    const editor = page.getByTestId("new-input");
    await editor.click();
    const image = await pasteNoise(editor, "slow.png");
    await expect(page.getByTestId("new-composer-bar-attachments").getByText(/^[1-9]\d?%$/)).toBeVisible();
    await page.keyboard.insertText(request);
    await page.getByTestId("new-send").click();
    const delivery = page.getByTestId("conversation").getByTestId(/^delivery-/);
    await expect(delivery).toContainText(/Uploading [1-9]\d?%/);
    gate.resolve();
    await expectReceived(page, peer, "slow.png", image);
    await expect(delivery).toHaveCount(0);
    expect(broken).toBe(true);
  } finally {
    await peer.stop();
  }
});

test("a large video reports its progress beside its name and reaches a paired host whole", async ({ page }) => {
  const peer = await startPeer();
  try {
    const upload = `${await newChatOn(page, peer, "attach")}/api/attachments/upload`;
    const gate = Promise.withResolvers<void>();
    await page.route(upload, async (route) => {
      if (Number(route.request().headers()["x-s1-upload-offset"]) > 4_000_000) await gate.promise;
      await route.continue();
    });
    const size = 12 * 1024 * 1024;
    const editor = page.getByTestId("new-input");
    await editor.click();
    await page.keyboard.insertText("Summarize ");
    await editor.locator("textarea").evaluate((input, length) => {
      const data = new DataTransfer();
      data.items.add(new File([new Uint8Array(length).fill(7)], "demo.mov", { type: "video/quicktime" }));
      input.dispatchEvent(new ClipboardEvent("paste", { bubbles: true, clipboardData: data }));
    }, size);
    const chip = editor.getByTestId(/^inline-attachment-[^-]+-[^-]+-[^-]+$/);
    await expect(chip).toContainText("demo.mov");
    await expect(chip.getByText(/^[1-9]\d?%$/)).toBeVisible();
    await expect(page.getByTestId("new-composer-bar-attachments").getByText(/^[1-9]\d?%$/)).toBeVisible();
    gate.resolve();
    await expect(chip.getByText(/%$/)).toHaveCount(0);
    await page.getByTestId("new-send").click();
    const chat = page.getByTestId("conversation");
    await expect(chat).toContainText(`demo.mov (video/quicktime, ${size} bytes)`);
    expect(storedOn(peer)).toContain(digest(new Uint8Array(size).fill(7)));
  } finally {
    await peer.stop();
  }
});
