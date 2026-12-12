import { open, test } from "nsh/test";

const shots = "app/shots/conversation";

const sizes = [
  { tier: "wide", width: 1200, height: 640 },
  { tier: "compact", width: 760, height: 640 },
  { tier: "narrow", width: 400, height: 700 },
];

const locales = ["en", "zh-CN"];


for (const size of sizes) {
  for (const theme of ["light", "dark"]) {
    for (const lang of locales) {
      test(`conversation ${size.tier} ${theme} ${lang}`, async () => {
        const app = await open("../App.tsx", { reducedMotion: true, platform: "macos",
          width: size.width,
          height: size.height,
          storage: { theme, locale: lang },
        });
        await app.setViewport(size.width, size.height);
        await app.waitFor("id:worked", { timeout: 10000 });
        await app.waitFor(size.tier === "narrow" ? "id:open-drawer" : "id:sidebar");
        const name = `${shots}-${size.tier}-${theme}-${lang}`;
        try {
          await app.screenshot(`${name}-1-answer.png`);
        } catch (error) {
          console.log(`[conversation] screenshot failed: ${String(error)}`);
          return;
        }
        await app.press("id:worked");
        await app.waitFor(lang === "en" ? "text:Thought" : "text:已思考");
        await app.waitFor("id:trace-segment");
        await app.screenshot(`${name}-2-expanded.png`);
        await app.scroll("id:conversation", -200);
        await app.waitUntil(() => app.viewStyle("id:fade-top")?.opacity === 0);
        await app.screenshot(`${name}-3-scrolled.png`);
      });
    }
  }
}

for (const locale of locales) {
  test(`M12 tool details in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280,
      height: 800,
      reducedMotion: true, platform: "macos",
      storage: { theme: "light", locale },
    });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.waitFor("id:new-agent-fake");
    await app.press("id:new-agent-fake");
    await app.waitFor("id:picker-search");
    await app.type("id:picker-search", "tools-rich");
    await app.waitFor("id:model-tools-rich");
    await app.press("id:model-tools-rich");
    await app.keyboard.press("escape");
    await app.waitFor("id:picker-search", { state: "gone" });
    await app.type("id:new-input", "Review these changes");
    await app.press("id:new-send");
    await app.waitFor("text:Tool inspection complete. One command failed.", { timeout: 15000 });
    await app.waitFor("id:worked");
    await app.press("id:worked");
    await app.waitFor("id:trace-segment >> nth=1");
    await app.press("id:trace-segment >> nth=1");
    await app.waitFor("text:parser documentation");
    const tasks = locale === "en" ? "Tasks 1/2 · Review failure" : "任务 1/2 · Review failure";
    const search = locale === "en" ? "Searched parser documentation" : "搜索 parser documentation";
    const image = locale === "en" ? "Read parser-flow.svg" : "读取 parser-flow.svg";
    for (const [label, detail, name] of [
      [tasks, "text:Inspect results", "tasks"],
      [search, "id:tool-web-results", "web-search"],
      [image, "id:viewed-image", "image-view"],
    ] as const) {
      const row = `role:button[${label}]`;
      await app.waitFor(row);
      await app.press(row);
      await app.waitFor(detail);
      await app.scroll("id:conversation", 320);
      await app.screenshot(`${shots}-m12-${locale}-${name}.png`);
      if (name === "web-search") await app.waitFor("id:tool-web-results >> text:https://example.com/parser");
      await app.press(row);
      await app.waitFor(detail, { state: "gone" });
    }
    await app.press("text:parser preview");
    const toolImage = "id:tool-output-image";
    await app.waitFor(toolImage);
    await app.waitUntil(() => app.accessibility(toolImage)?.label === (locale === "en" ? "Tool output image" : "工具输出图片"));
  }, 60000);
}

for (const locale of locales) {
  test(`provider failure detail in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1000,
      height: 700,
      reducedMotion: true, platform: "macos",
      storage: { locale, theme: "light" },
    });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.waitFor("id:new-agent-fake");
    await app.press("id:new-agent-fake");
    await app.type("id:picker-search", "error");
    await app.press("id:model-error");
    await app.keyboard.press("escape");
    await app.waitFor("id:picker-search", { state: "gone" });
    await app.type("id:new-input", "Run the failing turn");
    await app.press("id:new-send");
    const label = locale === "en" ? "The agent reported an error" : "Agent 发生错误";
    await app.waitFor(`text:${label}`);
    try {
      await app.screenshot(`${shots}-failure-${locale}.png`);
    } catch (error) {
      if (!String(error).includes("a screenshot needs a real platform")) throw error;
    }
    await app.waitFor("text:Connection closed mid-response");
  }, 30000);
}
