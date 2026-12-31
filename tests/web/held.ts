import type { Page } from "@playwright/test";

type Params = Record<string, unknown>;

export type Held = {
  params: Params;
  accept: () => Promise<void>;
  answer: (result: Params) => void;
  refuse: (code: string, reason?: Params) => void;
};

const saved = { pages: "pages", lists: "environments" };

export const savedInBrowser = (page: Page, text: string, kind: keyof typeof saved = "pages") => page.evaluate(({ name, store, text }) => new Promise<boolean>((done) => {
  const request = indexedDB.open(name);
  request.onupgradeneeded = () => request.transaction?.abort();
  request.onerror = () => done(false);
  request.onsuccess = () => {
    const entries = request.result.transaction(store).objectStore(store).getAll();
    entries.onsuccess = () => { request.result.close(); done(entries.result.some((entry) => String(entry).includes(text))); };
  };
}), { name: `s1code:${kind}`, store: saved[kind], text });

export async function holdRequests(page: Page) {
  const ops = new Map<string, Params | undefined>();
  const waiting = new Map<string, Held[]>();
  const counts = new Map<string, number>();
  const answered = new Map<unknown, () => void>();
  let arrived = () => {};
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    server.onMessage((data) => {
      route.send(data);
      const { id } = JSON.parse(String(data));
      answered.get(id)?.();
      answered.delete(id);
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      counts.set(op, (counts.get(op) ?? 0) + 1);
      if (!ops.has(op)) return server.send(data);
      const held: Held = {
        params,
        accept: () => {
          const reply = new Promise<void>((resolve) => { answered.set(id, resolve); });
          server.send(data);
          return reply;
        },
        answer: (result) => route.send(JSON.stringify({ id, ok: true, result })),
        refuse: (code, reason = {}) => route.send(JSON.stringify({ id, ok: false, error: { code, params: reason } })),
      };
      const fixed = ops.get(op);
      if (fixed) return held.answer(fixed);
      waiting.set(op, [...waiting.get(op) ?? [], held]);
      arrived();
    });
  });
  const next = async (op: string) => {
    for (;;) {
      const held = waiting.get(op)?.shift();
      if (held) return held;
      await new Promise<void>((resolve) => { arrived = resolve; });
    }
  };
  return {
    hold: (...names: string[]) => names.forEach((op) => ops.set(op, undefined)),
    release: (...names: string[]) => names.forEach((op) => {
      ops.delete(op);
      waiting.get(op)?.splice(0).forEach((held) => void held.accept());
    }),
    answer: (op: string, result: Params) => {
      ops.set(op, result);
      waiting.get(op)?.splice(0).forEach((held) => held.answer(result));
    },
    asked: (op: string) => counts.get(op) ?? 0,
    next,
  };
}
