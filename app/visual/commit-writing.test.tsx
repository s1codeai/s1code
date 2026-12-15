import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`commit writing settings in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 760, storage: { locale } });
    await app.setColorScheme("light");
    await app.waitFor("id:sidebar", { timeout: 20000 });
    await app.press("id:nav-settings");
    await app.waitFor("id:settings-search");
    await app.type("id:settings-search", locale === "en" ? "Commit writing" : "提交写作");
    await app.waitFor("id:settings-result-settings.commit.style");
    await app.press("id:settings-result-settings.commit.style");
    await app.waitFor("id:settings-page-source-control");
    await app.waitFor("id:settings-source-control-github");
    await app.screenshot(`app/shots/commit-writing-after-${locale}.png`);

    await app.press("id:setting-commit-style");
    await app.press("id:setting-commit-style-custom");
    const instructions = "Summarize the user-visible change.";
    await app.waitFor("id:setting-commit-custom-instructions");
    await app.type("id:setting-commit-custom-instructions", instructions);
    await app.press("id:settings-writing-advanced");
    await app.press("id:setting-commit-text-model");
    await app.press("id:picker-open-search");
    await app.waitFor("id:model-import-stream");
    await app.press("id:model-import-stream");
    await app.waitFor("id:settings-row-settings.commit.textModel-reset");
    expect(app.shows("id:picker-panel")).toBe(true);
    await app.keyboard.press("escape");
    await app.waitFor("id:picker-panel", { state: "gone" });
    await app.press("id:setting-commit-writer-model");
    await app.press("id:picker-open-search");
    await app.waitFor("id:model-parser-guardrails");
    await app.press("id:model-parser-guardrails");
    await app.waitFor("id:settings-row-settings.commit.writerModel-reset");
    await app.keyboard.press("escape");
    await app.waitFor("id:picker-panel", { state: "gone" });
    expect(app.value("id:setting-commit-custom-instructions")).toBe(instructions);
    for (const theme of ["light", "dark"] as const) {
      await app.setColorScheme(theme);
      await app.screenshot(`app/shots/commit-writing-custom-${locale}-${theme}.png`);
    }

    await app.press("id:settings-row-settings.commit.writerModel-reset");
    await app.waitFor("id:settings-row-settings.commit.writerModel-reset", { state: "gone" });
    await app.press("id:settings-row-settings.commit.textModel-reset");
    await app.waitFor("id:settings-row-settings.commit.textModel-reset", { state: "gone" });
    await app.press("id:settings-row-settings.commit.style-reset");
    await app.waitFor("id:setting-commit-custom-instructions", { state: "gone" });
    await app.press("id:settings-back");
    await app.waitFor("id:settings", { state: "gone" });
    await app.keyboard.press("mod+k");
    await app.type("id:search-command", locale === "en" ? "Source control" : "源码托管");
    await app.keyboard.press("enter");
    await app.waitFor("id:settings-source-control-git");
    await app.waitFor("id:setting-commit-style");
  }, 60000);
}
