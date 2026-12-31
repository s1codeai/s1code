import { expect, open, test } from "nsh/test";

test("the mention popup leaves the conversation in place", async () => {
  const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1180, height: 800, storage: {} });
  await app.waitFor("text:Worked for", { timeout: 10000 });
  const conversation = app.layout("id:conversation");
  await app.screenshot("app/shots/composer-01-empty.png");
  await app.type("id:composer-input", "@tools-rich");
  await app.waitFor("id:mention-model:fake/tools-rich");
  expect(app.layout("id:conversation")).toEqual(conversation);
  await app.screenshot("app/shots/composer-02-mention.png");
}, 60000);
