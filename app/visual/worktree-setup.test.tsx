import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`cancel worktree creation and continue locally in ${locale}`, async () => {
    const app = await open("../App.tsx", { width: 1160, height: 840, storage: { locale } });
    await app.press("id:nav-new");
    await app.waitFor("id:new-worktree-mode");
    await app.press("id:new-worktree-mode");
    await app.press("id:new-mode-worktree");
    await app.type("id:new-input", `Provision checkout ${locale}`);
    await app.press("id:new-send");
    await app.waitFor("id:setup-cancel", { timeout: 20000 });
    await app.waitFor(locale === "en" ? "text:Creating worktree…" : "text:正在创建 Worktree…");
    await app.screenshot(`app/shots/worktree-creating-${locale}.png`);
    await app.press("id:setup-cancel");
    await app.waitFor("id:setup-retry", { timeout: 20000 });
    await app.screenshot(`app/shots/worktree-cancelled-${locale}.png`);
    await app.press("id:setup-local");
    await app.waitFor("id:worktree-setup", { state: "gone" });
    await app.waitFor(`text:Provision checkout ${locale}`);
  });
}
