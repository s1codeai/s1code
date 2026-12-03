import { open, test } from "nsh/test";

const shots = "app/shots/workbench";

async function capture(app: Awaited<ReturnType<typeof open>>, name: string) {
  try {
    await app.screenshot(`${shots}-${name}.png`);
  } catch (error) {
    console.log(`[workbench] screenshot ${name} failed: ${String(error)}`);
  }
}

for (const theme of ["light", "dark"]) {
  test(`the right panel states in ${theme}`, async () => {
    const app = await open("../App.tsx", { width: 1280, height: 800, platform: "macos", storage: { theme, "details-card": "1" } });
    await app.waitFor("text:Worked for", { timeout: 10000 });
    await app.waitFor("id:details-card");
    await app.wait(600);
    await capture(app, `${theme}-01-card`);
    await app.waitFor("id:details-context-toggle", { timeout: 10000 });
    await app.press("id:details-context-toggle");
    await app.waitFor("id:context-breakdown");
    await app.wait(300);
    await capture(app, `${theme}-01-context`);
    await app.press("id:details-context-toggle");
    await app.waitFor("id:context-breakdown", { state: "gone" });
    await app.keyboard.press("mod+alt+b");
    await app.waitFor("id:workbench-launcher");
    await capture(app, `${theme}-02-launcher`);
    await app.keyboard.press("d");
    await app.waitFor("id:diff-panel");
    await app.wait(600);
    await capture(app, `${theme}-03-diff`);
    await app.press("id:diff-options-trigger");
    await app.wait(200);
    await capture(app, `${theme}-04-diff-options`);
    await app.keyboard.press("escape");
    await app.keyboard.press("mod+shift+f");
    await app.waitFor("id:file-dir-src");
    await app.press("id:file-dir-src");
    await app.waitFor("id:file-tree-src/parser.rs");
    await capture(app, `${theme}-05-files`);
    await app.press("id:file-tree-src/parser.rs");
    await app.waitFor("id:file-text");
    await app.wait(300);
    await capture(app, `${theme}-06-file`);
    await app.keyboard.press("mod+alt+e");
    await app.wait(300);
    await capture(app, `${theme}-06-file-maximized`);
    await app.keyboard.press("mod+alt+e");
    await app.keyboard.press("mod+j");
    await app.wait(1500);
    await capture(app, `${theme}-07-terminal`);
    await app.keyboard.press("mod+shift+s");
    await app.waitFor("id:side-chat-bring-back", { timeout: 10000 });
    await app.wait(300);
    await capture(app, `${theme}-08-side-chat`);
  }, 60000);
}

test("the right panel in zh-CN at a compact width", async () => {
  const app = await open("../App.tsx", { width: 860, height: 760, platform: "macos", storage: { locale: "zh-CN", "details-card": "1" } });
  await app.waitFor("id:details-card", { timeout: 10000 });
  await app.wait(600);
  await capture(app, "zh-01-card");
  await app.waitFor("id:details-context-toggle", { timeout: 10000 });
  await app.press("id:details-context-toggle");
  await app.waitFor("id:context-breakdown");
  await app.wait(300);
  await capture(app, "zh-01-context");
  await app.keyboard.press("mod+alt+b");
  await app.waitFor("id:workbench-launcher");
  await capture(app, "zh-02-launcher");
}, 60000);
