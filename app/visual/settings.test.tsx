import { open, test } from "nsh/test";

const shots = "app/shots/settings";

async function capture(app: Awaited<ReturnType<typeof open>>, name: string): Promise<boolean> {
  try {
    await app.screenshot(`${shots}-${name}.png`);
    return true;
  } catch (error) {
    console.log(`[settings] screenshot ${name} failed: ${String(error)}`);
    return false;
  }
}

for (const locale of ["en", "zh-CN"]) {
  test(`provider settings in light and dark in ${locale}`, async () => {
    const app = await open("../App.tsx", { width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-providers");
    await app.waitFor("id:provider-row-codex");
    await app.press("id:provider-row-codex");
    await app.waitFor("id:provider-detail-codex >> id:provider-codex-shadowHomePath");
    await app.waitFor(locale === "en" ? "text:Authenticated · ChatGPT Plus Subscription" : "text:已认证 · ChatGPT Plus Subscription");
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`${shots}-providers-${locale}-${theme}.png`);
    }
    await app.press("id:setting-health-interval");
    await app.screenshot(`${shots}-health-menu-${locale}.png`);
    await app.keyboard.press("escape");
    await app.press("id:provider-add");
    await app.press("id:provider-driver-codex");
    await app.type("id:provider-wizard-name", "Codex Work!");
    await app.screenshot(`${shots}-provider-identity-${locale}.png`);
    await app.press("id:provider-wizard-next");
    await app.waitFor("id:provider-wizard-shadowHomePath");
    await app.screenshot(`${shots}-provider-wizard-${locale}.png`);
  }, 90000);
}

test("live settings pages", async () => {
  const app = await open("../App.tsx", { width: 1200, height: 860, storage: {} });
  if (!(await capture(app, "00-launch"))) return;
  await app.waitFor("id:sidebar", { timeout: 20000 });
  await app.wait(1500);
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-page-general");
  await capture(app, "01-general");
  await app.press("id:setting-locale");
  await app.wait(250);
  await capture(app, "02-general-select-open");
  await app.press("id:setting-locale-en");
  await app.wait(5000);
  for (const page of ["providers", "chat", "workspaces", "archived", "shortcuts", "environment", "about"]) {
    await app.press(`id:settings-nav-${page}`);
    await app.wait(500);
    await capture(app, `03-${page}`);
  }
  await app.setColorScheme("dark");
  await app.setColorScheme("light");
  await app.press("id:settings-back");
  await app.wait(400);
  await capture(app, "06-back-to-chat");
  await app.press("id:nav-new");
  await app.waitFor("id:new-agent-menu");
  await app.press("id:new-agent-menu");
  await app.press("id:new-agent-codex");
  await app.wait(300);
  await capture(app, "07-new-chat-model-menu");
}, 180000);

test("a disabled provider explains why an existing chat cannot continue", async () => {
  const app = await open("../App.tsx", { width: 1200, height: 860, storage: { locale: "en" } });
  await app.waitFor("id:sidebar >> text:Fix the flaky parser test", { timeout: 20000 });
  await app.press("id:sidebar >> text:Fix the flaky parser test");
  await app.type("id:composer-input", "Check the parser again");
  await app.press("id:send");
  await app.waitFor("text:This provider is disabled. Enable it in Settings › Providers.");
  await app.screenshot(`${shots}-provider-disabled-turn.png`);
}, 60000);
