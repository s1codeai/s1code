import { expect, open, test } from "nsh/test";

function missingKeys(texts: string[]): string[] {
  return texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."));
}

test("project steward flows work end-to-end in en", async () => {
  const app = await open("./App.tsx", {
    width: 1280,
    height: 820,
    storage: { locale: "en" },
  });

  await app.waitFor("id:sidebar >> text:sandbox", { timeout: 20000 });
  await app.press("id:toggle-details");
  await app.waitFor("id:details-steward");
  expect(app.texts()).toContain("Project steward");
  expect(app.texts()).toContain("Off");

  await app.press("id:details-steward");
  await app.waitFor("id:steward-dialog");
  await app.press("id:steward-enabled-switch");
  await app.waitFor("id:steward-dialog-status >> text:Idle", { timeout: 10000 });

  await app.press("id:steward-run-patrol");
  await app.waitFor("id:steward-dialog >> text:Delete merged branch merged-cleanup-a", { timeout: 10000 });
  await app.waitFor("id:steward-dialog >> text:Delete merged branch merged-cleanup-b", { timeout: 10000 });
  await app.waitFor("id:steward-dialog >> text:Agent update available: fake", { timeout: 10000 });
  await app.waitFor("text:sandbox steward digest", { timeout: 10000 });
  await app.waitFor("id:sidebar >> label:Open project steward");
  await app.waitUntil(() => app.enabled("id:steward-dialog >> text:Snooze 24h >> nth=0"), { timeout: 10000 });
  expect(missingKeys(app.texts())).toEqual([]);

  await app.press("id:steward-dialog >> text:Snooze 24h >> nth=0");
  await app.waitFor("id:steward-tab-active >> text:Active (2)", { timeout: 10000 });
  await app.waitUntil(() => app.enabled("id:steward-dialog >> text:Dismiss >> nth=0"), { timeout: 10000 });
  await app.press("id:steward-dialog >> text:Dismiss >> nth=0");
  await app.waitFor("id:steward-tab-active >> text:Active (1)", { timeout: 10000 });
  await app.waitUntil(() => app.enabled("id:steward-dialog >> text:Approve >> nth=0"), { timeout: 10000 });
  await app.press("id:steward-dialog >> text:Approve >> nth=0");
  await app.waitFor("id:steward-proposals-empty", { timeout: 10000 });
  await app.waitUntil(() => app.enabled("id:steward-config-toggle"), { timeout: 10000 });

  await app.press("id:steward-tab-history");
  await app.waitFor("id:steward-dialog >> text:Delete merged branch merged-cleanup-a");
  await app.waitFor("id:steward-dialog >> text:Delete merged branch merged-cleanup-b");
  await app.waitFor("id:steward-dialog >> text:Snoozed");
  await app.waitFor("id:steward-dialog >> text:Dismissed");
  await app.waitFor("id:steward-dialog >> text:Executed");

  await app.press("id:steward-config-toggle");
  await app.waitFor("id:steward-config-section");
  await app.type("id:steward-memory-editor", "Keep branches tidy.");
  await app.press("id:steward-memory-save");

  await app.press("id:dialog-close");
  await app.waitFor("id:steward-dialog", { state: "gone" });

  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "Ask steward");
  await app.waitFor("id:search-dialog >> text:Ask steward");
  await app.keyboard.press("enter");
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.waitFor("id:sidebar >> text:sandbox Steward", { timeout: 10000 });
  await app.waitFor("id:sidebar >> label:Project steward");
  expect(missingKeys(app.texts())).toEqual([]);
}, 45000);

test("project steward UI renders localized zh-CN labels cleanly", async () => {
  const app = await open("./App.tsx", {
    width: 1280,
    height: 820,
    storage: { locale: "zh-CN" },
  });

  await app.waitFor("id:sidebar >> text:sandbox", { timeout: 20000 });
  await app.waitFor("id:sidebar >> label:打开项目管家");
  await app.waitFor("id:sidebar >> label:项目管家");

  await app.press("id:toggle-details");
  await app.waitFor("id:details-steward");
  expect(app.texts()).toContain("项目管家");
  expect(app.texts()).toContain("空闲");

  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "打开项目管家");
  await app.waitFor("id:search-dialog >> text:打开项目管家");
  await app.keyboard.press("enter");
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.waitFor("id:steward-dialog");
  await app.waitFor("id:steward-dialog-status >> text:空闲");

  await app.press("id:steward-tab-history");
  await app.waitFor("id:steward-dialog >> text:删除已合并分支 merged-cleanup-a");
  await app.waitFor("id:steward-dialog >> text:删除已合并分支 merged-cleanup-b");
  await app.waitFor("id:steward-dialog >> text:智能体可更新：fake");

  await app.press("id:steward-config-toggle");
  await app.waitFor("id:steward-config-section");
  expect(app.texts()).toContain("巡检间隔");
  expect(app.texts()).toContain("只读 Issue 分诊");
  expect(app.texts()).toContain("安全自动执行");
  expect(app.texts()).toContain("保存");
  expect(missingKeys(app.texts())).toEqual([]);

  await app.press("id:dialog-close");
  await app.waitFor("id:steward-dialog", { state: "gone" });
}, 45000);
