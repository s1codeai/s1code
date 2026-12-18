import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`cancel worktree creation and continue locally in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1160, height: 840, storage: { locale } });
    await app.press("id:nav-new");
    await app.waitFor("id:new-worktree-toggle");
    await app.press("id:new-worktree-toggle");
    await app.waitUntil(() => app.accessibility("id:new-worktree-toggle")?.pressed === "true");
    const prompt = `Provision checkout ${locale} and investigate the parser regression in escaped strings`;
    await app.type("id:new-input", prompt);
    await app.press("id:new-send");
    await app.waitFor("id:setup-cancel", { timeout: 20000 });
    await app.waitFor(locale === "en" ? "text:Creating worktree…" : "text:正在创建 Worktree…");
    await app.waitFor(`id:conversation >> text:${prompt}`);
    await app.waitFor("id:thread-title >> text:Generated Title");
    expect(app.count("id:conversation >> id:pending-user-message")).toBe(1);
    await app.screenshot(`app/shots/worktree-creating-${locale}.png`);
    await app.press("id:setup-cancel");
    await app.waitFor("id:setup-retry", { timeout: 20000 });
    const chosen = `Parser regression ${locale}`;
    await app.rightClick("id:thread-title");
    await app.waitFor("id:thread-menu-rename");
    await app.press("id:thread-menu-rename");
    await app.waitFor("id:thread-title-input");
    await app.type("id:thread-title-input", chosen);
    await app.keyboard.press("enter");
    await app.waitFor(`id:sidebar >> text:${chosen}`);
    await app.press("id:sidebar >> text:setup");
    await app.waitFor("id:setup-retry", { state: "gone" });
    await app.press(`id:sidebar >> text:${chosen}`);
    await app.waitFor("id:setup-retry");
    await app.waitFor(`id:conversation >> text:${prompt}`);
    expect(app.count("id:conversation >> id:pending-user-message")).toBe(1);
    await app.screenshot(`app/shots/worktree-cancelled-${locale}.png`);
    await app.press("id:setup-local");
    await app.waitFor("id:worktree-setup", { state: "gone" });
    await app.waitFor("id:pending-user-message", { state: "gone" });
    await app.waitFor(`id:thread-title >> text:${chosen}`);
    await app.waitFor(`id:conversation >> text:${prompt}`);
    expect(app.count(`id:conversation >> text:${prompt}`)).toBe(1);
  });
}
