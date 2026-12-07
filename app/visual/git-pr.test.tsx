import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`pull request actions in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 820, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.setColorScheme("light");
    await app.waitFor(`text:PR ${locale}`, { timeout: 15000 });
    await app.press(`text:PR ${locale} >> nth=0`);
    await app.waitFor("id:details-changes");
    await app.press("id:details-changes");
    await app.waitFor("id:changes-git-action-primary");
    if (locale === "en") {
      await app.press("id:changes-git-action-primary");
      const message = "id:git-commit-dialog >> id:git-commit-message";
      await app.waitFor(message);
      await app.hover(message);
      await app.screenshot("app/shots/git-pr-after-en.png");
      await app.press("id:git-commit-confirm");
      await app.waitFor("id:pr-description");
      await app.waitFor("text:Parser review");
      await app.screenshot("app/shots/git-pr-created-en.png");
    } else {
      await app.press("id:changes-git-action-menu");
      await app.waitFor("id:changes-git-action-create-pr");
      await app.screenshot("app/shots/git-pr-after-zh-CN.png");
    }
  }, 45000);
}
