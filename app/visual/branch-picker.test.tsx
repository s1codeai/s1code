import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`switch and create branches in ${locale}`, async () => {
    const english = locale === "en";
    const app = await open("../App.tsx", { reducedMotion: true,
      platform: "macos",
      width: english ? 1280 : 860,
      height: english ? 800 : 760,
      storage: { locale, theme: "light", "details-card": "1" },
    });
    await app.waitFor("id:composer-branch-picker");
    if (!app.shows("id:composer-branch-picker >> text:main")) {
      await app.press("id:composer-branch-picker");
      await app.press("id:branch-picker-ref-main");
    }
    await app.waitFor("id:composer-branch-picker >> text:main");
    await app.press("id:details-checkout-options");
    await app.waitFor("id:details-location-copy");
    await app.waitFor("id:checkout-copy-branch");
    await app.keyboard.press("escape");
    await app.waitFor("id:details-location-copy", { state: "gone" });
    await app.screenshot(`app/shots/branch-picker-after-${locale}.png`);

    await app.press("id:composer-branch-picker");
    await app.waitFor("id:branch-picker-ref-alternate");
    expect(app.shows("id:branch-picker-popover")).toBe(true);
    expect(app.shows("id:branch-picker-dialog")).toBe(false);
    await app.screenshot(`app/shots/branch-picker-open-details-${locale}.png`);
    await app.press("id:branch-picker-ref-alternate");
    await app.waitFor("id:branch-picker-popover", { state: "gone" });
    await app.waitFor("id:composer-branch-picker >> text:alternate");

    await app.press("id:composer-branch-picker");
    await app.waitFor("id:branch-picker-ref-alternate");
    await app.waitFor("id:branch-picker-refresh");
    expect(app.shows("id:branch-picker-popover")).toBe(true);
    await app.waitFor(`id:branch-picker-ref-alternate >> text:${english ? "current" : "当前"}`);
    await app.screenshot(`app/shots/branch-picker-open-${locale}.png`);
    await app.type("id:branch-picker-commands", "invalid..ref");
    await app.waitFor(english ? "text:This branch name is invalid." : "text:此分支名称无效。");
    expect(app.shows("id:branch-picker-create")).toBe(false);
    await app.clear("id:branch-picker-commands");
    const suffix = english ? "en" : "zh";
    const newBranch = `feature-demo-${suffix}`;
    await app.type("id:branch-picker-commands", `feature demo ${suffix}`);
    await app.waitFor("id:branch-picker-create");
    expect(app.texts().some((text) => text.includes(newBranch))).toBe(true);
    if (english) await app.screenshot("app/shots/branch-picker-query-en.png");
    await app.press("id:branch-picker-create");
    await app.waitFor(`id:composer-branch-picker >> text:${newBranch}`);

    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    const switchBranch = english ? "Switch branch" : "切换分支";
    await app.type("id:search-command", switchBranch);
    await app.waitFor(`id:search-dialog >> text:${switchBranch}`);
    await app.press(`id:search-dialog >> text:${switchBranch}`);
    await app.waitFor("id:branch-picker-dialog");
    await app.waitFor("id:branch-picker-ref-main");
    await app.press("id:branch-picker-ref-main");
    await app.waitFor("id:composer-branch-picker >> text:main");

    await app.rightClick("id:thread-title");
    await app.waitFor("id:thread-menu-switch-branch");
    await app.press("id:thread-menu-switch-branch");
    await app.waitFor("id:branch-picker-ref-alternate");
    await app.rightClick("id:branch-picker-ref-alternate");
    await app.waitFor("id:branch-picker-copy");
  }, 60000);
}
