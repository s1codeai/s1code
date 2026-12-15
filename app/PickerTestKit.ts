import type { App } from "nsh/test";

export async function pressLevel(app: App, level: string) {
  await app.waitFor(`id:effort-${level}`);
  const track = app.layout("id:picker-effort");
  const stop = app.layout(`id:effort-${level}`);
  if (!track || !stop) throw new Error(`no slider stop for ${level}`);
  const position = { x: stop.x + stop.width / 2 - track.x, y: track.height / 2 };
  await app.touch([{ id: 1, actions: [{ type: "down", target: "id:picker-effort", position }, { type: "up" }] }]);
}

export async function searchModels(app: App, query: string) {
  await app.press("id:picker-open-search");
  await app.waitFor("id:picker-search");
  await app.type("id:picker-search", query);
}

export async function dismissPicker(app: App) {
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-panel", { state: "gone" });
}
