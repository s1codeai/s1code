import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`worktree location saves and resets in ${locale}`, async () => {
    const app = await open("../App.tsx", { width: 1200, height: 860, storage: { locale } });
    await app.waitFor("id:worked", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-workspaces");
    await app.waitFor("id:worktrees-location");
    expect(app.shows(locale === "en" ? "text:Worktree location" : "text:Worktree 存放位置")).toBe(true);
    expect(app.shows("id:worktrees-location-reset")).toBe(false);
    await app.type("id:worktrees-location", "/tmp");
    await app.keyboard.press("enter");
    await app.waitFor("id:worktrees-location-reset");
    await app.waitFor(locale === "en" ? "text:Setting saved" : "text:设置已保存");
    await app.screenshot(`app/shots/worktree-location-${locale}.png`);
    await app.press("id:worktrees-location-reset");
    await app.waitFor("id:worktrees-location-reset", { state: "gone" });
    await app.type("id:worktrees-location", "relative");
    await app.keyboard.press("enter");
    await app.waitFor(locale === "en"
      ? "text:Enter an absolute path or a path starting with ~/, not a filesystem root."
      : "text:请输入绝对路径或以 ~/ 开头的路径，且不能是文件系统根目录。");
    expect(app.shows("id:worktrees-location-reset")).toBe(false);
  });
}
