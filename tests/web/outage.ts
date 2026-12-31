import type { Page, WebSocketRoute } from "@playwright/test";

export type Frame = { id: string; op: string; params: Record<string, unknown> };

export async function hostThatLeaves(page: Page, seen: (frame: Frame) => void) {
  let away = false;
  let live: WebSocketRoute | undefined;
  await page.route("**/s1-dev/ticket", (route) => (away ? route.abort("connectionrefused") : route.continue()));
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    live = route;
    const server = route.connectToServer();
    route.onMessage((data) => {
      seen(JSON.parse(String(data)));
      server.send(data);
    });
  });
  return {
    leave: async () => {
      away = true;
      await live?.close();
    },
    comeBack: () => {
      away = false;
    },
  };
}

export async function refuse(page: Page, refused: string) {
  const answers = { refuse: true, sent: 0 };
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => {
      const { id, op } = JSON.parse(String(data));
      if (op !== refused) return server.send(data);
      answers.sent += 1;
      if (!answers.refuse) return server.send(data);
      route.send(JSON.stringify({ id, ok: false, error: { code: "server_busy" } }));
    });
  });
  return answers;
}

export async function daemonWithout(page: Page, ability: string, param: string) {
  const without = (data: string | Buffer) => [ability, param].reduce((text, name) => text.replaceAll(`"${name}":true`, `"${name}":false`), String(data));
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    route.onMessage((data) => server.send(without(data)));
    server.onMessage((data) => route.send(without(data)));
  });
}
