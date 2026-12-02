import { expect, open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`changing the selected scenario changes the next ordinary message in ${locale}`, async () => {
    const app = await open("./App.tsx", { width: 1200, height: 800, storage: { locale } });
    await app.waitFor("id:agent-menu");
    await app.press("id:nav-new");
    for (const [model, result] of [["profile", "capabilities"], ["tools-rich", "One command failed."]] as const) {
      const first = model === "profile";
      await app.press(first ? "id:new-agent-menu" : "id:agent-menu");
      await app.type("id:picker-search", model);
      await app.press(`id:model-${model}`);
      await app.type(first ? "id:new-input" : "id:composer-input", "Please check this");
      await app.press(first ? "id:new-send" : "id:send");
      await app.waitUntil(() => app.texts().some(text => text.includes(result)), { timeout: 15000 });
    }
    expect(app.texts()).toContain(locale === "en" ? "New Chat" : "新对话");
  });
}
