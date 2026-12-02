import { open, test } from "nsh/test";

const shots = "shots/m12";

type App = Awaited<ReturnType<typeof open>>;

async function capture(app: App, name: string): Promise<boolean> {
  try {
    await app.screenshot(`${shots}-${name}.png`);
    return true;
  } catch (error) {
    console.log(`[m12] screenshot ${name} failed: ${String(error)}`);
    return false;
  }
}

test("m12 workbench surfaces against an isolated daemon", async () => {
  const app = await open("../App.tsx", { width: 1280, height: 820, storage: { locale: "en" } });
  if (!(await capture(app, "00-launch"))) return;
  await app.waitFor("id:sidebar", { timeout: 20000 });
  await app.wait(1500);
  if (!app.shows("text:sandbox")) {
    console.log("[m12] not the isolated daemon, stopping before any change");
    return;
  }

  await app.press("id:chip-changes");
  await app.waitFor("id:workbench");
  await app.wait(600);
  await capture(app, "01-changes");

  await app.press("id:tab-files");
  await app.wait(1200);
  await app.press("id:file-tree-src/parser.rs");
  await app.wait(900);
  await capture(app, "02-files");

  await app.press("id:tab-context");
  await app.wait(600);
  await capture(app, "03-context");

  await app.press("id:tab-subagents");
  await app.wait(500);
  await capture(app, "04-subagents");

  await app.keyboard.press("mod+shift+b");
  await app.wait(700);
  await capture(app, "05-maximized");
  await app.keyboard.press("mod+shift+b");
  await app.wait(500);

  await app.press("id:nav-inbox");
  await app.wait(800);
  await capture(app, "06-inbox");
  await app.keyboard.press("escape");
  await app.wait(400);

  await app.setColorScheme("dark");
  await app.wait(600);
  await app.press("id:chip-changes");
  await app.wait(500);
  await app.press("id:tab-files");
  await app.wait(900);
  await capture(app, "07-files-dark");

  await app.press("id:tab-context");
  await app.wait(500);
  await capture(app, "08-context-dark");
}, 240000);
