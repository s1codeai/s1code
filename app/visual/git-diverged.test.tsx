import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`a diverged branch identifies the disabled sync action in ${locale}`, async () => {
    const app = await open("../App.tsx", { width: 1100, height: 740, storage: { locale, "details-card": "1" } });
    await app.waitFor("id:git-action-primary", { timeout: 20000 });
    expect(app.enabled("id:git-action-primary")).toBe(false);
    expect(app.shows(locale === "en" ? "text:Sync branch" : "text:同步分支")).toBe(true);
    await app.screenshot(`app/shots/git-diverged-${locale}.png`);
  });
}
