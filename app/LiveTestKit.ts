import type { App } from "nsh/test";

export const wide = { width: 1200, height: 800 };

const starting = (app: App) => app.shows("id:welcome-layer") || (app.shows("id:nav-new") && !app.enabled("id:nav-new"));

export const appReady = (app: App) => app.waitUntil(() => !starting(app), { timeout: 10000 });

export function missingKeys(texts: string[]): string[] {
  return texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."));
}
