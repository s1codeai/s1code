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
