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

export async function daemonToUpdate(page: Page) {
  const staged = { id: "", target_version: "" };
  let version = "0.0.9";
  let seq = 1_000_000;
  let restarted = false;
  let send = (_frame: unknown) => {};
  let drop = async () => {};
  const phase = (state: object) => send({
    stream: "env", seq: ++seq, event: { type: "daemon_update_changed", update: { target_version: staged.target_version, ...state } },
  });
  await page.routeWebSocket("**/s1-dev/socket?*", (route) => {
    const server = route.connectToServer();
    send = (frame) => route.send(JSON.stringify(frame));
    drop = () => route.close();
    server.onMessage((data) => {
      const frame = JSON.parse(String(data));
      if (frame.result?.daemon_version) {
        frame.result.daemon_version = version;
        frame.result.update = { installation: "service", self_update: true, staging: true, channel: "stable" };
        if (restarted) frame.result.update_outcome = { id: "update", from_version: "0.0.9", target_version: version, status: "committed" };
      }
      send(frame);
    });
    route.onMessage((data) => {
      const { id, op, params } = JSON.parse(String(data));
      if (op === "daemon.release") return send({ id, ok: true, result: { version: "0.2.0", channel: "stable" } });
      if (op !== "daemon.update") return server.send(data);
      Object.assign(staged, { id, target_version: params.target_version });
      if (params.stage_only) return phase({ phase: "downloading" });
      send({ id, ok: true, result: { target_version: params.target_version, staged_only: false, update_id: "update" } });
    });
  });
  return {
    fail: () => {
      phase({ phase: "failed", failure: { code: "download_failed" } });
      send({ id: staged.id, ok: false, error: { code: "internal" } });
    },
    finish: () => send({ id: staged.id, ok: true, result: { target_version: staged.target_version, staged_only: true } }),
    restart: () => {
      version = staged.target_version;
      restarted = true;
      return drop();
    },
  };
}
