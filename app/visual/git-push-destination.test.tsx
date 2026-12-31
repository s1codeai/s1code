import { open, test } from "nsh/test";
import { showGitActions } from "./GitTestKit";

for (const locale of ["en", "zh-CN"]) {
  test(`push names the differing upstream before writing to it in ${locale}`, async () => {
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale, "details-card": "1" } });
    await showGitActions(app);
    await app.waitUntil(() => app.enabled("id:changes-git-action-menu"), { timeout: 20000 });
    await app.screenshot(`app/shots/git-push-destination-before-${locale}.png`);
    await app.press("id:changes-git-action-menu");
    await app.press("id:changes-git-action-push-only");
    await app.waitFor("id:confirm-dialog");
    await app.waitUntil(() => app.texts().some((text) => text.includes("trunk → origin/release")));
    await app.screenshot(`app/shots/git-push-destination-${locale}.png`);
    await app.keyboard.press("escape");
    await app.waitFor("id:confirm-dialog", { state: "gone" });
  });
}
