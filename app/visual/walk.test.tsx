import { open, test } from "nsh/test";

const shots = "app/shots/walk";

type Size = { width: number; height: number };

const wide: Size = { width: 1200, height: 800 };
const compact: Size = { width: 760, height: 800 };
const narrow: Size = { width: 400, height: 820 };

async function settle(size: Size, storage: Record<string, string>) {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", ...size, storage });
  await app.setViewport(size.width, size.height);
  await app.waitFor(size.width === narrow.width ? "id:open-drawer" : "id:sidebar", { timeout: 10000 });
  return app;
}

async function ask(app: Awaited<ReturnType<typeof open>>) {
  await app.waitFor("id:composer-input");
  if (!app.shows("id:approval-once")) {
    await app.type("id:composer-input", "Verify the parser");
    await app.submit("id:composer-input");
  }
  await app.waitFor("id:approval-once", { timeout: 10000 });
}

async function expandAll(app: Awaited<ReturnType<typeof open>>) {
  await app.press("id:worked >> nth=0");
  await app.waitFor("id:trace-segment >> nth=1");
  await app.press("id:trace-segment >> nth=1");
  await app.waitFor("text:cargo test");
}

test("wide english, light and dark", async () => {
  const app = await settle(wide, {});
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.screenshot(`${shots}-01-wide-light-en-final.png`);
  await app.press("id:nav-search");
  await app.waitFor("id:search-dialog");
  await app.screenshot(`${shots}-18-wide-light-en-search.png`);
  await app.keyboard.press("escape");
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.hover("id:sidebar >> text:fix parser");
  await app.waitFor("id:hint-text >> text:fix parser");
  await app.screenshot(`${shots}-19-wide-light-en-thread-hover.png`);
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.waitFor("id:thread-menu-copy");
  await app.screenshot(`${shots}-20-wide-light-en-thread-menu.png`);
  await app.keyboard.press("escape");
  await app.waitFor("id:thread-menu-copy", { state: "gone" });
  await app.hover("id:sidebar >> text:sandbox");
  await app.waitFor("label:New chat in sandbox");
  await app.screenshot(`${shots}-21-wide-light-en-workspace-hover.png`);
  await app.hover("id:composer-input");
  await app.waitFor("label:New chat in sandbox", { state: "gone" });
  await expandAll(app);
  await app.press("text:cargo test");
  await app.waitUntil(() => app.texts().some((text) => text.includes("trims_key_and_value")));
  await app.screenshot(`${shots}-02-wide-light-en-expanded.png`);
  await app.setColorScheme("dark");
  await app.screenshot(`${shots}-03-wide-dark-en-expanded.png`);
  await app.keyboard.press("mod+shift+d");
  await app.waitFor("id:changes-git-action-initialize");
  await app.screenshot(`${shots}-04-wide-dark-en-workbench.png`);
}, 120000);

test("wide approval in both languages", async () => {
  const app = await settle(wide, {});
  await ask(app);
  await app.screenshot(`${shots}-05-wide-light-en-approval.png`);
  await app.press("id:agent-menu");
  await app.waitFor("id:permission-menu");
  await app.press("id:permission-menu");
  await app.waitFor("id:permission-autoAcceptEdits");
  await app.screenshot(`${shots}-06-wide-light-en-menu.png`);
  const zh = await settle(wide, { locale: "zh-CN" });
  await ask(zh);
  await zh.screenshot(`${shots}-07-wide-light-zh-approval.png`);
  await zh.setColorScheme("dark");
  await zh.screenshot(`${shots}-08-wide-dark-zh-approval.png`);
  await zh.press("id:approval-once");
  await zh.waitFor("id:approval-dock", { state: "gone" });
}, 120000);

test("wide chinese expanded and settings", async () => {
  const app = await settle(wide, { locale: "zh-CN" });
  await app.waitFor("text:用时", { timeout: 10000 });
  await app.screenshot(`${shots}-09-wide-light-zh-final.png`);
  await expandAll(app);
  await app.screenshot(`${shots}-10-wide-light-zh-expanded.png`);
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-page-general");
  await app.screenshot(`${shots}-11-wide-light-zh-settings.png`);
  for (const page of ["providers", "chat", "workspaces", "source-control", "archived", "environment"]) {
    await app.press(`id:settings-nav-${page}`);
    await app.waitFor(`id:settings-page-${page}`);
    await app.screenshot(`${shots}-11-wide-light-zh-settings-${page}.png`);
  }
}, 120000);

test("compact and narrow", async () => {
  const app = await settle(compact, {});
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.screenshot(`${shots}-12-compact-light-en.png`);
  await app.keyboard.press("mod+shift+d");
  await app.waitFor("id:changes-git-action-initialize");
  await app.screenshot(`${shots}-13-compact-light-en-workbench.png`);
  const phone = await settle(narrow, {});
  await phone.waitFor("text:Worked for", { timeout: 10000 });
  await phone.screenshot(`${shots}-14-narrow-light-en.png`);
  await phone.press("id:open-drawer");
  await phone.waitFor("id:sidebar");
  await phone.screenshot(`${shots}-15-narrow-light-en-drawer.png`);
  const phoneZh = await settle(narrow, { locale: "zh-CN" });
  await ask(phoneZh);
  await phoneZh.setColorScheme("dark");
  await phoneZh.screenshot(`${shots}-16-narrow-dark-zh-approval.png`);
  await phoneZh.press("id:agent-menu");
  await phoneZh.waitFor("id:permission-menu");
  await phoneZh.press("id:permission-menu");
  await phoneZh.waitFor("id:permission-autoAcceptEdits");
  await phoneZh.screenshot(`${shots}-17-narrow-dark-zh-menu-sheet.png`);
  await phoneZh.press("id:permission-autoAcceptEdits");
  await phoneZh.waitFor("id:permission-autoAcceptEdits", { state: "gone" });
  await phoneZh.waitFor("id:picker-search");
}, 160000);
