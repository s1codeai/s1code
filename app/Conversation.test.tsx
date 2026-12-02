import { expect, open, test } from "nsh/test";

const short = { width: 1000, height: 520 };
const tall = { width: 1000, height: 300 };

function top(app: Awaited<ReturnType<typeof open>>, selector: string): number {
  const layout = app.layout(selector);
  if (!layout) throw new Error(`${selector} is not on screen`);
  return layout.y;
}

test("expanding Worked for in a short thread keeps the line in place and opens the steps below it", async () => {
  const app = await open("./App.tsx", { ...short, storage: {} });
  await app.waitFor("id:worked", { timeout: 10000 });
  const before = top(app, "id:worked");
  await app.press("id:worked");
  await app.waitFor("text:Thought");
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
  expect(top(app, "text:Thought")).toBeGreaterThan(before);
  await app.press("text:Thought");
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
  await app.press("id:worked");
  await app.waitFor("text:Thought", { state: "gone" });
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
});

test("expanding a visible Worked for while pinned to the bottom keeps the line in place", async () => {
  const app = await open("./App.tsx", { width: 1000, height: 400, storage: {} });
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.waitUntil(() => app.viewStyle("id:fade-top")?.opacity === 1 && app.viewStyle("id:fade-bottom")?.opacity === 0);
  const list = app.layout("id:conversation");
  const worked = app.layout("id:worked");
  if (!list || !worked) throw new Error("conversation or disclosure missing");
  const before = worked.y;
  expect(before).toBeGreaterThanOrEqual(list.y);
  expect(before + worked.height).toBeLessThanOrEqual(list.y + list.height);
  await app.press("id:worked");
  await app.waitFor("text:Thought");
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
  expect(top(app, "text:Thought")).toBeGreaterThan(before);
  await app.press("id:worked");
  await app.waitFor("text:Thought", { state: "gone" });
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
});

test("a completed live turn is pinned to its final files", async () => {
  const app = await open("./App.tsx", { ...tall, storage: {} });
  await app.waitFor("id:file-list", { timeout: 15000 });
  await app.wait(300);
  const list = app.layout("id:conversation");
  const files = app.layout("id:file-list");
  if (!list || !files) throw new Error("conversation or file list missing");
  expect(files.y + files.height).toBeLessThanOrEqual(list.y + list.height + 1);
  expect(files.y).toBeGreaterThan(list.y);
});

test("edge fades show only where content is scrolled beyond the edge", async () => {
  const app = await open("./App.tsx", { ...tall, storage: {} });
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.press("id:worked");
  await app.waitFor("text:Thought");
  await app.scroll("id:conversation", 4000);
  await app.waitUntil(() => app.viewStyle("id:fade-bottom")?.opacity === 0);
  expect(app.viewStyle("id:fade-top")?.opacity).toBe(1);
  await app.scroll("id:conversation", -4000);
  await app.waitUntil(() => app.viewStyle("id:fade-top")?.opacity === 0);
  expect(app.viewStyle("id:fade-bottom")?.opacity).toBe(1);
});

test("a long draft leaves the previous reply readable in a short window", async () => {
  const app = await open("./App.tsx", { width: 600, height: 480, storage: {} });
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "Document the relevant parser behavior. ".repeat(48));
  const editor = app.layout("id:composer-input");
  const conversation = app.layout("id:conversation");
  if (!editor || !conversation) throw new Error("composer or conversation missing");
  expect(editor.height).toBeGreaterThan(24);
  expect(editor.height).toBeLessThanOrEqual(160);
  expect(conversation.height).toBeGreaterThan(192);
});
