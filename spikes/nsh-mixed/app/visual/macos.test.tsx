import { open, test } from "nsh/test";

const shots = "../shots";

test("macos visual walk", async () => {
  const app = await open("../App.tsx", { width: 1200, height: 800 });
  const shot = (name: string) => app.screenshot(`${shots}/${name}.png`);
  const mark = (name: string) => console.log(`[step] ${name} at=${Date.now()}`);
  const where = (selector: string) => JSON.stringify(app.layout(selector));
  await app.wait(800);
  try {
    await shot("02-wide-light");
  } catch {
    return;
  }
  mark("idle-fps-window");
  await app.wait(3000);
  mark("start-thread");
  await app.press("id:start");
  await app.wait(4000);
  await shot("03-streaming-bottom");
  mark("live-at-bottom " + where("id:live-reply") + " timeline " + where("id:timeline"));
  mark("scroll-up-begin");
  await app.scroll("id:timeline", -1200);
  mark("scroll-up-end");
  await app.wait(4000);
  await shot("04-scrolled-up-while-streaming");
  mark("scroll-down-begin");
  await app.scroll("id:timeline", 6000);
  mark("scroll-down-end");
  await app.wait(3000);
  mark("live-after-return " + where("id:live-reply") + " timeline " + where("id:timeline"));
  await shot("05-followed-again");
  mark("diff-scroll-begin");
  await app.scroll("id:diff", 20000);
  mark("diff-scroll-end");
  await shot("06-diff-scrolled");
  mark("type-begin");
  await app.type("id:composer", "hello\nmultiline input\nthird line");
  mark("type-end " + app.value("id:composer")?.length);
  await shot("07-typed");
  await app.press("id:options");
  await app.wait(400);
  await shot("08-menu-open");
  await app.press("id:lang-zh");
  await app.wait(400);
  await shot("09-zh");
  await app.press("id:about");
  await app.wait(600);
  await shot("10-dialog");
  await app.press("id:dialog-cancel");
  await app.wait(400);
  await app.setColorScheme("dark");
  await app.wait(800);
  await shot("11-dark");
  await app.press("id:options");
  await app.wait(400);
  await shot("12-dark-menu");
  await app.press("id:lang-en");
  await app.wait(300);
  mark("edge-scroll-begin");
  await app.scroll("id:timeline", -40000);
  mark("edge-scroll-end");
  await app.wait(1500);
  await shot("13-after-edge-loads");
  mark("rows " + app.texts().find((x) => x.includes("rows,")));
  await app.setColorScheme("light");
  mark("done");
}, 240000);

test("macos history position and edge loads", async () => {
  const app = await open("../App.tsx", { width: 1200, height: 800 });
  const shot = (name: string) => app.screenshot(`${shots}/${name}.png`);
  const mark = (name: string) => console.log(`[step] ${name} at=${Date.now()}`);
  await app.wait(800);
  try {
    await shot("20-history-start");
  } catch {
    return;
  }
  await app.press("id:start");
  await app.wait(2000);
  mark("history-scroll-begin");
  await app.scroll("id:timeline", -3000);
  mark("history-scroll-end");
  await app.wait(5000);
  await shot("21-history-while-streaming");
  mark("history-hold-end");
  await app.press("id:stop");
  for (let i = 0; i < 5; i++) {
    mark(`edge-chunk-${i}`);
    await app.scroll("id:timeline", -12000);
    await app.wait(800);
    mark(`rows ${app.texts().find((x) => x.includes("rows,"))}`);
  }
  await shot("22-after-edge-loads");
  mark("done");
}, 240000);

test("macos diff scroll alone", async () => {
  const app = await open("../App.tsx", { width: 1200, height: 800 });
  const mark = (name: string) => console.log(`[step] ${name} at=${Date.now()}`);
  await app.wait(1500);
  try {
    await app.screenshot(`${shots}/30-diff-alone.png`);
  } catch {
    return;
  }
  mark("diff-alone-begin");
  await app.scroll("id:diff", 15000);
  mark("diff-alone-down-end");
  await app.scroll("id:diff", -15000);
  mark("diff-alone-end");
}, 120000);

test("macos full text payload", async () => {
  const app = await open("../App.tsx", { width: 1200, height: 800 });
  const mark = (name: string) => console.log(`[step] ${name} at=${Date.now()}`);
  await app.wait(1000);
  try {
    await app.screenshot(`${shots}/31-full-payload-start.png`);
  } catch {
    return;
  }
  await app.press("id:options");
  await app.press("text:Replace full text");
  await app.keyboard.press("escape");
  mark("full-begin");
  await app.press("id:start");
  await app.wait(25000);
  mark("full-scroll-begin");
  await app.scroll("id:timeline", -1500);
  mark("full-scroll-end");
  await app.wait(3000);
  mark("full-end");
  await app.press("id:stop");
}, 120000);
