import { open, test } from "nsh/test";
import { showGitActions } from "./GitTestKit";

const texts = {
  en: { confirm: "text:Push to default branch?", unreachable: "Git could not reach the remote repository." },
  "zh-CN": { confirm: "text:推送到默认分支？", unreachable: "Git 无法访问远端仓库。" },
};

for (const locale of ["en", "zh-CN"] as const) {
  test(`pushing the default branch to an unreachable remote confirms first and then names the remote in ${locale}`, async () => {
    const text = texts[locale];
    const app = await open("../App.tsx", { reducedMotion: true, platform: "macos", width: 1280, height: 820, storage: { locale, "details-card": "1" } });
    await showGitActions(app);
    await app.waitUntil(() => app.enabled("id:changes-git-action-menu"), { timeout: 20000 });
    await app.press("id:changes-git-action-menu");
    await app.press("id:changes-git-action-push-only");
    await app.waitFor(text.confirm);
    await app.press("id:confirm-accept");
    const action = "id:changes-git-action-primary";
    await app.waitUntil(() => app.enabled(action), { timeout: 15000 });
    await app.hover(action);
    await app.waitFor(`text:${text.unreachable}`, { timeout: 15000 });
    await app.screenshot(`app/shots/git-push-unknown-default-${locale}.png`);
  });
}
