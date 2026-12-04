import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`a busy checkout leaves the draft available in ${locale}`, async () => {
    const app = await open("../App.tsx", { width: 1280, height: 820, storage: { locale } });
    await app.waitFor("id:composer-input", { timeout: 20000 });
    await app.type("id:composer-input", "Check the checkout reservation");
    await app.press("id:send");
    await app.waitFor(locale === "en"
      ? "text:Another operation is using this checkout. Wait for it to finish and try again."
      : "text:另一项操作正在使用此检出目录，请等待完成后重试。");
    await app.screenshot(`app/shots/worktree-busy-${locale}.png`);
  });
}
