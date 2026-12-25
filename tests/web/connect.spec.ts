import { fileURLToPath } from "node:url";
import { expect, test, type Page } from "@playwright/test";
import { fakeRelay } from "../connect/relay.mjs";
import { mapRpcFrames } from "../connect/session.mjs";
import { changesTo, rowOf, shownOf } from "./changes";
import { observePeer, startPeer, type Peer } from "./daemon";
import { closeAddMachine, openMachines, pairFromMachines } from "./pairing";

const connector = fileURLToPath(new URL("../connect/cloudflared.mjs", import.meta.url));

const relayFor = (relay: { issuer: string }) => ({
  S1_CLOUDFLARED: connector,
  S1CODE_RELAY_URL: relay.issuer,
  S1CODE_CLERK_URL: relay.issuer,
  S1CODE_CLERK_CLIENT_ID: "s1-cli",
});

const accountsFrom = (page: Page, relay: { issuer: string }) => page.addInitScript((config) => {
  localStorage.setItem("nsh:dev.s1code.app:connect-config", config);
}, JSON.stringify({ relay: relay.issuer, clerk: relay.issuer, clientId: "s1-web" }));

const tunnelOf = async (peer: Peer) => (JSON.parse(await peer.run("connect", "status")) as { tunnel: string }).tunnel;

test("S1 Connect lists a machine while compatibility and connection requests are pending", async ({ page }) => {
  const checking = Promise.withResolvers<void>();
  const allowStatus = Promise.withResolvers<void>();
  const connecting = Promise.withResolvers<void>();
  const allowConnect = Promise.withResolvers<void>();
  const relay = await fakeRelay({
    approveDevice: true,
    reportStatus: async (status) => {
      checking.resolve();
      await allowStatus.promise;
      return status;
    },
  });
  const peer = await startPeer(relayFor(relay));
  try {
    await peer.run("connect", "login", "--headless");
    const linked = JSON.parse(await peer.run("connect", "link")) as { environment_id: string };
    await relay.untilReady(linked.environment_id);
    await page.route(`${relay.issuer}/v1/environments/${linked.environment_id}/connect`, async (route) => {
      connecting.resolve();
      await allowConnect.promise;
      await route.continue();
    });

    await accountsFrom(page, relay);
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByTestId("settings-nav-machines").click();

    await page.getByTestId("machines-add").click();
    await page.getByTestId("add-machine-sign-in").click();
    await expect(page.getByTestId("add-machine-account")).toBeVisible();
    await expect(page.getByTestId("connect-account")).toBeVisible();
    await checking.promise;
    await expect(page.getByTestId("add-machine").getByTestId(`connect-env-${linked.environment_id}`)).toBeVisible();
    await closeAddMachine(page);
    allowStatus.resolve();
    await connecting.promise;
    await page.getByTestId("connect-account").click();
    await page.getByTestId("connect-account-open").click();
    const registered = page.getByTestId(`connect-registered-${linked.environment_id}`);
    await expect(registered).toBeVisible();
    await Promise.all([
      page.waitForResponse(`${relay.issuer}/v1/environments`),
      page.getByTestId("connect-account-refresh").click(),
    ]);
    await expect(registered).toBeVisible();
    allowConnect.resolve();
    const dialog = page.getByTestId("connect-account-dialog");
    await dialog.getByTestId("dialog-close").click();
    await expect(dialog).toBeHidden();
    await page.getByTestId(`env-map-node-${linked.environment_id}`).click();
    await expect(page.getByTestId(`env-remote-status-${linked.environment_id}`)).toHaveText("Connected · S1 Connect");
    await expect(page.getByTestId(`connect-env-${linked.environment_id}`)).toHaveCount(0);

    await expect(page.getByTestId("way-connect")).toContainText("In use");
    await page.getByTestId("way-connect-menu").click();
    const approval = page.getByTestId("sharing-connect-approval");
    await expect(approval).not.toBeChecked();
    await approval.click();
    await page.getByTestId("way-connect-menu").click();
    await expect(approval).toBeChecked();
    await page.keyboard.press("Escape");

    await page.getByTestId("connect-account").click();
    await page.getByTestId("connect-sign-out").click();
    await expect(page.getByTestId("connect-account")).toHaveCount(0);
  } finally {
    allowStatus.resolve();
    allowConnect.resolve();
    await peer.stop();
    relay.close();
  }
});

const allScopes = [
  "orchestration:read", "orchestration:operate", "settings:write", "providers:manage",
  "relay:read", "relay:write", "relay:configure", "access:read", "access:write",
  "environment:maintain", "diagnostics:read", "terminal:read", "terminal:operate",
  "preview:forward", "source-control:write", "filesystem:read", "filesystem:write",
];

const addConnect = async (page: Page) => {
  await page.getByTestId("ways-add").click();
  await page.getByTestId("ways-add-connect").click();
};

test("adding S1 Connect signs in and shows progress while the relay registers the machine", async ({ page }) => {
  const registering = Promise.withResolvers<void>();
  const allowRegister = Promise.withResolvers<void>();
  const relay = await fakeRelay({ approveDevice: true });
  const peer = await startPeer(relayFor(relay));
  try {
    await page.route(`${relay.issuer}/v1/client/environment-links`, async (route) => {
      registering.resolve();
      await allowRegister.promise;
      await route.continue();
    });
    await accountsFrom(page, relay);
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByTestId("settings-nav-machines").click();

    const line = peer.command("pair", "--label", "Linker", ...allScopes.flatMap((scope) => ["--scope", scope]))
      .split("\n").find((entry) => entry.startsWith("Pairing URL: "));
    await pairFromMachines(page, line!.slice("Pairing URL: ".length));

    await expect(page.getByTestId("connect-account")).toHaveCount(0);
    const state = page.getByTestId("way-connect");
    await expect(page.getByTestId("way-loopback")).toContainText("In use");
    await expect(state).toHaveCount(0);
    await addConnect(page);
    await registering.promise;
    await expect(page.getByTestId("connect-account")).toBeVisible();
    await expect(state).toContainText("Turning on…");
    await expect(page.getByTestId("way-connect-menu")).toHaveCount(0);
    allowRegister.resolve();
    await expect(state).toContainText("Ready", { timeout: 15_000 });
    await expect(page.getByTestId("way-connect-menu")).toHaveCount(1);
    await expect(page.getByTestId("way-loopback")).toContainText("In use");
    await page.getByTestId("ways-add").click();
    await expect(page.getByTestId("ways-add-link")).toBeVisible();
    await expect(page.getByTestId("ways-add-connect")).toHaveCount(0);
  } finally {
    allowRegister.resolve();
    await peer.stop();
    relay.close();
  }
});

test("a slow machine does not delay connecting to the other machines on the same account", async ({ page }) => {
  const held = Promise.withResolvers<void>();
  const release = Promise.withResolvers<void>();
  let paused: string | undefined;
  let pendingChecks = 0;
  const relay = await fakeRelay({
    approveDevice: true,
    reportStatus: async (status) => {
      if (status.environmentId === paused) {
        pendingChecks++;
        held.resolve();
        await release.promise;
      }
      return status;
    },
  });
  const config = relayFor(relay);
  const slow = await startPeer(config);
  const fast = await startPeer(config);
  const register = async (peer: typeof slow, name: string) => {
    await peer.run("environment", "name", name);
    await peer.run("connect", "login", "--headless");
    const { environment_id: id } = JSON.parse(await peer.run("connect", "link")) as { environment_id: string };
    await relay.untilReady(id);
    return id;
  };
  try {
    paused = await register(slow, "Offline lab");
    const online = await register(fast, "Available lab");
    const exchanges = new Map<string, number>();
    page.on("request", (request) => {
      if (request.url() === `${relay.issuer}/v1/client/dpop-token` && request.method() === "POST") {
        const scope = new URLSearchParams(request.postData() ?? "").get("scope") ?? "missing";
        exchanges.set(scope, (exchanges.get(scope) ?? 0) + 1);
      }
    });
    await accountsFrom(page, relay);
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("nav-settings").click();
    await id("settings-nav-machines").click();
    await id("machines-add").click();
    await id("add-machine-sign-in").click();
    await held.promise;
    await expect(id("add-machine-ready")).toContainText("Available lab is ready");
    await closeAddMachine(page);
    await expect(id(`env-map-node-${online}`)).toBeVisible();
    await id(`env-map-node-${online}`).click();
    await expect(id(`env-remote-status-${online}`)).toHaveText("Connected · S1 Connect");
    expect(exchanges.get("environment:status")).toBe(1);
    expect(exchanges.get("environment:connect")).toBe(1);
    let attempts = 0;
    await page.route(`${relay.issuer}/v1/environments/${paused}/connect`, async (route) => {
      if (route.request().method() === "POST" && ++attempts === 1) {
        await route.fulfill({ status: 401, json: { code: "auth_invalid", reason: "invalid_bearer" } });
      } else await route.continue();
    });
    expect(pendingChecks).toBe(1);
    await expect(id(`env-map-node-${paused}`)).toHaveCount(0);
    release.resolve();
    await expect(id(`env-map-node-${paused}`)).toBeVisible();
    await id(`env-map-node-${paused}`).click();
    await expect(id(`env-remote-status-${paused}`)).toHaveText("Connected · S1 Connect");
    expect(exchanges.get("environment:status")).toBe(1);
    expect(attempts).toBe(2);
    expect(exchanges.get("environment:connect")).toBe(2);
  } finally {
    release.resolve();
    await Promise.all([slow.stop(), fast.stop()]);
    relay.close();
  }
});

test("a machine that left the account says so and signs in again by itself once it is back", async ({ page }) => {
  const relay = await fakeRelay({ approveDevice: true });
  const peer = await startPeer(relayFor(relay));
  try {
    await peer.run("connect", "login", "--headless");
    const { environment_id: envId } = JSON.parse(await peer.run("connect", "link")) as { environment_id: string };
    await relay.untilReady(envId);
    await accountsFrom(page, relay);
    await page.goto("/");
    await page.getByTestId("nav-settings").click();
    await page.getByTestId("settings-nav-machines").click();
    await page.getByTestId("machines-add").click();
    await page.getByTestId("add-machine-sign-in").click();
    await expect(page.getByTestId("add-machine-ready")).toBeVisible();
    await page.getByTestId("add-machine-dismiss").click();
    const status = page.getByTestId(`env-remote-status-${envId}`);
    await expect(status).toHaveText("Connected · S1 Connect");

    await peer.run("connect", "unlink");
    await expect(status).toHaveText("No longer in your account");
    await expect(page.getByTestId(`env-remote-retry-${envId}`)).toHaveCount(0);
    await page.getByTestId(`env-remote-add-again-${envId}`).click();
    const dialog = page.getByTestId("add-machine");
    await expect(dialog).toContainText(/^Add .+ again/);
    await expect(page.getByTestId("add-machine-waiting")).toBeVisible();

    await peer.run("connect", "link");
    await relay.untilReady(envId);
    await expect(page.getByTestId("add-machine-ready")).toBeVisible({ timeout: 20_000 });
    await closeAddMachine(page);
    await expect(status).toHaveText("Connected · S1 Connect");
  } finally {
    await peer.stop();
    relay.close();
  }
});

test("a server that asks to join is one row until it is online and then opens by itself", async ({ page, baseURL }) => {
  const relay = await fakeRelay({ approveDevice: true });
  const [first, second] = await Promise.all([startPeer(relayFor(relay)), startPeer(relayFor(relay))]);
  const id = (key: string) => page.getByTestId(key);
  const ask = async (peer: Peer) => {
    const { environment_id: envId } = JSON.parse(await peer.run("connect", "status")) as { environment_id: string };
    const { requestId, code } = JSON.parse(await peer.run("connect", "--for", "owner@example.test", "--json")) as { requestId: string; code: string };
    return { envId, code, row: `connect-host-request-${requestId}`, codeId: `connect-host-request-code-${requestId}`, approve: `connect-host-request-add-${requestId}` };
  };
  try {
    await accountsFrom(page, relay);
    const app = new URL(baseURL!).host;
    await page.routeWebSocket((url) => url.host !== app && url.pathname === "/ws", (route) => {
      route.connectToServer().onMessage(mapRpcFrames((data: Buffer) => route.send(data), (frame) => {
        if (frame.result?.tunnel !== "online") return false;
        frame.result.tunnel = "starting";
        return true;
      }));
    });
    const inDialog = await ask(first);
    await page.goto("/");
    await openMachines(page);
    await id("machines-add").click();
    await id("add-machine-sign-in").click();
    const dialog = id("add-machine");
    await expect(dialog.getByTestId(inDialog.row)).toContainText("wants to join");
    await expect(dialog.getByTestId(inDialog.row)).toContainText(process.platform === "darwin" ? "macOS" : "Linux");
    await expect(dialog.getByTestId(inDialog.codeId)).toHaveText(inDialog.code);
    await dialog.getByTestId(inDialog.approve).click();
    await expect(dialog.getByTestId(inDialog.row)).toContainText("Approved. Connecting…");
    await expect(id("add-machine-ready")).toBeVisible({ timeout: 20_000 });
    await closeAddMachine(page);
    await expect(id(`env-remote-status-${inDialog.envId}`)).toHaveText("Connected · S1 Connect");
    await expect(id("way-connect")).toContainText("In use");

    const onPage = await ask(second);
    await id("connect-account").click();
    await id("connect-card-refresh").click();
    await expect(id(onPage.codeId)).toHaveText(onPage.code);
    const shown = await changesTo(page, shownOf, { request: onPage.row, machine: `env-map-node-${onPage.envId}` });
    await id(onPage.approve).click();
    await expect(id(`env-remote-status-${onPage.envId}`)).toHaveText("Connected · S1 Connect", { timeout: 20_000 });
    expect(await shown()).toEqual([["request"], ["machine"]]);
  } finally {
    await Promise.all([first.stop(), second.stop()]);
    relay.close();
  }
});

test("on a phone the code to compare is in view and Add machine stays put after sign-in", async ({ page }) => {
  const relay = await fakeRelay({ approveDevice: true });
  const peer = await startPeer(relayFor(relay));
  const id = (key: string) => page.getByTestId(key);
  try {
    const { requestId, code } = JSON.parse(await peer.run("connect", "--for", "owner@example.test", "--json")) as { requestId: string; code: string };
    await accountsFrom(page, relay);
    await page.goto("/");
    await openMachines(page);
    await page.setViewportSize({ width: 390, height: 844 });
    const add = () => id("machines-add").boundingBox();
    await expect.poll(async () => (await add())?.x ?? 1_200).toBeLessThan(390);
    const before = await add();
    await id("machines-add").click();
    await id("add-machine-sign-in").click();
    const shown = id("add-machine").getByTestId(`connect-host-request-code-${requestId}`);
    await expect(shown).toHaveText(code);
    await expect(shown).toBeInViewport({ ratio: 1 });
    await id("add-machine-dismiss").click();
    await expect(id("connect-account")).toBeVisible();
    expect(await add()).toEqual(before);
  } finally {
    await peer.stop();
    relay.close();
  }
});

test("turning S1 Connect off and on again shows each step once and no error", async ({ page }) => {
  const relay = await fakeRelay({ approveDevice: true });
  const peer = await startPeer(relayFor(relay));
  const id = (key: string) => page.getByTestId(key);
  try {
    await accountsFrom(page, relay);
    await page.goto("/");
    await openMachines(page);
    const line = peer.command("pair", ...allScopes.flatMap((scope) => ["--scope", scope])).split("\n").find((entry) => entry.startsWith("Pairing URL: "));
    await pairFromMachines(page, line!.slice("Pairing URL: ".length));
    const row = id("way-connect");
    const turnOff = async () => {
      await row.hover();
      await id("way-connect-menu").click();
      await id("way-connect-off").click();
    };
    await addConnect(page);
    await expect(row).toContainText("Ready", { timeout: 20_000 });
    const texts = await changesTo(page, rowOf, { row: "way-connect" });
    await turnOff();
    await expect(row).toHaveCount(0);
    await expect.poll(() => tunnelOf(peer), { timeout: 15_000 }).toBe("unlinked");
    await addConnect(page);
    await expect(row).toContainText("Ready", { timeout: 20_000 });
    const onTheWay = ["Almost ready…", "On. Checking the connection…"];
    const steps = (await texts()).map((text) => text.replace("S1 Connect", "")).filter((step) => !onTheWay.includes(step));
    expect(steps).toEqual(["Ready", "Turning off…", "gone", "Turning on…", "Ready"]);

    await id("connect-account").click();
    await id("connect-sign-out").click();
    await expect(id("connect-account")).toHaveCount(0);
    await expect(row).toBeVisible();
    await turnOff();
    await expect(row).toHaveCount(0);
    expect(await tunnelOf(peer)).toBe("unlink_pending");
    await page.route(`${relay.issuer}/oauth/device_authorization*`, (route) => route.abort());
    await addConnect(page);
    await expect(row).toContainText("S1 Connect can’t be reached right now");
    await row.hover();
    await id("way-connect-menu").click();
    await id("way-connect-give-up").click();
    await expect(row).toHaveCount(0);
    await addConnect(page);
    await expect(row).toContainText("S1 Connect can’t be reached right now");
    await page.unroute(`${relay.issuer}/oauth/device_authorization*`);
    await id("way-connect-again").click();
    await expect(row).toContainText("Ready", { timeout: 20_000 });
  } finally {
    await peer.stop();
    relay.close();
  }
});

test("a machine leaves the account with the app or from the account list and stops being reachable", async ({ page }) => {
  const relay = await fakeRelay({ approveDevice: true });
  const peer = await startPeer(relayFor(relay));
  const id = (key: string) => page.getByTestId(key);
  try {
    await peer.run("connect", "login", "--headless");
    const { environment_id: envId } = JSON.parse(await peer.run("connect", "link")) as { environment_id: string };
    await relay.untilReady(envId);
    await accountsFrom(page, relay);
    await page.goto("/");
    await openMachines(page);
    await id("machines-add").click();
    await id("add-machine-sign-in").click();
    await expect(id("add-machine-ready")).toBeVisible();
    await closeAddMachine(page);

    await id(`env-remote-menu-${envId}`).click();
    await id(`env-remote-forget-${envId}`).click();
    await expect(id("confirm-option")).toBeChecked();
    await id("confirm-accept").click();
    await expect(id("confirm-dialog")).toHaveCount(0);
    await expect(id(`env-remote-${envId}`)).toHaveCount(0);
    await expect.poll(() => tunnelOf(peer), { timeout: 15_000 }).toBe("unlinked");
    await expect(id(`connect-env-${envId}`)).toHaveCount(0);

    await peer.run("connect", "link");
    await relay.untilReady(envId);
    await id("connect-account").click();
    await id("connect-account-open").click();
    const listed = id(`connect-registered-${envId}`);
    await expect(listed).toBeVisible();
    await id(`connect-deregister-${envId}`).click();
    await id("confirm-accept").click();
    await expect(id("confirm-dialog")).toHaveCount(0);
    await expect(listed).toHaveCount(0);
    await expect.poll(() => tunnelOf(peer), { timeout: 15_000 }).toBe("unlinked");
    await expect(id("connect-account-dialog")).toBeVisible();
  } finally {
    await peer.stop();
    relay.close();
  }
});

test("approval chosen before S1 Connect is on is kept while the machine is linked", async ({ page }) => {
  const relay = await fakeRelay({ approveDevice: true });
  const peer = await startPeer(relayFor(relay));
  const id = (key: string) => page.getByTestId(key);
  const mutations: string[] = [];
  const owner = await observePeer(peer);
  const status = () => owner.call("connect.host", { action: "status" });
  try {
    await accountsFrom(page, relay);
    await page.routeWebSocket("**/s1-dev/socket?*", (socket) => {
      const server = socket.connectToServer();
      socket.onMessage(async (wire) => {
        const { id, op, params } = JSON.parse(String(wire));
        if (!["connect.host", "connect.proof", "connect.install", "connect.wait"].includes(op)) return server.send(wire);
        const operation = op === "connect.host" ? params.action : op;
        if (!["status", "connect.wait"].includes(operation)) mutations.push(operation);
        const result = await owner.call(op, params);
        socket.send(JSON.stringify({ id, ok: true, result }));
      });
    });
    await page.goto("/");
    await id("nav-settings").click();
    await id("settings-nav-machines").click();
    await expect(id("sharing-connect-switch")).not.toBeChecked();
    await id("way-connect-menu").click();
    await id("sharing-connect-approval").click();
    await expect.poll(async () => (await status()).require_approval).toBe(true);
    await id("sharing-connect-switch").click();
    await expect(id("connect-account")).toBeVisible();
    await expect(id("way-connect")).toContainText("Reachable from your other devices");
    expect(mutations).toEqual(["policy", "connect.proof", "connect.install"]);
    expect((await status()).require_approval).toBe(true);
  } finally {
    owner.close();
    await peer.stop();
    relay.close();
  }
});

for (const canChange of [true, false]) {
  test("revoking a Connect device respects the approval policy when policy writes are " + (canChange ? "allowed" : "unavailable"), async ({ page }) => {
    const id = (key: string) => page.getByTestId(key);
    const calls: string[] = [];
    const first = Promise.withResolvers<string>();
    const release = Promise.withResolvers<void>();
    const device = { key: "laptop", label: "Test laptop", requested_at: Date.now(), state: "approved" };
    const host = {
      environment_id: "fixture", tunnel: "online", revision: "1", require_approval: false,
      can_link: true, can_manage_devices: true, can_change_policy: canChange, devices: [device],
    };
    let reject = true;
    await page.routeWebSocket("**/s1-dev/socket?*", (socket) => {
      const server = socket.connectToServer();
      socket.onMessage(async (wire) => {
        const { id, op, params } = JSON.parse(String(wire));
        const reply = (result: object) => socket.send(JSON.stringify({ id, ok: true, result }));
        if (op === "remote.access") return reply({ clients: [], links: [], scopes: ["access:read", "access:write"] });
        if (op === "connect.wait") return;
        if (op !== "connect.host") return server.send(wire);
        if (params.action !== "status") {
          calls.push(params.action);
          first.resolve(params.action);
        }
        if (params.action === "policy" && reject) {
          await release.promise;
          return socket.send(JSON.stringify({ id, ok: false, error: { code: "insufficient_scope" } }));
        }
        if (params.action === "policy") host.require_approval = params.required;
        if (params.action === "revoke" && params.key === device.key) host.devices = [];
        reply(host);
      });
    });
    try {
      await page.goto("/");
      await id("nav-settings").click();
      await id("settings-nav-machines").click();
      await id("connect-device-revoke-laptop").click();
      const dialog = id("connect-revoke-dialog");
      const approval = id("connect-revoke-approval");
      const confirm = id("connect-revoke-confirm");
      if (!canChange) {
        await expect(approval).not.toBeChecked();
        await expect(approval).toBeDisabled();
        await confirm.click();
        await expect(dialog).not.toBeVisible();
        expect(calls).toEqual(["revoke"]);
      } else {
        await expect(approval).toBeChecked();
        await confirm.click();
        expect(await first.promise).toBe("policy");
        await expect(confirm).toBeDisabled();
        await expect(approval).toBeDisabled();
        release.resolve();
        await expect(id("connect-revoke-error")).toBeVisible();
        await expect(dialog).toBeVisible();
        expect(calls).toEqual(["policy"]);
        expect(host.devices).toHaveLength(1);
        reject = false;
        await confirm.click();
        await expect(dialog).not.toBeVisible();
        expect(calls).toEqual(["policy", "policy", "revoke"]);
        await id("way-connect-menu").click();
        await expect(id("sharing-connect-approval")).toBeChecked();
        await page.keyboard.press("Escape");
      }
      await expect(id("connect-device-revoke-laptop")).toHaveCount(0);
    } finally {
      release.resolve();
    }
  });
}

test("the banner and machine panel share one host subscription and a new request from the same device is visible", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  const device = { key: "laptop", label: "Test laptop", requested_at: Date.now(), state: "pending" };
  const host = {
    environment_id: "fixture", tunnel: "online", revision: "v1", require_approval: true,
    can_link: true, can_manage_devices: true, can_change_policy: true, devices: [device],
  };
  const denying = Promise.withResolvers<void>();
  const replyToDenial = Promise.withResolvers<void>();
  const waiting: (() => void)[] = [];
  const notify = (revision: string) => {
    host.revision = revision;
    for (const reply of waiting.splice(0)) reply();
  };
  await page.routeWebSocket("**/s1-dev/socket?*", (socket) => {
    const server = socket.connectToServer();
    socket.onMessage(async (wire) => {
      const { id, op, params } = JSON.parse(String(wire));
      const reply = (result: object) => socket.send(JSON.stringify({ id, ok: true, result }));
      if (op === "remote.access") return reply({ clients: [], links: [], scopes: ["access:read", "access:write"] });
      if (op === "connect.wait") {
        if (params !== host.revision) return reply({});
        waiting.push(() => reply({}));
        return;
      }
      if (op === "connect.host") {
        if (params.action === "deny") {
          denying.resolve();
          await replyToDenial.promise;
          host.devices = [];
        }
        return reply(host);
      }
      server.send(wire);
    });
  });
  await page.goto("/");
  const banner = id("connect-approval-prompt");
  await expect(banner).toContainText("Test laptop");
  await id("connect-approval-review").click();
  await expect(banner).toHaveCount(0);
  const row = id("connect-device-laptop");
  await expect(row).toBeVisible();
  await id("settings-nav-general").click();
  await id("settings-nav-machines").click();
  await expect(row).toBeVisible();
  expect.soft(waiting).toHaveLength(1);
  host.devices = [];
  notify("v2");
  await expect(row).toHaveCount(0);
  host.devices = [{ ...device, requested_at: device.requested_at + 60_000 }];
  notify("v3");
  await expect(row).toBeVisible();
  await expect(banner).toBeVisible();
  await id("connect-approval-deny").click();
  await denying.promise;
  try {
    await expect(id("connect-approval-approve")).toBeDisabled();
    await expect(id("connect-approval-deny")).toHaveAttribute("aria-busy", "true");
    await expect(id("connect-device-deny-laptop")).toHaveAttribute("aria-busy", "true");
    await expect(id("connect-device-approve-laptop")).not.toHaveAttribute("aria-busy", "true");
    await expect(id("connect-device-approve-laptop")).toBeDisabled();
    await expect(id("connect-device-deny-laptop")).toBeDisabled();
  } finally {
    replyToDenial.resolve();
  }
  await expect(banner).toHaveCount(0);
  await expect(row).toHaveCount(0);
});

test("switching to another connection keeps the S1 Connect row and follows it again without help", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  let waits = 0;
  const resumed = Promise.withResolvers<void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (socket) => {
    const server = socket.connectToServer();
    socket.onMessage((wire) => {
      const { id, op } = JSON.parse(String(wire));
      if (op === "connect.host") {
        socket.send(JSON.stringify({ id, ok: true, result: {
          environment_id: "fixture", tunnel: "online", revision: "active", require_approval: true,
          can_link: true, can_change_policy: true, can_manage_devices: true, devices: [],
        } }));
      } else if (op === "connect.wait") {
        if (++waits === 1) socket.send(JSON.stringify({ id, ok: false, error: { code: "disconnected" } }));
        else resumed.resolve();
      } else server.send(wire);
    });
  });
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-nav-machines").click();
  await expect(id("sharing-connect-switch")).toBeChecked();
  await resumed.promise;
  await expect(id("sharing-connect-switch")).toBeChecked();
  await expect(id("sharing-connect-retry")).toHaveCount(0);
});

test("a timeout following the host is recoverable and resumes exactly one subscription", async ({ page }) => {
  const id = (key: string) => page.getByTestId(key);
  let reads = 0;
  let waits = 0;
  const resumed = Promise.withResolvers<void>();
  await page.routeWebSocket("**/s1-dev/socket?*", (socket) => {
    const server = socket.connectToServer();
    socket.onMessage((wire) => {
      const { id, op } = JSON.parse(String(wire));
      if (op === "connect.host") {
        reads++;
        socket.send(JSON.stringify({ id, ok: true, result: {
          environment_id: "fixture", tunnel: "online", revision: "active", require_approval: true,
          can_link: true, can_change_policy: true, can_manage_devices: true, devices: [],
        } }));
      } else if (op === "connect.wait") {
        if (++waits === 1) socket.send(JSON.stringify({ id, ok: false, error: { code: "request_timeout" } }));
        else resumed.resolve();
      } else server.send(wire);
    });
  });
  await page.goto("/");
  await id("nav-settings").click();
  await id("settings-nav-machines").click();
  await expect(id("way-connect")).toContainText("No answer in time");
  await id("sharing-connect-retry").click();
  await expect(id("sharing-connect-switch")).toBeChecked();
  await resumed.promise;
  await id("settings-nav-general").click();
  await id("settings-nav-machines").click();
  await expect(id("sharing-connect-switch")).toBeChecked();
  expect({ reads, waits }).toEqual({ reads: 2, waits: 2 });
});
