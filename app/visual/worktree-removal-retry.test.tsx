import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`an incomplete removal offers a retry in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 920, storage: { locale, "details-card": "1" } });
    await app.waitFor("id:thread-title", { timeout: 20000 });
    await app.rightClick("id:thread-title");
    if (app.shows("id:thread-menu-move-worktree")) {
      await app.press("id:thread-menu-move-worktree");
      await app.waitFor("id:confirm-dialog");
      await app.press("id:confirm-accept");
      await app.waitUntil(() => app.texts().some((text) => text.startsWith("s1code/")));
    } else {
      await app.keyboard.press("escape");
    }
    await app.press("id:nav-settings");
    await app.press("id:settings-nav-worktrees");
    await app.press("id:worktree-list-open");
    await app.waitFor("id:settings-managed-worktrees");
    await app.waitUntil(() => app.texts().some((text) => text.includes("/worktrees/sandbox/")));
    const path = app.texts().find((text) => text.includes("/worktrees/sandbox/"));
    const remove = `id:remove-worktree-${path}`;
    const retry = `id:retry-worktree-${path}`;
    await app.waitUntil(() => app.shows(remove) || app.shows(retry));
    if (app.shows(remove)) {
      await app.press(remove);
      await app.waitFor("id:confirm-dialog");
      await app.press("id:confirm-accept");
    }
    await app.waitFor(retry);
    expect(app.enabled(retry)).toBe(true);
    await app.screenshot(`app/shots/worktree-removal-retry-${locale}.png`);
  });
}
