import { open, test } from "nsh/test";

const shots = "../shots";

test("web visual walk", async () => {
  const app = await open("../App.tsx", { width: 1200, height: 800 });
  const shot = (name: string) => app.screenshot(`${shots}/${name}.png`);
  const mark = (name: string) => console.log(`[step] ${name} at=${Date.now()}`);
  await app.wait(1500);
  try {
    await shot("40-web-initial");
  } catch {
    return;
  }
  mark(`texts ${app.texts().filter((x) => x.includes("rust ") || x.includes("socket")).join(" | ")}`);
  await app.press("id:start");
  await app.wait(4000);
  await shot("41-web-streaming");
  mark(`stream ${app.texts().find((x) => x.includes("batches")) ?? ""}`);
  await app.scroll("id:timeline", -1500);
  await app.wait(2000);
  await shot("42-web-scrolled");
  await app.press("id:options");
  await app.wait(400);
  await shot("43-web-menu");
  await app.press("id:lang-zh");
  await app.press("id:about");
  await app.wait(600);
  await shot("44-web-dialog-zh");
  await app.press("id:dialog-cancel");
  await app.setColorScheme("dark");
  await app.wait(600);
  await shot("45-web-dark");
  mark("done");
}, 120000);
