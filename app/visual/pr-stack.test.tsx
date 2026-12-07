import { open, test } from "nsh/test";

for (const locale of ["en", "zh-CN"]) {
  test(`the pull request panel shows its native stack in ${locale}`, async () => {
    const app = await open("../App.tsx", {
      width: 1280, height: 800, platform: "macos", reducedMotion: true,
      storage: { locale, "details-card": "1" },
    });
    await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
    await app.press("id:thread-pr-chip");
    await app.waitFor("id:pr-description");
    await app.waitFor("id:pr-stack-layer-2");
    await app.waitFor("id:pr-stack-layer-1");
    await app.waitFor("id:pr-stack-rebase");
    await app.waitFor("id:pr-merge");
    await app.screenshot(`app/shots/pr-stack-after-${locale}.png`);
    await app.press("id:pr-stack-rebase");
    await app.waitFor(locale === "en" ? "text:Confirm rebase" : "text:确认变基");
    await app.press("id:pr-stack-layer-2");
    await app.waitFor("text:Normalize parser input");
    await app.waitFor("id:pr-stack-rebase", { state: "gone" });
    await app.press("id:pr-stack-layer-1");
    await app.waitFor("id:pr-stack-rebase");
  }, 30000);
}

test("a native stack merge requires a second click", async () => {
  const app = await open("../App.tsx", {
    width: 1280, height: 800, platform: "macos", reducedMotion: true,
    storage: { locale: "en", "details-card": "1" },
  });
  await app.waitFor("id:thread-pr-chip", { timeout: 10000 });
  await app.press("id:thread-pr-chip");
  await app.waitFor("text:Merge through this PR");
  await app.press("id:pr-merge");
  await app.waitFor("text:Confirm merge");
  await app.press("id:pr-merge");
  await app.waitFor("id:pr-merge", { state: "gone" });
  await app.waitFor("id:pr-stack-layer-2");
  await app.waitFor("text:Merged");
}, 30000);
