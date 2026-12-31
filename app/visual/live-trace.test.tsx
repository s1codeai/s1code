import { open, test } from "nsh/test";

const shots = "app/shots/live-trace";

for (const locale of ["en", "zh-CN"]) {
  test(`a running turn in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos",
      width: 1100,
      height: 760,
      storage: { theme: "light", locale },
    });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.waitFor("id:new-agent-fake");
    await app.press("id:new-agent-fake");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "import-stream");
    await app.waitFor("id:model-import-stream");
    await app.press("id:model-import-stream");
    await app.keyboard.press("escape");
    await app.waitFor("id:picker-panel", { state: "gone" });
    await app.type("id:new-input", "Stream the importer");
    await app.press("id:new-send");
    await app.waitFor("id:conversation", { timeout: 10000 });
    await app.waitFor("id:trace-segment", { timeout: 20000 });
    await app.screenshot(`${shots}-${locale}-1.png`);
    await app.press("id:trace-segment");
    await app.waitFor("text:ls -la .");
    await app.screenshot(`${shots}-${locale}-2.png`);
    await app.press("id:trace-segment");
    await app.waitFor("text:ls -la .", { state: "gone" });
    await app.waitFor("id:trace-segment >> text:cargo test --test stream", { timeout: 90000 });
    await app.scroll("id:conversation", 760);
    await app.waitUntil(() => app.viewStyle("id:fade-bottom")?.opacity === 0);
    await app.screenshot(`${shots}-${locale}-3.png`);
    await app.waitFor("text:/The first test reaches the intended red state/", { timeout: 15000 });
    await app.screenshot(`${shots}-${locale}-4.png`);
    await app.waitFor("id:worked", { timeout: 120000 });
    await app.waitFor("id:copy-answer");
    await app.screenshot(`${shots}-${locale}-5-done.png`);
    await app.press("id:worked");
    await app.waitFor("id:trace-segment");
    await app.screenshot(`${shots}-${locale}-6-expanded.png`);
  }, 180000);
}
