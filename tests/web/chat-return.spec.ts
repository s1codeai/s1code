import { deflateSync } from "node:zlib";
import { expect, test, type Page } from "@playwright/test";
import { includeChats, type FixtureThread } from "./checkout";

type Frame = { rows: string[]; pictures: string[] };

const chats = [{ id: "thr_return_0", title: "Chat with screenshots" }, { id: "thr_return_1", title: "Another chat" }];

function png(width: number, height: number, shade: number) {
  const crc = (data: Buffer) => {
    let value = ~0;
    for (const byte of data) {
      value ^= byte;
      for (let bit = 0; bit < 8; bit++) value = (value >>> 1) ^ (value & 1 ? 0xedb88320 : 0);
    }
    return ~value >>> 0;
  };
  const chunk = (type: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
    const framed = Buffer.alloc(body.length + 8);
    framed.writeUInt32BE(data.length, 0);
    body.copy(framed, 4);
    framed.writeUInt32BE(crc(body), body.length + 4);
    return framed;
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 0, 0, 0, 0], 8);
  const line = Buffer.alloc(width + 1, shade);
  line[0] = 0;
  const pixels = deflateSync(Buffer.concat(Array.from({ length: height }, () => line)));
  return Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), chunk("IHDR", header), chunk("IDAT", pixels), chunk("IEND", Buffer.alloc(0))]);
}

const clip = Buffer.from("GkXfo59ChoEBQveBAULygQRC84EIQoKEd2VibUKHgQJChYECGFOAZwEAAAAAAAH4EU2bdLpNu4tTq4QVSalmU6yBoU27i1OrhBZUrmtTrIHYTbuMU6uEElTDZ1OsggE0TbuMU6uEHFO7a1OsggHi7AEAAAAAAABZAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAVSalmsirXsYMPQkBNgI1MYXZmNjMuMTYuMTAwV0GNTGF2ZjYzLjE2LjEwMESJiECPQAAAAAAAFlSua9euAQAAAAAAAE7XgQFzxYhMdzErx+9EvJyBACK1nIN1bmSIgQCGhVZfVlA4g4EBI+ODhDuaygDgkLCBILqBFJqBAlWwhFW5gQFV7oEA7AEAAAAAAAACAAASVMNn/HNzoGPAgGfImkWjh0VOQ09ERVJEh41MYXZmNjMuMTYuMTAwc3PWY8CLY8WITHcxK8fvRLxnyKFFo4dFTkNPREVSRIeUTGF2YzYzLjI0LjEwMCBsaWJ2cHhnyKFFo4hEVVJBVElPTkSHkzAwOjAwOjAxLjAwMDAwMDAwMAAfQ7Z1qOeBAKOjgQAAgDACAJ0BKiAAFAAARwiFhYiZhIgCAgAHkPPJwP7D4AAcU7trkbuPs4EAt4r3gQHxggG18IED", "base64");

const answer = (turn: number) => `Answer ${turn}. ${"The switch keeps every row in place while the next change is read. ".repeat(4)}`;

function history(chat: number) {
  const turns = Array.from({ length: 24 }, (_, turn) => ({
    turn_id: `turn_${chat}_${turn}`, trigger: "user", started_at: turn * 2, ended_at: turn * 2 + 1, stop_reason: "end_turn",
  }));
  const items = turns.flatMap(({ turn_id, started_at }, turn) => {
    const base = { turn_id, status: "completed" };
    const picture = chat === 0 && turn === 12;
    const attachments = picture ? [
      { type: "image", id: "thr_return_0-11111111-1111-4111-8111-111111111111", name: "sent.png", mimeType: "image/png", sizeBytes: 4096 },
      { type: "file", id: "thr_return_0-22222222-2222-4222-8222-222222222222", name: "clip.webm", mimeType: "video/webm", sizeBytes: clip.length },
    ] : [];
    return [
      { ...base, item_id: `ask_${chat}_${turn}`, kind: "user_msg", text: `Question ${turn} of chat ${chat}`, attachments, created_at: started_at, updated_at: started_at },
      { ...base, item_id: `say_${chat}_${turn}`, kind: "agent_msg", text: `${answer(turn)}${picture ? "\n\n![Result](shots/result.png)\n\nAfter the picture." : ""}`, created_at: started_at + 1, updated_at: started_at + 1 },
    ];
  });
  return { mode: "snapshot", snapshot_seq: 100, items, turns, has_more: false };
}

async function machine(page: Page) {
  await page.addInitScript(() => {
    const clocks = { page: performance.now.bind(performance), day: Date.now };
    let skipped = 0;
    performance.now = () => clocks.page() + skipped;
    Date.now = () => clocks.day() + skipped;
    Object.assign(window, { later: (ms: number) => { skipped += ms; } });
  });
  const files = { version: 1, urls: [] as string[], reads: [] as string[], histories: 0, catchups: 0, reachable: true, held: Promise.resolve(), drop: () => Promise.resolve() };
  await page.route("http://127.0.0.1:1/api/assets/**", async (route) => {
    const name = new URL(route.request().url()).pathname.split("/").at(-1)!;
    files.reads.push(name);
    await files.held;
    if (name === "clip.webm") return route.fulfill({ contentType: "video/webm", body: clip });
    return route.fulfill({ contentType: "image/png", headers: { "cache-control": "private, no-store" }, body: png(600, 420 / files.version, files.version * 60) });
  });
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    if (!files.reachable) return route.close({ code: 1001 });
    files.drop = () => route.close({ code: 1001 });
    const server = route.connectToServer();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data)) as { result?: { threads?: FixtureThread[] } };
      includeChats(frame.result?.threads, chats);
      route.send(JSON.stringify(frame));
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      const reply = (result: object) => route.send(JSON.stringify({ id, ok: true, result }));
      const chat = chats.findIndex((entry) => entry.id === (params?.thread_id ?? params?.subject?.threadId));
      if (chat < 0) return server.send(data);
      if (op === "thread.subscribe") {
        if (params.after_seq != null) {
          files.catchups++;
          return reply({ mode: "catchup", from_seq: params.after_seq });
        }
        files.histories++;
        return reply(history(chat));
      }
      if (op === "asset.url") {
        const name = params.subject.path?.split("/").at(-1) ?? params.subject.name;
        const video = name === "clip.webm";
        files.urls.push(name);
        return reply({
          url: `http://127.0.0.1:1/api/assets/grant-${files.urls.length}/${name}`, kind: video ? "video" : "image", mimeType: video ? "video/webm" : "image/png",
          sizeBytes: 4096, expiresAt: Date.now() + 3_600_000, revision: `v${files.version}`,
        });
      }
      server.send(data);
    });
  });
  return files;
}

function look(): Frame {
  const area = document.querySelector('[data-testid="conversation"]');
  const pane = area?.getBoundingClientRect();
  const visible = (view: Element) => {
    const box = view.getBoundingClientRect();
    if (!pane || !box.height || box.bottom <= pane.top || box.top >= pane.bottom) return undefined;
    for (let at: Element | null = view; at; at = at.parentElement) {
      const style = getComputedStyle(at);
      if (style.opacity === "0" || style.visibility === "hidden") return undefined;
    }
    return `${Math.round(box.top)}+${Math.round(box.height)}`;
  };
  const all = (selector: string) => [...area?.querySelectorAll<HTMLElement>(selector) ?? []];
  const rows = all('[data-testid^="bubble-text-"], [data-testid^="answer-say_"]').flatMap((row) => visible(row) ? [`${row.dataset.testid} ${visible(row)}`] : []);
  const pictures = all('[data-testid="markdown-image"] img, [data-testid^="attachments-"] img')
    .flatMap((picture) => visible(picture) && (picture as HTMLImageElement).naturalWidth ? [`${(picture as HTMLImageElement).src.split("/").at(-1)} ${visible(picture)}`] : []);
  const videos = all('[data-testid^="attachments-"] video')
    .flatMap((video) => visible(video) && (video as HTMLVideoElement).readyState >= 2 ? [`${(video as HTMLVideoElement).src.split("/").at(-1)} ${visible(video)}`] : []);
  return { rows: rows.sort(), pictures: [...new Set([...pictures, ...videos])].sort() };
}

const shown = (page: Page) => page.evaluate(look);

async function settled(page: Page) {
  let last = "";
  await expect.poll(async () => {
    const next = JSON.stringify(await shown(page));
    const still = next === last;
    last = next;
    return still;
  }).toBe(true);
  return JSON.parse(last) as Frame;
}

async function framesOf(page: Page, act: () => Promise<void>) {
  await page.evaluate(`(() => {
    const look = ${look.toString()};
    const frames = window.frames_ = [];
    const step = () => { const next = JSON.stringify(look()); if (frames.at(-1) !== next) frames.push(next); window.frame_ = requestAnimationFrame(step); };
    step();
  })()`);
  await act();
  await settled(page);
  return (await page.evaluate(() => {
    const state = window as unknown as { frames_: string[]; frame_: number };
    cancelAnimationFrame(state.frame_);
    return state.frames_;
  })).map((frame) => JSON.parse(frame) as Frame);
}

const later = (page: Page, ms: number) => page.evaluate((skip) => (window as unknown as { later: (ms: number) => void }).later(skip), ms);

const row = (page: Page, chat: number) => page.getByTestId("sidebar").getByRole("button", { name: chats[chat].title, exact: true });

async function openAtPicture(page: Page) {
  await page.goto("/");
  await row(page, 0).click();
  await expect.poll(async () => (await shown(page)).rows.join()).toContain("_0_23");
  await page.getByTestId("conversation").hover();
  await expect.poll(async () => {
    await page.mouse.wheel(0, -160);
    await settled(page);
    return (await shown(page)).rows.join();
  }, { intervals: [0], timeout: 20_000 }).toContain("bubble-text-ask_0_12");
  await expect.poll(async () => (await shown(page)).pictures.length).toBe(3);
  return settled(page);
}

test("a chat seen before is back in one frame, in place and with its pictures and video", async ({ page }) => {
  const files = await machine(page);
  const left = await openAtPicture(page);
  await row(page, 1).click();
  const other = await settled(page);
  expect(other.rows.join()).toContain("_1_");
  const reads = files.reads.length;
  for (let visit = 0; visit < 2; visit++) {
    await later(page, 600_000);
    const back = await framesOf(page, () => row(page, 0).click());
    expect(back).toEqual([other, left]);
    const away = await framesOf(page, () => row(page, 1).click());
    expect(away).toEqual([left, other]);
  }
  expect(files.reads.length).toBe(reads);
  expect(files.urls.filter((name) => name === "sent.png")).toHaveLength(1);
  expect(files.histories).toBe(2);
});

test("a chat seen before keeps its pictures while the machine is away and after it is back", async ({ page }) => {
  const files = await machine(page);
  const left = await openAtPicture(page);
  await row(page, 1).click();
  const other = await settled(page);
  const reads = files.reads.length;
  files.reachable = false;
  await files.drop();
  const offline = await framesOf(page, () => row(page, 0).click());
  expect(offline).toEqual([other, left]);
  const catchups = files.catchups;
  files.reachable = true;
  const online = await framesOf(page, async () => {
    await expect.poll(() => files.catchups).toBeGreaterThan(catchups);
  });
  expect(online).toEqual([left]);
  const away = await framesOf(page, () => row(page, 1).click());
  expect(away).toEqual([left, other]);
  const back = await framesOf(page, () => row(page, 0).click());
  expect(back).toEqual([other, left]);
  expect(files.reads.length).toBe(reads);
  expect(files.histories).toBe(2);
});

test("a picture whose file changed is replaced after the chat is back", async ({ page }) => {
  const files = await machine(page);
  const left = await openAtPicture(page);
  await row(page, 1).click();
  const other = await settled(page);
  const reads = files.reads.length;
  const held = Promise.withResolvers<void>();
  files.version = 2;
  files.held = held.promise;
  await later(page, 600_000);
  const back = await framesOf(page, async () => {
    await row(page, 0).click();
    await expect.poll(() => files.reads.length).toBe(reads + 1);
    await expect.poll(() => shown(page)).toEqual(left);
    held.resolve();
    await expect.poll(async () => (await shown(page)).pictures.join()).not.toBe(left.pictures.join());
  });
  expect(back.slice(0, 2)).toEqual([other, left]);
  expect(back.filter((frame) => ![0, 3].includes(frame.pictures.length))).toEqual([]);
  expect(files.reads.slice(reads)).toEqual(["result.png"]);
});
