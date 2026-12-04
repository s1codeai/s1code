import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`push reports an unverifiable default branch in ${locale}`, async () => {
    const app = await open("../App.tsx", { width: 1280, height: 820, storage: { locale, "details-card": "1" } });
    await app.waitFor("id:git-action-primary", { timeout: 20000 });
    await app.press("id:git-action-menu");
    await app.press(locale === "en" ? "text:Push" : "text:推送");
    await app.waitFor(locale === "en"
      ? "text:Git could not verify the repository’s default branch."
      : "text:Git 无法验证仓库的默认分支。");
    await app.screenshot(`app/shots/git-push-unknown-default-${locale}.png`);
  });
}
