import { expect, open, test } from "nsh/test";

const short = { width: 1000, height: 520 };
const tall = { width: 1000, height: 300 };

function top(app: Awaited<ReturnType<typeof open>>, selector: string): number {
  const layout = app.layout(selector);
  if (!layout) throw new Error(`${selector} is not on screen`);
  return layout.y;
}

test("expanding Worked for in a short thread keeps the line in place and opens the steps below it", async () => {
  const app = await open("./App.tsx", { ...short, storage: { scene: "final" } });
  await app.waitFor("id:worked", { timeout: 10000 });
  const before = top(app, "id:worked");
  await app.press("id:worked");
  await app.waitFor("id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K");
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
  expect(top(app, "id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K")).toBeGreaterThan(before);
  await app.press("id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K");
  await app.waitFor("text:Thought");
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
  await app.press("id:worked");
  await app.waitFor("id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K", { state: "gone" });
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
});

test("expanding Worked for while pinned to the bottom keeps the line in place", async () => {
  const app = await open("./App.tsx", { ...tall, storage: { scene: "final" } });
  await app.waitFor("id:worked", { timeout: 10000 });
  const before = top(app, "id:worked");
  await app.press("id:worked");
  await app.waitFor("id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K");
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
  expect(top(app, "id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K")).toBeGreaterThan(before);
  await app.press("id:worked");
  await app.waitFor("id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K", { state: "gone" });
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
});

test("the live replay keeps following new output while pinned to the bottom", async () => {
  const app = await open("./App.tsx", { ...tall, storage: { scene: "live" } });
  await app.waitFor("id:file-list", { timeout: 15000 });
  await app.wait(300);
  const list = app.layout("id:conversation");
  const files = app.layout("id:file-list");
  if (!list || !files) throw new Error("conversation or file list missing");
  expect(files.y + files.height).toBeLessThanOrEqual(list.y + list.height + 1);
  expect(files.y).toBeGreaterThan(list.y);
});

test("edge fades show only where content is scrolled beyond the edge", async () => {
  const app = await open("./App.tsx", { ...tall, storage: { scene: "final" } });
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.press("id:worked");
  await app.waitFor("id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K");
  await app.scroll("id:conversation", 4000);
  await app.waitUntil(() => app.viewStyle("id:fade-bottom")?.opacity === 0);
  expect(app.viewStyle("id:fade-top")?.opacity).toBe(1);
  await app.scroll("id:conversation", -4000);
  await app.waitUntil(() => app.viewStyle("id:fade-top")?.opacity === 0);
  expect(app.viewStyle("id:fade-bottom")?.opacity).toBe(1);
});
