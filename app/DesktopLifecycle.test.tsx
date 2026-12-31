import { expect, open, test } from "nsh/test";
import { local } from "./EnvironmentFixtures";
import { appReady, wide } from "./LiveTestKit";

for (const platform of ["macos", "windows", "web"] as const) {
  test(`About omits exit actions and search entries on ${platform}`, async () => {
    const locale = platform === "windows" ? "zh-CN" : "en";
    const app = await open("./App.tsx", { reducedMotion: true, platform, ...wide, storage: { locale } });
    await appReady(app);
    await app.press("id:nav-settings");
    await app.waitFor("id:settings-nav-about");
    await app.press("id:settings-nav-about");
    await app.waitFor("id:about-copy");
    const quitLabels = locale === "zh-CN" ? ["退出 s1code", "完全退出"] : ["Quit s1code", "Quit completely"];
    for (const label of quitLabels) expect(app.texts()).not.toContain(label);
    await app.type("id:settings-search", locale === "zh-CN" ? "退出" : "quit");
    await app.waitFor("id:settings-results");
    for (const label of quitLabels) expect(app.texts()).not.toContain(label);
  });
}

test("cancelling complete quit or closing its window keeps the app running", async () => {
  let quit: MenuEntry | undefined;
  const app = await open("./DesktopLifecycleHarness.tsx", {
    reducedMotion: true, platform: "windows", ...wide, storage: {},
    modules: { "nsh/desktop": { "Tray.set": (tray: { menu: MenuEntry[] }) => { quit = tray.menu.at(-1); } } },
  });
  await app.waitUntil(() => quit?.label === "Quit completely" && quit.disabled === false);
  await app.keyboard.press("mod+shift+2");
  await app.waitFor("id:confirm-cancel");
  expect(app.quit()).toBe(false);
  await app.press("id:confirm-cancel");
  await app.waitFor("id:confirm-dialog", { state: "gone" });
  expect(app.quit()).toBe(false);
  await app.keyboard.press("mod+shift+2");
  await app.waitFor("id:confirm-dialog");
  await app.window("main").pressClose();
  expect(app.windowIds()).toEqual([]);
  expect(app.quit()).toBe(false);
  await app.reopen();
  await app.waitFor("text:fix parser");
  expect(app.shows("id:confirm-dialog")).toBe(false);
  await app.keyboard.press("mod+shift+1");
  await app.waitUntil(() => app.quit());
});

type MenuEntry = { label?: string; role?: string; type?: string; disabled?: boolean; submenu?: MenuEntry[] };

for (const [locale, label] of [["en", "Quit completely"], ["zh-CN", "完全退出"]] as const) {
  test(`the macOS app menu offers complete quit above Quit once the local daemon can stop (${locale})`, async () => {
    const shown: MenuEntry[][] = [];
    const app = await open("./DesktopLifecycleHarness.tsx", {
      reducedMotion: true, platform: "macos", ...wide, storage: { locale },
      modules: { "nsh/desktop": { "Menu.setApplicationMenu": (items: MenuEntry[]) => { shown.push(items); } } },
    });
    await app.waitFor("text:fix parser");
    const items = () => shown.at(-1)?.[0]?.submenu ?? [];
    await app.waitUntil(() => items().some((item) => item.label === label && item.disabled === false));
    expect(items().slice(-2).map((item) => item.label ?? item.role)).toEqual([label, "quit"]);
    await app.keyboard.press("mod+shift+2");
    await app.waitFor("id:confirm-cancel");
    await app.waitUntil(() => items().find((item) => item.label === label)?.disabled === true);
    await app.press("id:confirm-cancel");
    await app.waitUntil(() => items().find((item) => item.label === label)?.disabled === false);
    expect(app.quit()).toBe(false);
  });
}

for (const connection of ["connecting", "offline", "reconnecting"] as const) {
  test(`local recovery during ${connection}`, async () => {
    const app = await open("./App.tsx", {
      reducedMotion: true, platform: "windows", ...wide, storage: { locale: "en" },
      modules: { "s1-native": {
        "Client.canConnect": false,
        "Client.restoreEnvironments": () => ({ ok: true }),
        "Client.environments": [{ ...local, connection, error: "daemonUnreachable" }],
        "Client.firstRunWorkspace": { decision: "app", persistCompletion: false },
        "Client.retryEnvironment": { ok: false, code: "disconnected" },
      } },
    });
    await appReady(app);
    await app.press("id:nav-settings");
    await app.waitFor("id:settings-nav-machines");
    await app.press("id:settings-nav-machines");
    await app.waitFor("id:env-status");
    expect(app.shows("id:local-retry")).toBe(connection !== "connecting");
    const states = { connecting: "Connecting", reconnecting: "Reconnecting", offline: "Cannot connect to s1code’s background service" };
    expect(app.texts()).toContain(states[connection]);
    await app.press("id:settings-nav-about");
    await app.waitFor("id:about-open-welcome");
    await app.press("id:about-open-welcome");
    await app.waitFor("id:welcome-key");
    const key = () => app.accessibility("id:welcome-key");
    const sentence = () => app.accessibility("id:welcome-sentence")?.label;
    if (connection === "connecting") {
      expect(sentence()).toBe("Use");
      expect(key()?.label).toBe("Looking at this computer…");
      expect(app.enabled("id:welcome-key")).toBe(false);
      return;
    }
    expect(sentence()).toBe("The s1code background service isn’t running.");
    expect(key()?.label).toBe("Try again");
    await app.press("id:welcome-key");
    await app.waitUntil(() => key()?.description === "Not connected. Try again in a moment.");
    await app.waitUntil(() => sentence() === "The background service still isn’t running.");
    await app.waitFor(connection === "offline" ? "text:Cannot connect to s1code’s background service." : "text:Reconnecting…");
    expect(app.shows("id:welcome-link-diagnose")).toBe(true);
  });
}

for (const platform of ["windows", "macos", "web"] as const) {
  test(`the offline composer offers local recovery only on desktop (${platform})`, async () => {
    const app = await open("./App.tsx", {
      reducedMotion: true, platform, ...wide, storage: {},
      modules: { "s1-native": {
        "Client.environments": [{ ...local, connection: "offline", error: "daemonUnreachable" }],
        "Client.onEnvironments": null,
        "Client.retryEnvironment": { ok: false, code: "disconnected" },
      } },
    });
    await app.waitFor("id:env-notice");
    expect(app.accessibility("id:env-notice")?.label).toMatch(/, Offline$/);
    expect(app.texts()).not.toContain("Offline");
    expect(app.accessibility("id:env-notice")?.role === "button").toBe(platform !== "web");
    if (platform === "web") return;
    await app.press("id:env-notice");
    await app.waitUntil(() => app.accessibility("id:env-notice")?.description === "Not connected. Try again in a moment.");
  });
}

for (const mode of ["unknown", "service"] as const) {
  test(`complete quit stays unavailable for a daemon with ${mode} capabilities`, async () => {
    const app = await open("./DesktopLifecycleHarness.tsx", {
      reducedMotion: true, platform: "windows", ...wide, storage: {},
      modules: { "s1-native": { "Client.daemonInfo": () => mode === "unknown" ? null : { stopUnavailable: "stopUnsupported" } } },
    });
    await app.waitFor("text:fix parser");
    await app.keyboard.press("mod+shift+2");
    expect(app.shows("id:confirm-dialog")).toBe(false);
    expect(app.quit()).toBe(false);
    await app.keyboard.press("mod+shift+1");
    await app.waitUntil(() => app.quit());
  });
}

test("complete quit requests a local stop and exits after confirmation", async () => {
  const app = await open("./DesktopLifecycleHarness.tsx", { reducedMotion: true, platform: "windows", ...wide, storage: {} });
  await app.waitFor("text:fix parser");
  await app.press("id:nav-settings");
  await app.waitFor("id:settings-nav-about");
  await app.press("id:settings-nav-about");
  await app.waitFor("id:about-copy");
  await app.press("id:about-copy");
  await app.waitUntil(() => app.clipboard()?.includes("  fake ready") === true);
  await app.keyboard.press("mod+shift+2");
  await app.waitFor("id:confirm-accept");
  await app.press("id:confirm-accept");
  await app.waitUntil(() => app.quit());
});
