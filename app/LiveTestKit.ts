import type { App } from "nsh/test";

export const wide = { width: 1200, height: 800 };

const beforeTheFirstAnswer = ["welcome-layer", "workspaces-empty"];

export async function started(app: App) {
  await app.waitUntil(() => app.enabled("id:nav-new") && beforeTheFirstAnswer.every((name) => app.count(`id:${name}`) === 0), { timeout: 10000 });
}

export function missingKeys(texts: string[]): string[] {
  return texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."));
}
