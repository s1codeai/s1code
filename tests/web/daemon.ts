import { expect } from "@playwright/test";

export type Reply<T = Record<string, unknown>> = { ok: boolean; result?: T; error?: { code: string } };

export async function call<T = Record<string, unknown>>(origin: string, op: string, params: object = {}): Promise<Reply<T>> {
  const ticket = await fetch(`${origin}/s1-dev/ticket`, { headers: { "X-S1-Dev": "1" } });
  expect(ticket.status).toBe(200);
  const url = `${origin.replace("http:", "ws:")}/s1-dev/socket?ticket=${await ticket.text()}`;
  const socket = new WebSocket(url, { headers: { Origin: origin } } as unknown as string[]);
  const replies = new Map<string, Reply<T>>();
  const waiting = new Map<string, (reply: Reply<T>) => void>();
  socket.addEventListener("message", (event) => {
    const message = JSON.parse(String(event.data)) as Reply<T> & { id?: string };
    if (!message.id) return;
    replies.set(message.id, message);
    waiting.get(message.id)?.(message);
  });
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, { once: true });
    socket.addEventListener("error", reject, { once: true });
  });
  const request = (id: string, name: string, body: object) =>
    new Promise<Reply<T>>((resolve) => {
      waiting.set(id, resolve);
      socket.send(JSON.stringify({ id, op: name, params: body }));
      const early = replies.get(id);
      if (early) resolve(early);
    });
  const hello = await request("hello", "hello", { version: { major: 1, minor: 0 }, client_name: "web-spec", client_version: "0" });
  expect(hello.ok).toBe(true);
  const reply = await request("call", op, params);
  socket.close();
  return reply;
}
