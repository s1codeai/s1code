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
    const app = await open("../App.tsx", { reducedMotion: true, width: 1280, height: 800, platform: "macos", storage: { theme, "details-card": "1", "workbench-width": "480" } });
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
  const app = await open("../App.tsx", { reducedMotion: true, width: 860, height: 760, platform: "macos", storage: { locale: "zh-CN", "details-card": "1" } });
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

const selectionFrame = { width: 1280, height: 800 };
const parser = "src/parser.rs";

async function openParser(app: Awaited<ReturnType<typeof open>>) {
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.keyboard.press("mod+shift+f");
  await app.waitFor("id:file-dir-src");
  await app.press("id:file-dir-src");
  await app.waitFor(`id:file-tree-${parser}`);
  await app.press(`id:file-tree-${parser}`);
  await app.waitFor("id:file-text");
}

async function selectParser(app: Awaited<ReturnType<typeof open>>, locale: string) {
  await app.type("id:file-text", "");
  await app.keyboard.press("mod+a");
  await app.keyboard.press("left");
  await app.keyboard.press("shift+down");
  await app.keyboard.press("shift+down");
  const description = locale === "en" ? "Lines 1–2 selected" : "已选中第 1–2 行";
  await app.waitUntil(() => app.accessibility("id:file-more-trigger")?.description === description);
  await app.press("id:file-more-trigger");
  await app.waitFor("id:file-add-to-side-chat");
}

for (const locale of ["en", "zh-CN"]) {
  test(`M12 file selection and context chips in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", ...selectionFrame, storage: { theme: "light", locale } });
    const chip = locale === "en" ? "parser.rs L1 to L2" : "parser.rs L1 至 L2";
    await openParser(app);
    await selectParser(app, locale);
    await app.waitUntil(() => app.enabled("id:file-add-to-chat") && app.enabled("id:file-add-to-side-chat"));
    await capture(app, `m12-${locale}-file`);
    await app.press("id:file-add-to-chat");
    await app.waitFor(`id:composer-input >> text:${chip}`);
    await capture(app, `m12-${locale}-composer`);
    await selectParser(app, locale);
    await app.press("id:file-add-to-side-chat");
    await app.waitFor(`id:side-composer-input >> text:${chip}`);
    await capture(app, `m12-${locale}-side-draft`);
    await app.press("id:close-workbench");
    await app.press("id:send");
    await app.waitFor("id:approval-once");
    await app.press("id:approval-once");
    await app.waitFor("id:worked >> nth=1");
    await app.waitFor("id:selection-context-chip");
    const marks = "id:nav-rail >> role:button";
    await app.waitFor(`${marks} >> nth=1`);
    await app.hover(`${marks} >> nth=${app.count(marks) - 1}`);
    await app.waitUntil(() => app.count("text:parser.rs L1 to L2") >= (locale === "en" ? 2 : 1));
    await capture(app, `m12-${locale}-outline`);
  }, 60000);

  test(`M12 diff selection in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", ...selectionFrame, storage: { theme: "light", locale } });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.keyboard.press("mod+shift+d");
    await app.waitFor("id:workbench-diff");
    const line = "id:diff-line:new:7";
    const expand = "id:diff-file-toggle-src/parser.rs";
    await app.waitUntil(() => app.accessibility(expand)?.label === (locale === "en" ? "Expand file" : "展开文件"));
    await app.press(expand);
    await app.waitFor(line);
    await app.drag(line, { y: 40 });
    await app.waitFor("id:diff-selection-actions");
    await app.press("id:diff-selection-actions");
    await app.waitUntil(() => app.enabled("id:diff-add-to-chat") && app.enabled("id:diff-add-to-side-chat"));
    await capture(app, `m12-${locale}-diff`);
  }, 60000);

  test(`M12 terminal selection in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", ...selectionFrame, storage: { theme: "light", locale } });
    await app.waitFor("id:worked", { timeout: 10000 });
    await app.keyboard.press("mod+j");
    await app.waitFor("id:terminal-view");
    await app.press("id:terminal-view");
    for (const key of "seq 1000 1060") await app.keyboard.press(key === " " ? "space" : key);
    await app.keyboard.press("enter");
    const output = "id:terminal-view >> text:/^10[0-6][0-9]$/ >> nth=10";
    await app.waitFor(output);
    await app.drag(output, { x: 14, y: 17 });
    await app.waitFor("id:terminal-selection-actions");
    await app.press("id:terminal-view", { position: { x: 170, y: 245 } });
    try {
      await app.waitFor("id:terminal-selection-actions", { state: "gone" });
    } finally {
      await app.screenshot(`${shots}-m12-${locale}-terminal-deselected.png`);
    }
    await app.drag(output, { x: 14, y: 17 });
    await app.waitFor("id:terminal-selection-actions");
    await app.drag("id:terminal-selection-actions", { x: -120, y: 80 });
    await app.waitFor("id:terminal-selection-actions", { state: "gone" });
    await app.drag(output, { x: 14, y: 17 });
    await app.waitFor("id:terminal-selection-actions");
    await app.press("id:terminal-selection-actions");
    await app.waitFor("id:terminal-selection-add-to-chat");
    await app.waitUntil(() => app.enabled("id:terminal-selection-add-to-chat") && app.enabled("id:terminal-selection-add-to-side-chat"));
    await app.screenshot(`${shots}-m12-${locale}-terminal-menu.png`);
    await app.press("id:terminal-selection-add-to-chat");
    await app.waitFor("id:terminal-selection-actions", { state: "gone" });
    const chip = locale === "en" ? "Terminal 1" : "终端 1";
    await app.waitFor(`id:composer-input >> text:/^${chip}/`);
    await app.waitUntil(() => (app.storage()["composer-drafts"] ?? "").includes('"kind":"terminal"'));
  }, 60000);
}
