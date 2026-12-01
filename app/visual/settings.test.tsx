import { open, test } from "nsh/test";

const shots = "shots/settings";

async function capture(app: Awaited<ReturnType<typeof open>>, name: string): Promise<boolean> {
  try {
    await app.screenshot(`${shots}-${name}.png`);
    return true;
  } catch (error) {
    console.log(`[settings] screenshot ${name} failed: ${String(error)}`);
    return false;
  }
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
  for (const page of ["agents", "models", "chat", "workspaces", "archived", "shortcuts", "environment", "about"]) {
    await app.press(`id:settings-nav-${page}`);
    await app.wait(500);
    await capture(app, `03-${page}`);
  }
  await app.setColorScheme("dark");
  await app.press("id:settings-nav-models");
  await app.wait(400);
  await capture(app, "04-models-dark");
  await app.press("id:settings-nav-agents");
  await app.wait(400);
  await capture(app, "05-agents-dark");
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
