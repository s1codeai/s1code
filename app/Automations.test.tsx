import { expect, open, test } from "nsh/test";

const wide = { width: 1200, height: 820 };

function missingKeys(texts: string[]): string[] {
  return texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."));
}

for (const locale of ["en", "zh-CN"] as const) {
  test(`automations appear in DetailsCard, ThreadMenu, search, and Settings in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", { ...wide, platform: "macos", storage: { locale, "details-card": "0" } });
    await app.waitFor("id:worked", { timeout: 15000 });

    await app.press("id:toggle-details");
    await app.waitFor("id:details-automations");
    expect(app.shows("id:details-automations >> text:Check parser regressions")).toBe(true);
    expect(app.shows("id:details-automations >> text:Morning triage")).toBe(false);
    expect(missingKeys(app.texts())).toEqual([]);

    await app.press("id:details-automations >> text:Check parser regressions");
    await app.waitFor("id:settings-page-automations");
    await app.waitFor("id:automations-thread-filter");
    expect(app.texts()).toContain(zh ? "按对话筛选：fix parser" : "Filtered by chat: fix parser");
    expect(app.shows("id:settings-page-automations >> text:Check parser regressions")).toBe(true);
    expect(app.shows("id:settings-page-automations >> text:Morning triage")).toBe(false);
    expect(missingKeys(app.texts())).toEqual([]);

    await app.press("id:automations-show-all");
    await app.waitFor("id:automations-thread-filter", { state: "gone" });
    await app.waitFor("id:settings-page-automations >> text:Morning triage");
    expect(app.texts()).toContain(zh ? "每15 分钟 · sandbox" : "Every 15m · sandbox");
    expect(app.texts()).toContain(zh ? "周一、周三、周五 09:30 · sandbox" : "Mon, Wed, Fri at 09:30 · sandbox");

    await app.type("id:settings-search", "Morning triage");
    await app.waitFor("id:settings-results >> text:Morning triage");
    await app.press("id:settings-results >> text:Morning triage");
    await app.waitFor("id:settings-page-automations");
    await app.press("id:settings-back");
    await app.waitFor("id:settings", { state: "gone" });

    await app.rightClick("id:sidebar >> text:fix parser");
    await app.waitFor("id:thread-menu-automations");
    await app.press("id:thread-menu-automations");
    await app.waitFor("id:settings-page-automations");
    await app.waitFor("id:automations-thread-filter");
    await app.press("id:settings-back");
    await app.waitFor("id:settings", { state: "gone" });

    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", zh ? "定时任务" : "Automations");
    await app.waitFor(zh ? "id:search-dialog >> text:定时任务" : "id:search-dialog >> text:Automations");
    await app.keyboard.press("enter");
    await app.waitFor("id:settings-page-automations");
    await app.waitFor("id:settings-page-automations >> text:Morning triage");
    expect(missingKeys(app.texts())).toEqual([]);
  }, 45000);
}

test("automations support pause/resume, run now, and delete with confirmation to empty state", async () => {
  const app = await open("./App.tsx", { ...wide, platform: "macos", storage: { locale: "en" } });
  await app.waitFor("id:worked", { timeout: 15000 });
  await app.press("id:nav-settings");
  await app.press("id:settings-nav-automations");
  await app.waitFor("id:settings-page-automations >> text:Check parser regressions");

  const parserRow = "id:automation-title-check-parser-regressions";
  const triageRow = "id:automation-title-morning-triage";

  await app.press(`${parserRow} >> label:Pause`);
  await app.waitFor(`${parserRow} >> text:Next run: Paused`);
  await app.press(`${parserRow} >> label:Resume`);
  await app.waitFor(`${parserRow} >> text:Next run: Paused`, { state: "gone" });

  await app.press(`${parserRow} >> label:Run now`);
  await app.waitFor("id:toast >> text:Automation started", { timeout: 15000 });
  await app.waitUntil(() => app.texts().some((text) => text.startsWith("Succeeded · ")), { timeout: 20000 });

  await app.press(`${parserRow} >> label:Delete`);
  await app.waitFor("id:confirm-dialog");
  await app.press("id:confirm-cancel");
  await app.waitFor("id:confirm-dialog", { state: "gone" });
  expect(app.shows("id:settings-page-automations >> text:Check parser regressions")).toBe(true);

  await app.press(`${parserRow} >> label:Delete`);
  await app.waitFor("id:confirm-dialog");
  await app.press("id:confirm-accept");
  await app.waitFor("id:settings-page-automations >> text:Check parser regressions", { state: "gone" });

  await app.press(`${triageRow} >> label:Delete`);
  await app.waitFor("id:confirm-dialog");
  await app.press("id:confirm-accept");
  await app.waitFor("id:automations-empty");
  expect(app.texts()).toContain("No automations yet");
}, 45000);
