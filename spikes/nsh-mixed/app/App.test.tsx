import { expect, open, test } from "nsh/test";

test("english is the default and missing keys are visible", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800 });
  await app.waitFor("id:start");
  const texts = app.texts();
  expect(texts).toContain("Start stream");
  expect(texts).toContain("English fallback text");
  expect(texts).toContain("en.probe.missing");
});

test("a system locale alone is overridden by the forced english default", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800, locale: "zh-CN" });
  await app.waitFor("id:start");
  expect(app.texts()).toContain("Start stream");
});

test("a saved chinese choice shows translations and falls back to english", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800, storage: { locale: "zh-CN" } });
  await app.waitFor("text:开始流式输出");
  const texts = app.texts();
  expect(texts).toContain("English fallback text");
  expect(texts).toContain("zh-CN.probe.missing");
});

test("the language menu switches at run time", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800 });
  await app.press("id:options");
  await app.press("id:lang-zh");
  await app.waitFor("text:开始流式输出");
  await app.press("id:options");
  await app.press("id:lang-en");
  await app.waitFor("text:Start stream");
});

test("the engine task streams markdown into the last row", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800 });
  await app.press("id:start-task");
  await app.waitFor("text:Streaming reply", { timeout: 8000 });
  await app.wait(1500);
  const status = app.texts().find((x) => x.startsWith("task:")) ?? "";
  console.log(`[spike-test] ${status}`);
  expect(status.length > 0).toBe(true);
  await app.press("id:stop");
});

test("loading older rows prepends fifty", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800 });
  await app.waitFor("text:501 rows, 0 older pages");
  await app.press("id:load-older");
  await app.waitFor("text:551 rows, 1 older pages");
});

test("the dialog opens and resets", async () => {
  const app = await open("./App.tsx", { width: 1200, height: 800 });
  await app.press("id:load-older");
  await app.waitFor("text:551 rows, 1 older pages");
  await app.press("id:about");
  await app.waitFor("text:Reset the timeline?");
  await app.press("id:dialog-confirm");
  await app.waitFor("text:Reset the timeline?", { state: "gone" });
  await app.waitFor("text:501 rows, 0 older pages");
});
