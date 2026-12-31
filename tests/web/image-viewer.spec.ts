import { expect, type Page } from "@playwright/test";
import { scenarioTest as test, sendImages } from "./scenarios";

const large = 9 * 1024 * 1024;
const pixel = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");

function recordPictures(page: Page, target: string) {
  return page.evaluate((name) => new Promise<string[][]>((done, fail) => {
    const frames: string[][] = [];
    const deadline = performance.now() + 5000;
    const visible = (image: HTMLImageElement) => {
      if (!image.complete || !image.naturalWidth) return false;
      for (let at: Element | null = image; at; at = at.parentElement) if (getComputedStyle(at).opacity === "0") return false;
      return true;
    };
    const step = () => {
      const pictures = [...document.querySelectorAll<HTMLImageElement>('[data-testid="result-subject"] img')].filter(visible).map((image) => {
        const box = image.getBoundingClientRect();
        const scale = Math.min(box.width / image.naturalWidth, box.height / image.naturalHeight);
        return `${image.closest("[aria-label]")?.getAttribute("aria-label")} ${Math.round(image.naturalWidth * scale)}x${Math.round(image.naturalHeight * scale)}`;
      });
      frames.push(pictures);
      const last = frames.slice(-3);
      if (last.length === 3 && last.every((shown) => shown.length === 1 && shown[0].startsWith(name))) return done(frames);
      if (performance.now() > deadline) return fail(new Error(`${name} never settled: ${JSON.stringify(last)}`));
      requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  }), target);
}

test("paging keeps a picture on screen and shows each one at its final size at once", async ({ page, startChat }) => {
  await startChat("attach", "Page through pictures of different shapes");
  const first = await sendImages(page, { "wide.png": [1600, 700], "tall.png": [700, 1600], "square.png": [1200, 1200] });
  const opening = recordPictures(page, "wide.png");
  await first.click();
  const sizes = new Map<string, Set<string>>();
  const note = (frames: string[][]) => {
    for (const [name, size] of frames.flat().map((shown) => shown.split(" "))) sizes.set(name, (sizes.get(name) ?? new Set()).add(size));
  };
  note(await opening);
  for (const [key, name] of [["ArrowRight", "tall.png"], ["ArrowRight", "square.png"], ["ArrowLeft", "tall.png"], ["ArrowLeft", "wide.png"]]) {
    const turning = recordPictures(page, name);
    await page.keyboard.press(key);
    const frames = await turning;
    expect(frames.filter((shown) => shown.length !== 1), `pictures on screen while turning to ${name}`).toEqual([]);
    note(frames);
  }
  expect([...sizes].map(([name, seen]) => [name, seen.size])).toEqual([["wide.png", 1], ["tall.png", 1], ["square.png", 1]]);
});

test("paging through images too large to cache does not read them again", async ({ page, startChat }) => {
  const reads: string[] = [];
  const picture = Buffer.concat([pixel, Buffer.alloc(large)]).toString("base64");
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((message) => {
      const { id, op } = JSON.parse(String(message));
      if (!op?.endsWith(".image.read")) return server.send(message);
      reads.push(op);
      route.send(JSON.stringify({ id, ok: true, result: { mime_type: "image/png", data_base64: picture } }));
    });
  });
  await startChat("tools-rich", "Page through large images");
  await expect(page.getByTestId("worked")).toBeVisible();
  const thumbnail = page.getByTestId("viewed-image-thumbnail").filter({ visible: true });
  await thumbnail.click();
  const count = page.getByTestId("result-page");
  await expect(count).toHaveText("1 / 4");
  await expect(page.getByTestId("result-pages").locator("img")).toHaveCount(4);
  const read = reads.length;
  for (const [key, text] of [["ArrowRight", "2 / 4"], ["ArrowRight", "3 / 4"], ["ArrowLeft", "2 / 4"]]) {
    const turning = recordPictures(page, "");
    await page.keyboard.press(key);
    await expect(count).toHaveText(text);
    expect((await turning).filter((shown) => shown.length !== 1)).toEqual([]);
  }
  expect(reads.length).toBe(read);
});
