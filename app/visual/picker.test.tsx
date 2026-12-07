import { open, test } from "nsh/test";

const sizes = [
  { tier: "wide", width: 1000, height: 640 },
  { tier: "compact", width: 720, height: 640 },
  { tier: "narrow", width: 420, height: 760 },
];

for (const locale of ["en", "zh-CN"]) {
  for (const theme of ["light", "dark"]) {
    for (const size of sizes) {
      test(`picker ${locale} ${theme} ${size.tier}`, async () => {
        const app = await open("../App.tsx", { width: size.width, height: size.height, storage: { locale, theme } });
        await app.waitFor("id:agent-menu", { timeout: 10000 });
        await app.press("id:agent-menu");
        await app.waitFor("id:picker-search");
        await app.wait(300);
        await app.screenshot(`app/shots/picker-${locale}-${theme}-${size.tier}.png`);
      }, 60000);
    }
  }
}

test("composer mention", async () => {
  const app = await open("../App.tsx", { width: 1000, height: 640, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  await app.type("id:composer-input", "Hand this to @tools-rich");
  await app.waitFor("id:mention-model:fake/tools-rich");
  await app.screenshot(`app/shots/mention-list.png`);
  await app.press("id:mention-model:fake/tools-rich");
  await app.type("id:composer-input", "and check ");
  await app.wait(300);
  await app.screenshot(`app/shots/mention-chip.png`);
}, 60000);
