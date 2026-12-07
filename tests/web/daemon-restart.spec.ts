import { expect, test, type WebSocket as PageSocket } from "@playwright/test";

type Reply = { ok: boolean; result?: { pid: number; restart_unavailable?: string }; error?: { code: string } };

const isDaemonSocket = (socket: PageSocket) => new URL(socket.url()).pathname === "/s1-dev/socket";

async function call(origin: string, op: string): Promise<Reply> {
  const ticket = await fetch(`${origin}/s1-dev/ticket`, { headers: { "X-S1-Dev": "1" } });
  expect(ticket.status).toBe(200);
  const url = `${origin.replace("http:", "ws:")}/s1-dev/socket?ticket=${await ticket.text()}`;
  const socket = new WebSocket(url, { headers: { Origin: origin } } as unknown as string[]);
  const replies = new Map<string, Reply>();
  const waiting = new Map<string, (reply: Reply) => void>();
  socket.addEventListener("message", (event) => {
    const message = JSON.parse(String(event.data)) as Reply & { id?: string };
    if (!message.id) return;
    replies.set(message.id, message);
    waiting.get(message.id)?.(message);
  });
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, { once: true });
    socket.addEventListener("error", reject, { once: true });
  });
  const request = (id: string, name: string, params: object) =>
    new Promise<Reply>((resolve) => {
      waiting.set(id, resolve);
      socket.send(JSON.stringify({ id, op: name, params }));
      const early = replies.get(id);
      if (early) resolve(early);
    });
  const hello = await request("hello", "hello", { version: { major: 1, minor: 0 }, client_name: "restart-spec", client_version: "0" });
  expect(hello.ok).toBe(true);
  const reply = await request("call", op, {});
  socket.close();
  return reply;
}

test("restarting the supervised daemon brings a new process back and the page reconnects by itself", async ({ page, baseURL }) => {
  const origin = baseURL ?? "";
  const connected = page.waitForEvent("websocket", isDaemonSocket);
  await page.goto("/");
  await connected;
  const before = await call(origin, "daemon.info");
  expect(before.result?.restart_unavailable).toBeUndefined();

  const reconnected = page.waitForEvent("websocket", isDaemonSocket);
  const restart = await call(origin, "daemon.restart");
  expect(restart.ok).toBe(true);
  await reconnected;

  const after = await call(origin, "daemon.info");
  expect(after.result?.pid).toBeGreaterThan(0);
  expect(after.result?.pid).not.toBe(before.result?.pid);
});
