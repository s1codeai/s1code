import { open, test } from "nsh/test";

const shots = "app/shots/live-trace";

for (const locale of ["en", "zh-CN"]) {
  test(`a running turn in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true,
      width: 1100,
      height: 760,
      storage: { theme: "light", locale },
    });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.waitFor("id:new-agent-fake");
    await app.press("id:new-agent-fake");
    await app.waitFor("id:picker-search");
    await app.type("id:picker-search", "import-stream");
    await app.waitFor("id:model-import-stream");
    await app.press("id:model-import-stream");
    await app.keyboard.press("escape");
    await app.waitFor("id:picker-search", { state: "gone" });
    await app.type("id:new-input", "Stream the importer");
    await app.press("id:new-send");
    await app.waitFor("id:conversation", { timeout: 10000 });
    for (const [index, pause] of [2500, 5000, 9000, 14000].entries()) {
      await app.wait(pause);
      await app.screenshot(`${shots}-${locale}-${index + 1}.png`);
    }
    await app.waitFor("id:worked", { timeout: 120000 });
    await app.wait(400);
    await app.screenshot(`${shots}-${locale}-5-done.png`);
    await app.press("id:worked");
    await app.waitFor("id:trace-segment");
    await app.wait(400);
    await app.screenshot(`${shots}-${locale}-6-expanded.png`);
  }, 180000);
}
