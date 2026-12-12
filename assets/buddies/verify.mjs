import { chromium } from "playwright";
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
import fs from "node:fs";

const url = pathToFileURL("studio.html").href;
const browser = await chromium.launch();
const failures = [];
const names = ["cube", "star", "tri", "ball", "moon", "hex", "s", "one"];
const presets = [
  ["short", "短绒", 5.2],
  ["soft", "软绒", 8.5],
  ["fluffy", "蓬松", 12],
];
const page = await browser.newPage({ viewport: { width: 728, height: 1200 }, colorScheme: "light" });
page.on("pageerror", (e) => failures.push(e.message));
page.on("console", (m) => {
  if (m.type() === "error") failures.push(m.text());
});
page.on("request", (r) => {
  if (r.url().startsWith("http")) failures.push(r.url());
});
try {
  await page.goto(url);
  await page.locator(".lead").waitFor();
  assert.equal(await page.locator(".lead").getAttribute("aria-label"), "五角星");
  await page.getByTitle("深色背景").click();
  await page.locator("main.night").waitFor();
  await page.getByText("放大看").click();
  await page.locator(".duo.single").waitFor();
  const r = await page.locator(".lead").boundingBox();
  const pupilX = () => {
    const e = document.querySelector(".lead .iris");
    const m = new DOMMatrix(getComputedStyle(e).transform);
    return m.e / e.offsetWidth;
  };
  await page.mouse.move(r.x + r.width * 0.91, r.y + r.height * 0.5);
  await page.waitForFunction(() => {
    const e = document.querySelector(".lead .iris");
    return new DOMMatrix(getComputedStyle(e).transform).e > 0.18 * e.offsetWidth;
  });
  assert((await page.evaluate(pupilX)) > 0.12);
  await page.mouse.move(r.x + r.width * 0.1, r.y + r.height * 0.5);
  await page.waitForFunction(() => {
    const e = document.querySelector(".lead .iris");
    return new DOMMatrix(getComputedStyle(e).transform).e < -0.1 * e.offsetWidth;
  });
  await page.mouse.down();
  await page.waitForFunction(
    () =>
      new DOMMatrix(getComputedStyle(document.querySelector(".lead .optic:last-child")).transform).d < 0.65,
  );
  await page.mouse.up();
  await page.getByTitle("暂停动效").click();
  await page.waitForFunction(() => !document.querySelector(".lead .iris").style.transform);
  await page.getByTitle("播放动效").click();
  await page.waitForFunction(() => document.querySelector(".lead .iris").style.transform);
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.waitForFunction(() => !document.querySelector(".lead .iris").style.transform);
  await page.getByText("对比阴影").click();
  await page.locator(".duo.compare").waitFor();
  for (const [index, key] of names.entries()) {
    const actor = page.locator(".actor").nth(index);
    await actor.click();
    assert.equal(await actor.getAttribute("aria-pressed"), "true", key);
    assert.equal(
      await actor.getAttribute("aria-label"),
      await page.locator(".lead").getAttribute("aria-label"),
    );
    const delta = await page.evaluate(() => {
      const pixels = (selector) => {
        const c = document.querySelector(selector + " canvas");
        return c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
      };
      const a = pixels(".reference"),
        b = pixels(".lead");
      let lit = 0,
        changedAlpha = 0,
        untouched = 0;
      for (let i = 0; i < a.length; i += 4) {
        if (a[i + 3] !== b[i + 3]) changedAlpha++;
        if (a[i + 3] < 254) continue;
        const gain = b[i] + b[i + 1] + b[i + 2] - a[i] - a[i + 1] - a[i + 2];
        if (gain > 15) lit++;
        if (gain === 0) untouched++;
      }
      return { lit, changedAlpha, untouched };
    });
    assert.equal(delta.changedAlpha, 0, key);
    assert(delta.lit > 1000 && delta.untouched > 1000, key + JSON.stringify(delta));
    const optics = page.locator(".lead .optic");
    assert.equal(await optics.count(), ["cube", "one"].includes(key) ? 1 : 2);
    const dims = await optics.evaluateAll((nodes) =>
      nodes.map((node) => {
        const d = node.getBoundingClientRect();
        const w = node.querySelector(".white");
        const iris = node.querySelector(".iris");
        const p = iris.getBoundingClientRect();
        return {
          white: w.getBoundingClientRect().width / d.width,
          ratio: p.width / d.width,
          glint: getComputedStyle(iris, ":before").backgroundImage,
          travel:
            Math.hypot(p.x + p.width / 2 - d.x - d.width / 2, p.y + p.height / 2 - d.y - d.height / 2) /
            d.width,
        };
      }),
    );
    for (const d of dims) {
      assert(
        Math.abs(d.white - 1) < 0.002 &&
          Math.abs(d.ratio - 0.55) < 0.002 &&
          d.glint.includes("gradient") &&
          d.travel < 0.18,
        key,
      );
    }
    assert.equal(
      await page.evaluate(() => {
        const list = [...document.querySelectorAll("[id]")].map((el) => el.id);
        return new Set(list).size === list.length;
      }),
      true,
    );
  }
  await page.keyboard.press("ArrowRight");
  assert.equal(await page.locator(".lead").getAttribute("aria-label"), "方块");
  await page.getByTitle("上一个").click();
  assert.equal(await page.locator(".lead").getAttribute("aria-label"), "1");
  const sums = [];
  for (const [, label] of presets) {
    await page.getByText(label, { exact: true }).click();
    await page.locator(".settings button[aria-pressed=true]", { hasText: label }).waitFor();
    sums.push(
      await page.locator(".lead canvas").evaluate((c) => {
        const rgba = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
        let sum = 0;
        for (let i = 3; i < rgba.length; i += 4) sum += rgba[i];
        return sum;
      }),
    );
  }
  assert(sums[0] < sums[1] && sums[1] < sums[2]);
  for (const width of [320, 375, 510, 511, 728, 1040]) {
    await page.setViewportSize({ width, height: 1200 });
    assert(
      await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
      "Overflow " + width,
    );
  }
  console.log(
    "Passed: switching, eye count, IDs, shadow lift, unchanged fur alpha, coat lengths, dark theme, pointer, wink, pause, reduced motion, keyboard and layout.",
  );
  if (process.argv.includes("--export")) {
    await page.setViewportSize({ width: 1024, height: 1024 });
    for (const [folder, , pile] of presets) {
      fs.mkdirSync("png/" + folder, { recursive: true });
      for (const name of names) {
        await page.goto(url + "?png=" + name + "&length=" + pile);
        await page.locator("canvas").waitFor();
        const sides = await page.locator("canvas").evaluate((canvas) => {
          const w = canvas.width,
            c = canvas.getContext("2d");
          const d = c.getImageData(0, 0, w, w).data;
          const alpha = (x, y) => d[4 * (w * y + x) + 3];
          let peak = 0,
            solid = 0;
          for (let i = 0; i < w; i++)
            peak = Math.max(peak, alpha(i, 0), alpha(0, i), alpha(i, w - 1), alpha(w - 1, i));
          for (let i = 3; i < d.length; i += 4) if (d[i] > 225) solid++;
          return { peak, ratio: solid / (w * w) };
        });
        assert(sides.ratio > 0.16 && sides.peak < 16, folder + " " + name + ": " + JSON.stringify(sides));
        const image = await page.screenshot({
          path: "png/" + folder + "/" + name + ".png",
          omitBackground: true,
        });
        assert.equal(image.readUInt32BE(16), 1024);
        assert.equal(image.readUInt32BE(20), 1024);
        assert.equal(image[25], 6);
      }
      console.log("Exported 8 transparent PNGs, clean edges: " + folder);
    }
    await page.setViewportSize({ width: 2400, height: 1220 });
    await page.goto(url + "?png=all");
    await page.locator(".all canvas").last().waitFor();
    await page.locator(".all").screenshot({ path: "contact.png" });
  }
  assert.deepEqual(failures, []);
} finally {
  await browser.close();
}
