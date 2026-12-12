import { open, test } from "nsh/test";

const shots = "app/shots/walk";

type Size = { width: number; height: number };

const wide: Size = { width: 1200, height: 800 };
const compact: Size = { width: 760, height: 800 };
const narrow: Size = { width: 400, height: 820 };

async function settle(size: Size, storage: Record<string, string>) {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", ...size, storage });
  await app.setViewport(size.width, size.height);
  await app.wait(400);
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

async function capture(app: Awaited<ReturnType<typeof open>>, name: string): Promise<boolean> {
  try {
    await app.screenshot(`${shots}-${name}.png`);
    return true;
  } catch (error) {
    console.log(`[walk] screenshot ${name} failed: ${String(error)}`);
    return false;
  }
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
  if (!(await capture(app, "01-wide-light-en-final"))) return;
  await app.press("id:nav-search");
  await app.wait(400);
  await capture(app, "18-wide-light-en-search");
  await app.keyboard.press("escape");
  await app.wait(300);
  await app.hover("id:sidebar >> text:fix parser");
  await app.waitFor("id:hint-text >> text:fix parser");
  await capture(app, "19-wide-light-en-thread-hover");
  await app.rightClick("id:sidebar >> text:fix parser");
  await app.wait(400);
  await capture(app, "20-wide-light-en-thread-menu");
  await app.keyboard.press("escape");
  await app.wait(300);
  await app.hover("id:sidebar >> text:sandbox");
  await app.wait(900);
  await capture(app, "21-wide-light-en-workspace-hover");
  await app.hover("id:composer-input");
  await app.wait(200);
  await expandAll(app);
  await app.press("text:cargo test");
  await app.waitUntil(() => app.texts().some((text) => text.includes("trims_key_and_value")));
  await capture(app, "02-wide-light-en-expanded");
  await app.setColorScheme("dark");
  await app.wait(400);
  await capture(app, "03-wide-dark-en-expanded");
  await app.keyboard.press("mod+shift+d");
  await app.wait(400);
  await capture(app, "04-wide-dark-en-workbench");
}, 120000);

test("wide approval in both languages", async () => {
  const app = await settle(wide, {});
  await ask(app);
  if (!(await capture(app, "05-wide-light-en-approval"))) return;
  await app.press("id:agent-menu");
  await app.wait(300);
  await app.press("id:permission-menu");
  await app.wait(300);
  await capture(app, "06-wide-light-en-menu");
  const zh = await settle(wide, { locale: "zh-CN" });
  await ask(zh);
  await capture(zh, "07-wide-light-zh-approval");
  await zh.setColorScheme("dark");
  await zh.wait(400);
  await capture(zh, "08-wide-dark-zh-approval");
  await zh.press("id:approval-once");
  await zh.waitFor("id:approval-dock", { state: "gone" });
}, 120000);

test("wide chinese expanded and settings", async () => {
  const app = await settle(wide, { locale: "zh-CN" });
  await app.waitFor("text:用时", { timeout: 10000 });
  if (!(await capture(app, "09-wide-light-zh-final"))) return;
  await expandAll(app);
  await capture(app, "10-wide-light-zh-expanded");
  await app.press("id:nav-settings");
  await app.wait(400);
  await capture(app, "11-wide-light-zh-settings");
  for (const page of ["providers", "chat", "workspaces", "source-control", "archived", "environment"]) {
    await app.press(`id:settings-nav-${page}`);
    await app.waitFor(`id:settings-page-${page}`);
    await capture(app, `11-wide-light-zh-settings-${page}`);
  }
}, 120000);

test("compact and narrow", async () => {
  const app = await settle(compact, {});
  await app.waitFor("text:Worked for", { timeout: 10000 });
  if (!(await capture(app, "12-compact-light-en"))) return;
  await app.keyboard.press("mod+shift+d");
  await app.wait(300);
  await capture(app, "13-compact-light-en-workbench");
  const phone = await settle(narrow, {});
  await phone.waitFor("text:Worked for", { timeout: 10000 });
  await capture(phone, "14-narrow-light-en");
  await phone.press("id:open-drawer");
  await phone.wait(500);
  await capture(phone, "15-narrow-light-en-drawer");
  const phoneZh = await settle(narrow, { locale: "zh-CN" });
  await ask(phoneZh);
  await phoneZh.setColorScheme("dark");
  await phoneZh.wait(400);
  await capture(phoneZh, "16-narrow-dark-zh-approval");
  await phoneZh.press("id:agent-menu");
  await phoneZh.wait(300);
  await phoneZh.press("id:permission-menu");
  await phoneZh.wait(500);
  await capture(phoneZh, "17-narrow-dark-zh-menu-sheet");
}, 160000);
