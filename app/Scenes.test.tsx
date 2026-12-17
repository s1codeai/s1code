import { expect, open, test } from "nsh/test";

async function closePicker(app: Awaited<ReturnType<typeof open>>) {
  if (!app.shows("id:picker-panel")) return;
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-panel", { state: "gone" });
}

for (const locale of ["en", "zh-CN"]) {
  test(`changing the selected scenario changes the next ordinary message in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 800, storage: { locale } });
    await app.waitFor("id:agent-menu");
    await app.press("id:nav-new");
    for (const [model, result] of [["profile", "capabilities"], ["tools-rich", "One command failed."]] as const) {
      const first = model === "profile";
      await app.press(first ? "id:new-agent-menu" : "id:agent-menu");
      await app.press("id:picker-open-search");
      await app.type("id:picker-search", model);
      await app.press(`id:model-${model}`);
      await closePicker(app);
      await app.type(first ? "id:new-input" : "id:composer-input", "Please check this");
      await app.press(first ? "id:new-send" : "id:send");
      await app.waitUntil(() => app.texts().some(text => text.includes(result)), { timeout: 15000 });
    }
    expect(app.texts()).toContain(locale === "en" ? "New chat" : "新对话");
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`background Details shows the running server output after settlement in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 800, storage: { locale } });
    await app.waitFor("id:agent-menu");
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "background-server");
    await app.waitFor("id:model-background-server");
    await app.press("id:model-background-server");
    await closePicker(app);
    await app.type("id:new-input", "Start the dev server");
    await app.press("id:new-send");
    await app.waitFor("id:background-work", { timeout: 15000 });
    await app.press("id:background-work");
    await app.press("id:background-work-list >> text:npm run dev");
    await app.waitFor("id:background-work-dialog >> text:Server ready");
    await app.press("id:background-work-dialog-stop");
    await app.waitFor("id:background-work-dialog", { state: "gone" });
    await app.waitFor("id:background-work", { state: "gone" });
  });

  test(`a wait only the user can end shows Needs you until it stops in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 800, storage: { locale } });
    await app.waitFor("id:agent-menu");
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "background-login");
    await app.waitFor("id:model-background-login");
    await app.press("id:model-background-login");
    await closePicker(app);
    await app.type("id:new-input", "Sign in to GitHub");
    await app.press("id:new-send");
    await app.waitFor(`id:background-user-action >> text:${zh ? "等待你操作" : "Waiting on you"}`, { timeout: 15000 });
    await app.waitFor("id:background-user-action >> text:GitHub sign-in");
    expect(app.shows("id:background-work")).toBe(false);
    const needsYou = `label:${zh ? "待你处理" : "Needs you"}`;
    await app.waitFor(needsYou);
    expect(app.texts()).not.toContain(zh ? "待你处理" : "Needs you");
    await app.press("id:background-user-action");
    await app.waitFor("id:background-work-dialog >> text:GitHub sign-in");
    await app.press("id:background-work-dialog-stop");
    await app.waitFor("id:background-user-action", { state: "gone" });
    await app.waitFor(needsYou, { state: "gone" });
  });

  test(`rich tool details in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 1000, storage: { locale, theme: "light" } });
    const capture = async (name: string) => {
      try {
        await app.screenshot(`app/shots/tools-rich-${locale}-${name}.png`);
      } catch (error) {
        if (!String(error).includes("a screenshot needs a real platform")) throw error;
      }
    };

    await app.waitFor("id:agent-menu");
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "tools-rich");
    await app.press("id:model-tools-rich");
    await closePicker(app);
    await app.type("id:new-input", "Please inspect the parser");
    await app.press("id:new-send");
    await app.waitFor("text:Tool inspection complete. One command failed.", { timeout: 15000 });
    await app.waitFor("id:worked");
    await app.waitFor("id:viewed-image-thumbnail");
    await capture("thumbnail");
    await app.press("id:worked");
    await app.waitUntil(() => app.count("id:trace-segment") === 2);
    await app.press("id:trace-segment >> nth=0");
    await app.press("id:trace-segment >> nth=1");

    const tasks = locale === "en" ? "Tasks 1/2 · Review failure" : "任务 1/2 · Review failure";
    const read = locale === "en" ? "Read parser-flow.svg" : "读取 parser-flow.svg";
    const views = [
      [`text:${tasks}`, "text:Inspect results", "tasks"],
      [`role:button[${read}]`, "id:viewed-image", "workspace-image"],
      ["text:https://example.com/parser", "text:Parser reference", "web-fetch"],
      ["text:parser documentation", "id:tool-web-results", "web-search"],
      ["text:parser preview", "id:tool-output-image", "mcp-image"],
      ["text:parser references", "text:/Two matches/", "mcp-structured"],
    ] as const;
    for (const [row, locator, shot] of views) {
      expect(app.shows(locator)).toBe(false);
      await app.press(row);
      await app.waitFor(locator);
      if (shot === "web-search") {
        expect(app.texts()).toContain("Convert a source line into a key and value.");
        expect(app.texts()).toContain(locale === "en" ? "Search result" : "搜索结果");
        const external = locale === "en" ? "Open in system browser" : "在系统浏览器中打开";
        const panel = locale === "en" ? "Open in side panel" : "在右侧面板打开";
        await app.rightClick("role:button[Parser documentation]");
        await app.waitFor(`role:menuitem[${external}]`);
        expect(app.enabled(`role:menuitem[${panel}]`)).toBe(true);
        await app.press(`role:menuitem[${external}]`);
        await app.waitUntil(() => app.openedUrls().includes("https://example.com/parser"));
        await app.waitFor(`role:menuitem[${external}]`, { state: "gone" });
      }
      await capture(shot);
      await app.press(row);
      await app.waitFor(locator, { state: "gone" });
    }
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`answer images load host files through the environment in ${locale}`, async () => {
    const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1200, height: 800, storage: { locale } });
    await app.waitFor("id:agent-menu");
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "render");
    await app.press("id:model-render");
    await closePicker(app);
    await app.type("id:new-input", "Render the samples");
    await app.press("id:new-send");
    await app.waitFor("id:markdown-image", { timeout: 15000 });
    await app.waitFor("text:Missing preview");
    expect(app.count("id:markdown-image")).toBe(1);
    await app.press("id:markdown-image-open");
    await app.waitFor("id:markdown-image-preview");
    await app.press("id:dialog-close");
    await app.waitFor("id:markdown-image-preview", { state: "gone" });
  });
}

for (const locale of ["en", "zh-CN"]) {
  test(`a running composer queues a draft and can steer with the alternate shortcut in ${locale}`, async () => {
    const zh = locale === "zh-CN";
    const app = await open("./App.tsx", {
      reducedMotion: true, platform: "macos", width: 1200, height: 800,
      storage: { locale, prefs: JSON.stringify({ sendKey: zh ? "mod-enter" : "enter" }) },
    });
    await app.waitFor("id:agent-menu");
    await app.press("id:nav-new");
    await app.press("id:new-agent-menu");
    await app.press("id:picker-open-search");
    await app.type("id:picker-search", "steer");
    await app.waitFor("id:model-steer");
    await app.press("id:model-steer");
    await closePicker(app);
    await app.type("id:new-input", "Check the composer");
    await app.press("id:new-send");
    await app.waitFor("text:Send a follow-up prompt to steer this turn.", { timeout: 10000 });
    await app.waitFor("id:stop");
    if (zh) await app.paste("id:composer-input", { files: ["app/fixtures/shot.png"] });
    else await app.type("id:composer-input", "Review later");
    await app.waitFor(zh ? "role:button[排队发送]" : "role:button[Queue message]");
    expect(app.shows("id:stop")).toBe(false);
    await app.press("id:send");
    await app.waitFor(zh ? "id:queued-message >> label:shot.png" : "id:queued-message >> text:Review later");
    expect(app.count("id:queued-message")).toBe(1);
    await app.waitFor("id:stop");
    await app.type("id:composer-input", "Do this first");
    await app.waitFor("id:send");
    await app.keyboard.press(zh ? "mod+shift+enter" : "mod+enter");
    await app.waitFor("text:Following the updated request: Do this first", { timeout: 10000 });
    await app.waitFor("id:queued-message", { state: "gone" });
    await app.waitFor("id:stop");
    await app.press("id:stop");
    await app.waitFor("id:stop", { state: "gone" });
  });
}
