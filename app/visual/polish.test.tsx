import { open, test } from "nsh/test";

const shots = "app/shots/polish";

type App = Awaited<ReturnType<typeof open>>;

async function capture(app: App, name: string): Promise<boolean> {
  try {
    await app.screenshot(`${shots}-${name}.png`);
    return true;
  } catch (error) {
    console.log(`[polish] screenshot ${name} failed: ${String(error)}`);
    return false;
  }
}

test("polished chat ui against an isolated daemon", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale: "en" } });
  if (!(await capture(app, "00-launch"))) return;
  await app.waitFor("id:sidebar", { timeout: 20000 });
  await app.wait(1500);
  if (!app.shows("text:polish-alpha") || !app.shows("text:polish-beta")) {
    console.log("[polish] not the isolated daemon, stopping before any change");
    return;
  }
  await capture(app, "01-conversation");
  await app.hover("id:nav-settings");
  await app.waitFor("id:hint-text >> text:Settings");
  await capture(app, "02-settings-tooltip");
  await app.hover("id:sidebar >> text:Explain the retry logic in the HTTP client");
  await app.waitFor("id:hint-text >> text:Explain the retry logic in the HTTP client");
  await capture(app, "03-row-hover");
  await app.rightClick("id:sidebar >> text:Explain the retry logic in the HTTP client");
  await app.wait(400);
  await capture(app, "04-row-menu");
  await app.press("id:thread-menu-pin");
  await app.wait(600);
  await capture(app, "05-pinned");
  await app.press("id:sidebar-options");
  await app.wait(400);
  await capture(app, "06-options");
  await app.hover("id:sidebar-status");
  await app.wait(500);
  await capture(app, "07-options-status");
  await app.keyboard.press("escape");
  await app.keyboard.press("escape");
  await app.wait(300);
  await app.press("id:sidebar >> text:Fix the flaky parser test");
  await app.wait(800);
  await app.type("id:composer-input", "Now also cover the empty-value case");
  await app.press("id:send");
  await app.wait(2500);
  if (app.shows("id:approval-once")) {
    await app.press("id:approval-once");
    await app.wait(2500);
  }
  await app.wait(2000);
  await capture(app, "08-two-turns");
  await app.hover("id:worked >> nth=0");
  await app.wait(400);
  await capture(app, "08b-worked-hover");
  await app.hover("id:nav-rail >> role:button >> nth=0");
  await app.waitFor("id:hint-text");
  await capture(app, "09-nav-rail-hover");
  await app.press("id:agent-menu");
  await app.wait(500);
  await capture(app, "10-model-picker");
  await app.keyboard.press("escape");
  await app.wait(300);
  await app.type("id:composer-input", "Walk through the parser module and list every place where whitespace handling differs between keys and values, then propose a single helper that both paths can share, with tests for tabs, trailing spaces and quoted values.");
  await app.wait(300);
  await capture(app, "11-composer-multiline");
  await app.press("id:nav-new");
  await app.wait(800);
  await capture(app, "12-new-chat");
  await app.setColorScheme("dark");
  await app.wait(500);
  await capture(app, "13-new-chat-dark");
  await app.press("id:sidebar >> text:Fix the flaky parser test");
  await app.wait(800);
  await capture(app, "14-conversation-dark");
  await app.setColorScheme("light");
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.type("id:picker-search", "delegate");
  await app.waitFor("id:model-delegate");
  await app.press("id:model-delegate");
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-search", { state: "gone" });
  await app.type("id:new-input", "Delegate the review");
  await app.waitUntil(() => app.enabled("id:new-send"));
  await app.press("id:new-send");
  await app.waitFor("id:sidebar >> text:Sandbox approvals", { timeout: 15000 });
  await app.wait(1500);
  await capture(app, "15-subagents");
  await app.hover("id:sidebar >> text:Sandbox questions");
  await app.waitFor("id:hint-text >> text:Sandbox questions");
  await capture(app, "16-subagent-tooltip");
  await app.hover("id:sidebar >> text:Delegate the review");
  await app.wait(300);
  await capture(app, "17-parent-hover");
  await app.press("label:Collapse subagents");
  await app.hover("id:nav-settings");
  await app.wait(400);
  await capture(app, "18-folded");
  await app.setColorScheme("dark");
  await app.wait(400);
  await capture(app, "19-folded-dark");
  await app.hover("id:sidebar >> text:Delegate the review");
  await app.press("label:Expand subagents");
  await app.hover("id:nav-settings");
  await app.wait(400);
  await capture(app, "20-subagents-dark");
  await app.setColorScheme("light");
  for (let round = 0; round < 24 && app.shows("id:approval-once"); round++) {
    await app.press("id:approval-once");
    await app.wait(1500);
  }
  await capture(app, "21-subagent-marks");
}, 240000);
