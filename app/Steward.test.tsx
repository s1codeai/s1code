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
  await app.waitFor("id:thread-title >> text:fix parser", { timeout: 10000 });
  await app.press("id:toggle-details");
  await app.waitFor("id:details-steward");
  expect(app.texts()).toContain("Project steward");
  expect(app.texts()).toContain("Off");

  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "Ask steward");
  await app.waitFor("id:search-dialog >> text:Ask steward");
  await app.keyboard.press("enter");
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.waitFor("id:sidebar >> text:sandbox Steward", { timeout: 10000 });
  await app.waitFor("id:steward-status-bar");
  await app.waitFor("id:steward-onboarding-card");
  expect(app.texts()).toContain("Set up Project Steward");
  expect(app.texts()).toContain("Daily wrap-up");
  expect(app.texts()).toContain("Conflict guard");
  expect(app.texts()).toContain("Silent cleanup");

  await app.press("id:steward-status-edit");
  await app.waitFor("id:steward-dialog");
  await app.waitFor("id:steward-config-section", { state: "gone" });

  await app.type("id:steward-dialog-instruction", "Watch uncommitted work and report daily at 18:00");
  await app.press("id:steward-dialog-parse");
  await app.waitFor("id:steward-dialog-preview", { timeout: 10000 });
  await app.waitFor("id:steward-dialog-cat-uncommittedThreads");
  await app.waitFor("id:steward-dialog-schedule >> text:Daily 18:00");
  await app.waitFor("id:steward-dialog-preview >> text:Parsed with local rules");
  await app.press("id:steward-dialog-apply");
  await app.waitFor("id:steward-dialog-status >> text:Quiet", { timeout: 10000 });

  await app.press("id:steward-config-toggle");
  await app.waitFor("id:steward-config-section");
  await app.waitUntil(() => (app.value("id:steward-soul-editor") ?? "").includes("Watch uncommitted work and report daily at 18:00"));
  await app.press("id:steward-memory-tab-memory");
  await app.type("id:steward-memory-editor", "Keep branches tidy.");
  await app.press("id:steward-memory-save");
  await app.waitUntil(() => app.enabled("id:steward-memory-save"), { timeout: 10000 });
  await app.press("id:steward-config-toggle");
  await app.waitFor("id:steward-config-section", { state: "gone" });

  await app.press("id:steward-dialog-preset-silentCleanup");
  await app.waitFor("id:steward-dialog-preview");
  await app.waitFor("id:steward-dialog-schedule >> text:Silent monitoring");
  await app.waitFor("id:steward-dialog-auto-approve >> text:Auto-approve: 3 rules");

  await app.press("id:steward-dialog-preset-dailyWrapUp");
  await app.waitFor("id:steward-dialog-schedule >> text:Daily 18:00");
  await app.press("id:steward-dialog-cat-localHealth");
  await app.press("id:steward-dialog-apply");
  await app.waitFor("id:steward-dialog-preview", { state: "gone" });

  await app.press("id:steward-run-patrol");
  await app.waitFor("id:steward-dialog >> text:Delete merged branch merged-cleanup-a", { timeout: 10000 });
  await app.waitFor("id:steward-dialog >> text:Delete merged branch merged-cleanup-b", { timeout: 10000 });
  await app.waitFor("id:steward-dialog >> text:Uncommitted work in fix parser", { timeout: 10000 });
  await app.waitFor("id:steward-dialog >> text:Agent update available: fake", { timeout: 10000 });
  expect(app.texts().some((text) => text.includes("steward digest"))).toBe(false);
  await app.waitFor("id:sidebar >> label:Open project steward");
  await app.waitFor("id:sidebar >> text:4");
  expect(missingKeys(app.texts())).toEqual([]);

  await app.waitUntil(() => app.enabled("id:steward-dialog >> text:Snooze 24h >> nth=0"), { timeout: 10000 });
  await app.press("id:steward-dialog >> text:Snooze 24h >> nth=0");
  await app.waitFor("id:steward-tab-active >> text:Active (3)", { timeout: 10000 });
  await app.waitUntil(() => app.enabled("id:steward-dialog >> text:Dismiss >> nth=0"), { timeout: 10000 });
  await app.press("id:steward-dialog >> text:Dismiss >> nth=0");
  await app.waitFor("id:steward-tab-active >> text:Active (2)", { timeout: 10000 });
  await app.waitUntil(() => app.enabled("id:steward-dialog >> text:Approve >> nth=0"), { timeout: 10000 });
  await app.press("id:steward-dialog >> text:Approve >> nth=0");
  await app.waitFor("id:steward-tab-active >> text:Active (1)", { timeout: 10000 });

  await app.press("id:steward-tab-history");
  await app.waitFor("id:steward-dialog >> text:Delete merged branch merged-cleanup-a");
  await app.waitFor("id:steward-dialog >> text:Delete merged branch merged-cleanup-b");
  await app.waitFor("id:steward-dialog >> text:Snoozed");
  await app.waitFor("id:steward-dialog >> text:Dismissed");
  await app.waitFor("id:steward-dialog >> text:Executed");

  await app.press("id:steward-send-briefing");
  await app.waitFor("text:Steward briefing", { timeout: 10000 });
  await app.press("id:dialog-close");
  await app.waitFor("id:steward-dialog", { state: "gone" });

  await app.waitFor("id:conversation >> text:Steward briefing", { timeout: 10000 });
  await app.waitFor("id:conversation >> text:Uncommitted work in fix parser", { timeout: 10000 });
  await app.waitFor("id:conversation >> text:src/parser.rs", { timeout: 10000 });
  await app.press("id:conversation >> text:Open thread");
  await app.waitFor("id:thread-title >> text:fix parser", { timeout: 10000 });
  await app.waitFor("id:steward-status-bar", { state: "gone" });
  expect(missingKeys(app.texts())).toEqual([]);
}, 60000);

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
  expect(app.texts()).toContain("1 项建议");

  await app.press("id:sidebar >> text:sandbox Steward");
  await app.waitFor("id:steward-status-bar");
  await app.waitFor("id:conversation >> text:管家简报", { timeout: 10000 });
  await app.waitFor("id:conversation >> text:fix parser 有未提交改动", { timeout: 10000 });
  await app.waitFor("id:conversation >> text:打开对话");

  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", "打开项目管家");
  await app.waitFor("id:search-dialog >> text:打开项目管家");
  await app.keyboard.press("enter");
  await app.waitFor("id:search-dialog", { state: "gone" });
  await app.waitFor("id:steward-dialog");
  await app.waitFor("id:steward-dialog-status >> text:待处理");

  await app.press("id:steward-tab-history");
  await app.waitFor("id:steward-dialog >> text:删除已合并分支 merged-cleanup-a");
  await app.waitFor("id:steward-dialog >> text:删除已合并分支 merged-cleanup-b");
  await app.waitFor("id:steward-dialog >> text:智能体可更新：fake");

  await app.press("id:steward-config-toggle");
  await app.waitFor("id:steward-config-section");
  expect(app.texts()).toContain("巡检间隔");
  expect(app.texts()).toContain("闲置阈值");
  expect(app.texts()).toContain("简报模式");
  expect(app.texts()).toContain("只读 Issue 分诊");
  expect(app.texts()).toContain("安全自动执行");
  expect(app.texts()).toContain("保存");
  expect(missingKeys(app.texts())).toEqual([]);

  await app.press("id:dialog-close");
  await app.waitFor("id:steward-dialog", { state: "gone" });
}, 60000);
