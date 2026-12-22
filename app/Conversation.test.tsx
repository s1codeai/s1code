import { expect, open, test } from "nsh/test";

const short = { width: 1000, height: 520 };
const tall = { width: 1000, height: 300 };

function top(app: Awaited<ReturnType<typeof open>>, selector: string): number {
  const layout = app.layout(selector);
  if (!layout) throw new Error(`${selector} is not on screen`);
  return layout.y;
}

test("expanding Worked for in a short thread keeps the line in place and opens the steps below it", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...short, storage: {} });
  await app.waitFor("id:worked", { timeout: 10000 });
  const before = top(app, "id:worked");
  await app.press("id:worked");
  await app.waitFor("text:Thought");
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
  expect(top(app, "text:Thought")).toBeGreaterThan(before);
  await app.press("text:Thought");
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
  await app.press("id:worked");
  await app.waitFor("text:Thought", { state: "gone" });
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
});

test("expanding a visible Worked for while pinned to the bottom keeps the line in place", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 1000, height: 340, storage: {} });
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.waitUntil(() => app.viewStyle("id:fade-top")?.opacity === 1 && app.viewStyle("id:fade-bottom")?.opacity === 0);
  const list = app.layout("id:conversation");
  const worked = app.layout("id:worked");
  if (!list || !worked) throw new Error("conversation or disclosure missing");
  const before = worked.y;
  expect(before).toBeGreaterThanOrEqual(list.y);
  expect(before + worked.height).toBeLessThanOrEqual(list.y + list.height);
  await app.press("id:worked");
  await app.waitFor("text:Thought");
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
  expect(top(app, "text:Thought")).toBeGreaterThan(before);
  await app.press("id:worked");
  await app.waitFor("text:Thought", { state: "gone" });
  expect(Math.abs(top(app, "id:worked") - before)).toBeLessThan(1);
});

test("a completed live turn is pinned to the end of its answer", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...tall, storage: {} });
  await app.waitFor("id:copy-answer", { timeout: 15000 });
  await app.waitUntil(() => app.viewStyle("id:fade-bottom")?.opacity === 0);
  const list = app.layout("id:conversation");
  const footer = app.layout("id:copy-answer");
  if (!list || !footer) throw new Error("conversation or answer footer missing");
  expect(list.y + list.height - footer.y - footer.height).toBe(56);
  expect(footer.y).toBeGreaterThan(list.y);
  expect(app.count("id:file-list")).toBe(0);
});

test("edge fades show only where content is scrolled beyond the edge", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...tall, storage: {} });
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.press("id:worked");
  await app.waitFor("text:Thought");
  await app.scroll("id:conversation", 4000);
  await app.waitUntil(() => app.viewStyle("id:fade-bottom")?.opacity === 0);
  expect(app.viewStyle("id:fade-top")?.opacity).toBe(1);
  await app.scroll("id:conversation", -4000);
  await app.waitUntil(() => app.viewStyle("id:fade-top")?.opacity === 0);
  expect(app.viewStyle("id:fade-bottom")?.opacity).toBe(1);
});

test("a long draft leaves the previous reply readable in a short window", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", width: 600, height: 480, storage: {} });
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.waitFor("id:composer-input");
  await app.type("id:composer-input", "Document the relevant parser behavior. ".repeat(48));
  await app.waitUntil(() => (app.layout("id:composer-input")?.height ?? 0) > 24);
  const editor = app.layout("id:composer-input");
  const conversation = app.layout("id:conversation");
  if (!editor || !conversation) throw new Error("composer or conversation missing");
  expect(editor.height).toBeGreaterThan(24);
  expect(editor.height).toBeLessThanOrEqual(160);
  expect(conversation.height).toBeGreaterThan(192);
});

test("a long streamed answer stays pinned to its end, and sending again brings back a reader who scrolled away", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, platform: "macos", ...short, storage: {} });
  await app.setViewport(short.width, short.height);
  const reopen = async () => {
    await app.press("id:nav-new");
    await app.waitFor("id:new-input");
    await app.press("id:nav-back");
    await app.waitFor("id:copy-answer");
  };
  const atEnd = () => {
    const last = app.count("id:copy-answer") - 1;
    const footer = last >= 0 ? app.layout(`id:copy-answer >> nth=${last}`) : null;
    const bar = app.layout("id:composer-bar");
    return !!footer && !!bar && bar.y - footer.y - footer.height === 56
      && app.viewStyle("id:fade-bottom")?.opacity === 0 && app.viewStyle("id:fade-top")?.opacity === 1;
  };
  await app.waitFor("id:worked", { timeout: 10000 });
  await app.press("id:nav-new");
  await app.press("id:new-agent-menu");
  await app.waitFor("id:new-agent-fake");
  await app.press("id:new-agent-fake");
  await app.press("id:picker-open-search");
  await app.type("id:picker-search", "markdown");
  await app.waitFor("id:model-markdown");
  await app.press("id:model-markdown");
  await app.keyboard.press("escape");
  await app.waitFor("id:picker-panel", { state: "gone" });
  await app.type("id:new-input", "Render the sample");
  await app.press("id:new-send");
  await app.waitFor("id:copy-answer", { timeout: 20000 });
  await app.waitUntil(atEnd);
  expect(app.count("id:working")).toBe(0);
  await reopen();
  await app.waitUntil(atEnd);
  const startingHeight = app.layout("id:conversation")!.height;
  await app.scroll("id:conversation", -12);
  await app.waitUntil(() => app.viewStyle("id:fade-bottom")?.opacity === 1);
  const reading = top(app, "id:copy-answer");
  await app.setViewport(short.width, short.height - 60);
  await app.waitUntil(() => app.layout("id:conversation")!.height < startingHeight);
  expect(Math.abs(top(app, "id:copy-answer") - reading)).toBeLessThan(1);
  await app.setViewport(short.width, short.height);
  await app.waitUntil(() => app.layout("id:conversation")!.height === startingHeight);
  await reopen();
  await app.waitUntil(() => app.viewStyle("id:fade-bottom")?.opacity === 1
    && Math.abs(top(app, "id:copy-answer") - reading) < 1);
  await app.scroll("id:conversation", -8000);
  await app.waitUntil(() => app.viewStyle("id:fade-top")?.opacity === 0 && app.viewStyle("id:fade-bottom")?.opacity === 1);
  await app.waitFor("id:scroll-bottom");
  await app.press("id:scroll-bottom");
  await app.waitUntil(atEnd);
  await app.scroll("id:conversation", -400);
  await app.waitFor("id:scroll-bottom");
  await app.type("id:composer-input", "Render it again");
  await app.press("id:send");
  await app.waitFor("id:nav-rail >> label:/Render it again/", { timeout: 10000 });
  await app.waitUntil(() => !app.shows("id:working") && atEnd(), { timeout: 20000 });
});

const shot = "app/fixtures/shot.png";
const svg = "app/fixtures/diagram.svg";
const pixel = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII="), (char) => char.charCodeAt(0));

test("a pasted image and drawing are staged in the composer, sent with the message and shown in its bubble", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 1200, height: 800, platform: "macos", storage: {} });
  await app.waitFor("id:copy-answer", { timeout: 10000 });
  await app.paste("id:composer-input", { files: [shot] });
  await app.waitFor("id:composer-bar-attachments >> label:Preview shot.png");
  await app.waitFor("id:composer-bar-attachments >> role:image[shot.png]");
  await app.waitFor("id:composer-input >> text:shot.png");
  await app.press("id:composer-bar-attachments >> label:Preview shot.png");
  await app.waitFor("id:dialog-close");
  await app.waitFor("id:result-subject >> role:image[shot.png]");
  await app.press("id:dialog-close");
  await app.waitFor("id:dialog-close", { state: "gone" });
  await app.paste("id:composer-input", { files: [svg] });
  await app.waitFor("id:composer-bar-attachments >> text:diagram.svg");
  await app.waitFor("id:composer-input >> text:diagram.svg");
  await app.press("id:send");
  await app.waitFor("id:composer-bar-attachments", { state: "gone" });
  await app.waitFor("role:image[shot.png]", { timeout: 10000 });
  await app.waitFor("id:conversation >> role:image[diagram.svg]");
  expect(app.storage()["composer-drafts"] ?? "").not.toContain("shot.png");
});

test("an image staged on the new chat page can be removed, picked again and travels with the first message", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 1200, height: 800, platform: "macos", storage: {} });
  await app.waitFor("id:copy-answer", { timeout: 10000 });
  await app.press("id:nav-new");
  const strip = "id:new-composer-bar-attachments";
  await app.paste("id:new-input", { files: [shot] });
  await app.waitFor(`${strip} >> label:Preview shot.png`);
  await app.waitFor("id:new-input >> text:shot.png");
  await app.press("label:Remove shot.png");
  await app.waitFor(strip, { state: "gone" });
  await app.waitFor("id:new-input >> text:shot.png", { state: "gone" });
  app.onPick(() => [{ name: "picked.png", type: "image/png", data: pixel }]);
  await app.press("id:new-plus-menu");
  await app.press("text:Add images");
  await app.waitFor(`${strip} >> label:Preview picked.png`);
  await app.type("id:new-input", "What does this show?");
  await app.press("id:new-send");
  await app.waitFor("role:image[picked.png]", { timeout: 15000 });
  await app.waitFor("id:thread-title >> text:Generated Title");
  expect(app.shows(strip)).toBe(false);
  const question = "id:conversation >> text:/What does this show/";
  await app.waitFor(question);
  await app.waitFor("id:sent-attachment-thumbnail");
  const line = app.layout(question)!;
  const thumb = app.layout("id:sent-attachment-thumbnail")!;
  expect(thumb.width).toBe(16);
  expect(thumb.height).toBe(16);
  expect(Math.abs(thumb.y + thumb.height / 2 - line.y - line.height / 2)).toBeLessThanOrEqual(1);
  for (const width of [400, 320]) {
    await app.setViewport(width, 800);
    await app.waitFor("role:image[picked.png]");
    expect(app.layout("id:main")!.width).toBe(width);
    const image = app.layout("role:image[picked.png]")!;
    const text = app.layout(question)!;
    const composer = app.layout("id:composer-bar")!;
    expect(Math.abs(image.width - Math.min(256, (composer.width - 26) * 0.86))).toBeLessThan(1);
    expect(image.x).toBeGreaterThanOrEqual(composer.x + 13);
    expect(image.x + image.width).toBe(composer.x + composer.width - 13);
    expect(text.y - 8 - image.y - image.height).toBe(4);
  }
});

test("a mixed file selection keeps inline chips in the sent Markdown and only media in the row", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 1200, height: 800, platform: "macos", storage: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.waitFor("id:new-input");
  await app.type("id:new-input", "Review **these** ");
  app.onPick(() => [
    { name: "notes.md", type: "text/markdown", data: new Uint8Array([65]) },
    { name: "shot.png", type: "image/png", data: pixel },
    { name: "clip.mov", type: "video/quicktime", data: new Uint8Array([66]) },
  ]);
  await app.press("id:new-plus-menu");
  await app.press("text:Add files");
  await app.waitFor("id:new-input >> text:notes.md");
  await app.waitFor("id:new-input >> text:shot.png");
  await app.waitFor("id:new-input >> text:clip.mov");
  await app.type("id:new-input", " today");
  await app.press("id:new-send");
  const chat = "id:conversation";
  const photo = `${chat} >> role:button[Open shot.png]`;
  await app.waitFor(photo, { timeout: 15000 });
  await app.waitFor(`${chat} >> text:/Review these .* today/`);
  await app.waitFor(`${chat} >> role:image[shot.png]`);
  await app.waitFor(`${chat} >> role:button[Open clip.mov]`);
  await app.waitFor(`${chat} >> role:button[Open notes.md]`);
  expect(app.count(`${chat} >> id:sent-attachment`)).toBe(3);
  expect(app.count(`${chat} >> text:notes.md`)).toBe(1);
  expect(app.count(`${chat} >> role:button[Preview clip.mov]`)).toBe(1);
  expect(app.count(`${chat} >> role:button[Preview notes.md]`)).toBe(0);
  expect(app.texts().some(text => text.includes("s1-context://"))).toBe(false);
  await app.waitFor("id:new-composer-bar-attachments", { state: "gone" });
  expect(app.shows("id:new-input >> text:notes.md")).toBe(false);
  await app.hover(`${chat} >> role:button[Open notes.md]`);
  await app.waitFor("id:sent-attachment-card >> text:MD · 1 B");
  await app.rightClick(photo);
  await app.waitFor("id:asset-download");
  await app.press("id:asset-open");
  await app.waitFor("id:sent-attachment-preview >> text:shot.png");
  await app.waitFor("id:sent-attachment-preview >> text:2 / 3");
  await app.press("id:dialog-close");
  await app.waitFor("id:dialog-close", { state: "gone" });
  await app.press(photo);
  await app.waitFor("id:sent-attachment-preview >> text:shot.png");
  await app.press("id:dialog-close");
  await app.waitFor("id:dialog-close", { state: "gone" });
});

test("editing and resending keeps the original attachment and its inline position", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 1200, height: 800, platform: "macos", storage: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.waitFor("id:new-input");
  await app.type("id:new-input", "Inspect ");
  await app.paste("id:new-input", { files: [svg] });
  await app.waitFor("id:new-input >> text:diagram.svg");
  await app.type("id:new-input", " please");
  await app.press("id:new-send");
  const chip = "id:conversation >> role:button[Open diagram.svg]";
  await app.waitFor(chip, { timeout: 15000 });
  await app.waitFor("id:conversation >> label:Edit");
  await app.press("id:conversation >> label:Edit");
  await app.waitFor("id:edit-input >> text:diagram.svg");
  await app.waitFor("id:edit-bar-attachments >> text:diagram.svg");
  await app.press("id:edit-send");
  await app.waitFor("id:edit-composer", { state: "gone" });
  await app.waitUntil(() => app.count(chip) === 2, { timeout: 10000 });
  await app.waitFor("id:pending-user-message", { state: "gone" });
  expect(app.count(chip)).toBe(2);
});

test("only exact inline code names belonging to this message regain attachment chips", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 1200, height: 800, platform: "macos", storage: { locale: "zh-CN" } });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.waitFor("id:new-input");
  await app.type("id:new-input", "查看 `diagram.svg` 和 `diagram.SVG`，再看 ");
  await app.paste("id:new-input", { files: [svg] });
  await app.waitFor("id:new-input >> text:diagram.svg");
  await app.press("id:new-send");
  await app.waitUntil(() => app.count("id:conversation >> role:button[打开 diagram.svg]") === 2, { timeout: 10000 });
  expect(app.shows("id:conversation >> role:button[打开 diagram.SVG]")).toBe(false);
  expect(app.count("id:conversation >> text:diagram.svg")).toBe(2);
});

test("a message gallery pages from a screenshot to video and audio with a download action", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 1200, height: 800, platform: "macos", storage: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.waitFor("id:new-input");
  app.onPick(() => [
    { name: "still.png", type: "image/png", data: pixel },
    { name: "movie.mp4", type: "video/mp4", data: new Uint8Array([0, 1, 2]) },
    { name: "sound.mp3", type: "audio/mpeg", data: new Uint8Array([1, 2, 3]) },
  ]);
  await app.press("id:new-plus-menu");
  await app.press("text:Add files");
  await app.waitFor("id:new-input >> text:sound.mp3");
  await app.press("id:new-send");
  const tile = "id:conversation >> label:Preview still.png";
  await app.waitFor(tile, { timeout: 15000 });
  await app.waitFor("id:asset-poster");
  await app.waitFor("id:asset-audio");
  expect(app.layout(tile)?.width).toBe(120);
  expect(app.layout(tile)?.height).toBe(90);
  await app.rightClick(tile);
  await app.waitFor("id:asset-download");
  await app.keyboard.press("escape");
  await app.waitFor("id:asset-download", { state: "gone" });
  await app.press(tile);
  await app.waitFor("id:result-download");
  await app.waitFor("id:result-subject >> role:image[still.png]");
  await app.keyboard.press("arrowright");
  await app.waitFor("id:result-video");
  await app.press("id:result-next");
  await app.waitUntil(() => app.count("id:asset-audio") === 2);
  await app.press("id:result-previous");
  await app.waitFor("id:result-video");
  await app.press("id:dialog-close");
  await app.waitFor("id:result-video", { state: "gone" });
});

test("a new chat with only an image gets a generated title", async () => {
  const app = await open("./App.tsx", { reducedMotion: true, width: 1200, height: 800, platform: "macos", storage: {} });
  await app.waitUntil(() => app.enabled("id:nav-new"), { timeout: 10000 });
  await app.press("id:nav-new");
  await app.waitFor("id:new-input");
  await app.paste("id:new-input", { files: [shot] });
  await app.waitFor("id:new-composer-bar-attachments >> label:Preview shot.png");
  await app.press("id:new-send");
  await app.waitFor("role:image[shot.png]", { timeout: 15000 });
  await app.waitFor("id:thread-title >> text:Generated Title");
});

test("streamed text shows on arrival, shares the next frame and leaves no trace of timing its code", async () => {
  const app = await open("./StreamHarness.tsx", { reducedMotion: true, platform: "macos", width: 480, height: 520, clock: {} });
  const showing = (words: string) => app.texts().filter((text) => text.includes(words)).length;
  await app.waitUntil(() => showing("word 1") === 1);
  app.clock!.pause();
  await app.press("id:add-word");
  expect(showing("word 2")).toBe(1);
  await app.press("id:add-word");
  await app.press("id:add-word");
  expect(showing("word 2")).toBe(1);
  await app.clock!.runFor(20);
  expect(showing("word 4")).toBe(1);
  await app.clock!.runFor(20);
  await app.press("id:add-code");
  const last = "let value_15 = compute(15);";
  expect(showing(last)).toBe(1);
  const height = app.layout("id:answer")!.height;
  expect(top(app, "id:below")).toBe(top(app, "id:stream") + app.layout("id:stream")!.height + 16);
  await app.press("id:finish");
  expect(showing(last)).toBe(1);
  expect(app.layout("id:answer")!.height).toBe(height);
});
