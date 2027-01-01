import { expect, open, test, type App } from "nsh/test";
import { appReady, missingKeys, wide } from "./LiveTestKit";

const words = {
  en: {
    new: "New project", changed: "Goal changed to: A faster start", tooLong: "A goal can be up to 300 characters",
    hint: "Only the main chat sees it. It checks every result against it",
  },
  "zh-CN": {
    new: "新项目", changed: "目标改成了：A faster start", tooLong: "目标最多 300 个字",
    hint: "只有主对话看得到，每个结果都拿它对照",
  },
} as const;

async function pick(app: App, scenario: string) {
  await app.press("id:new-workstream-model");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", scenario);
  await app.press(`id:model-${scenario}`);
  if (!app.shows("id:picker-panel")) return;
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-panel", { state: "gone" });
}

async function create(app: App, name: string, scenario: string) {
  await app.waitFor("id:new-workstream");
  expect(app.shows("id:new-workstream-fallback")).toBe(false);
  expect(app.shows("id:new-workstream-goal")).toBe(true);
  await app.type("id:new-workstream-name", name);
  await pick(app, scenario);
  await app.press("id:new-workstream-create");
  await app.waitFor("id:workstream-pill", { timeout: 15000 });
}

for (const locale of ["en", "zh-CN"] as const) {
  const say = words[locale];

  test(`a new project opens with a question on the side of its tasks and keeps the answer as its goal in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale } });
    await appReady(app);
    await app.keyboard.press("mod+k");
    await app.waitFor("id:search-dialog");
    await app.type("id:search-command", say.new);
    await app.waitFor(`id:search-dialog >> text:${say.new}`);
    await app.keyboard.press("enter");
    await create(app, "Opening", "opening");
    await app.waitFor("id:project-tasks");
    await app.waitFor("id:ask-card", { timeout: 15000 });
    expect(app.shows("id:project-goal")).toBe(false);
    await app.waitUntil(() => app.enabled("id:ask-card >> text:A faster start"));
    await app.press("id:ask-card >> text:A faster start");
    await app.waitFor(`id:goal-saved >> text:${say.changed}`, { timeout: 15000 });
    await app.waitFor("id:project-goal >> text:A faster start");

    await app.rightClick("id:workstream-pill");
    await app.press("id:workstream-menu-settings");
    await app.waitFor("id:project-goal-field");
    expect(app.texts()).toContain(say.hint);
    await app.type("id:project-goal-field", "x".repeat(301));
    await app.keyboard.press("enter");
    await app.waitUntil(() => app.accessibility("id:project-goal-field")?.description === say.tooLong);
    await app.clear("id:project-goal-field");
    await app.keyboard.press("enter");
    await app.waitFor("id:project-goal", { state: "gone" });
    expect(missingKeys(app.texts())).toEqual([]);
  });
}

test("a task that changed nothing says in Chinese that nobody else checked it", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...wide, storage: { locale: "zh-CN" } });
  await appReady(app);
  await app.keyboard.press("mod+k");
  await app.waitFor("id:search-dialog");
  await app.type("id:search-command", words["zh-CN"].new);
  await app.waitFor(`id:search-dialog >> text:${words["zh-CN"].new}`);
  await app.keyboard.press("enter");
  await create(app, "Icons", "tasks");
  await app.type("id:composer-input", "Fix what people trip over every day");
  await app.press("id:send");
  await app.press("text:A new app icon");
  await app.press("id:task-start");
  await app.waitFor(`id:task-check-alone >> text:做到了，没有另外复查`, { timeout: 60000 });
}, 90000);
