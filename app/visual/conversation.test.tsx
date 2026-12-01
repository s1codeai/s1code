import { open, test } from "nsh/test";

const shots = "shots/conversation";

const sizes = [
  { tier: "wide", width: 1200, height: 640 },
  { tier: "compact", width: 760, height: 640 },
  { tier: "narrow", width: 400, height: 700 },
];

const locales = ["en", "zh-CN"];
const segment = "id:explored-itm_01M8NRCKGS8R16BSWT7K74Y04K";

for (const size of sizes) {
  for (const theme of ["light", "dark"]) {
    for (const lang of locales) {
      test(`conversation ${size.tier} ${theme} ${lang}`, async () => {
        const app = await open("../App.tsx", {
          width: size.width,
          height: size.height,
          storage: { scene: "final", theme, locale: lang },
        });
        await app.waitFor("id:worked", { timeout: 10000 });
        await app.wait(300);
        const name = `${shots}-${size.tier}-${theme}-${lang}`;
        try {
          await app.screenshot(`${name}-1-answer.png`);
        } catch (error) {
          console.log(`[conversation] screenshot failed: ${String(error)}`);
          return;
        }
        await app.press("id:worked");
        await app.waitFor(segment);
        await app.wait(250);
        await app.screenshot(`${name}-2-expanded.png`);
        await app.scroll("id:conversation", -200);
        await app.wait(250);
        await app.screenshot(`${name}-3-scrolled.png`);
      });
    }
  }
}
