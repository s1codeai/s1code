import { expect, open, test, type App } from "nsh/test";
import { missingKeys } from "./LiveTestKit";

async function renderSamples(app: App, prompt = "Render the samples", answer = "Render samples") {
  await app.waitFor("id:agent-menu");
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", "render");
  await app.press("id:model-render");
  if (app.shows("id:picker-panel")) {
    await app.keyboard.press("escape");
    await app.waitFor("id:picker-panel", { state: "gone" });
  }
  await app.type("id:new-input", prompt);
  await app.press("id:new-send");
  await app.waitFor(`text:${answer}`, { timeout: 15000 });
  await app.waitFor("id:copy-answer", { timeout: 15000 });
}

for (const locale of ["en", "zh-CN"]) {
  test(`fenced mermaid shows in a sandboxed frame, switches to code and enlarges in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 900, storage: { locale } });
    await renderSamples(app);
    await app.waitUntil(() => app.count("id:mermaid-diagram") === 2, { timeout: 10000 });
    expect(app.count("id:mermaid-block")).toBe(2);
    expect(app.count("id:mermaid-code")).toBe(0);
    const showCode = zh ? "显示代码" : "Show code";
    const showDiagram = zh ? "显示图表" : "Show diagram";
    expect(app.texts().filter((text) => text === showCode).length).toBe(2);
    await app.press("id:mermaid-toggle >> nth=0");
    await app.waitFor(`id:mermaid-toggle >> text:${showDiagram}`);
    expect(app.count("id:mermaid-code")).toBe(1);
    expect(app.count("id:mermaid-diagram")).toBe(1);
    expect(app.count("id:mermaid-enlarge")).toBe(1);
    await app.press("id:mermaid-toggle >> nth=0");
    await app.waitUntil(() => app.count("id:mermaid-diagram") === 2);
    await app.press("id:mermaid-enlarge >> nth=0");
    await app.waitFor("id:mermaid-enlarged");
    expect(app.texts()).toContain(zh ? "图表" : "Diagram");
    await app.press("id:dialog-close");
    await app.waitFor("id:mermaid-dialog", { state: "gone" });
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("an html_render page sits above the final reply in its own frame", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 900, storage: {} });
  await renderSamples(app, "Render page-only", "The parser report is above.");
  await app.waitFor("id:render-frame", { timeout: 10000 });
  const frame = app.layout("id:render-frame")!;
  const reply = app.layout("id:answer-row")!;
  expect(frame.height).toBeGreaterThanOrEqual(80);
  expect(frame.height).toBeLessThanOrEqual(240);
  expect(frame.y + frame.height).toBeLessThanOrEqual(reply.y);
  expect(app.count("id:worked")).toBe(0);
  expect(app.count("id:render-unavailable")).toBe(0);
});
