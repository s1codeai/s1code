import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";
import { fakeRelay } from "../connect/relay.mjs";
import { observePeer, startPeer } from "./daemon";

const connector = fileURLToPath(new URL("../connect/cloudflared.mjs", import.meta.url));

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
  const peer = await startPeer({
    S1_CLOUDFLARED: connector,
    S1CODE_RELAY_URL: relay.issuer,
    S1CODE_CLERK_URL: relay.issuer,
    S1CODE_CLERK_CLIENT_ID: "s1-cli",
  });
  try {
    await peer.run("connect", "login", "--headless");
    const linked = JSON.parse(await peer.run("connect", "link")) as { environment_id: string };
    await relay.untilReady(linked.environment_id);
    await page.route(`${relay.issuer}/v1/environments/${linked.environment_id}/connect`, async (route) => {
      connecting.resolve();
      await allowConnect.promise;
      await route.continue();
    });

    await page.addInitScript((config) => {
      localStorage.setItem("nsh:dev.s1code.app:connect-config", config);
    }, JSON.stringify({ relay: relay.issuer, clerk: relay.issuer, clientId: "s1-web" }));
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByTestId("settings-nav-machines").click();

    await page.getByTestId("machines-add").click();
    await page.getByTestId("add-machine-sign-in").click();
    await expect(page.getByTestId("connect-account")).toBeVisible();
    await expect(page.getByTestId("connect-setup")).toBeVisible();
    await checking.promise;
    await expect(page.getByTestId(`connect-setup-env-${linked.environment_id}`)).toBeVisible();
    await page.getByTestId("connect-setup-done").click();
    await expect(page.getByTestId("connect-setup")).toBeHidden();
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

    await expect(page.getByTestId("sharing-connect-state")).toContainText("Reachable from your other devices");
    const approval = page.getByTestId("sharing-connect-approval");
    await approval.click();
    await expect(approval).toBeChecked();

    await page.getByTestId("connect-account").click();
    await page.getByTestId("connect-sign-out").click();
    await expect(page.getByTestId("connect-account-sign-in")).toBeVisible();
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

test("S1 Connect shows the switch as linking while the relay registers the machine", async ({ page }) => {
  const registering = Promise.withResolvers<void>();
  const allowRegister = Promise.withResolvers<void>();
  const relay = await fakeRelay({ approveDevice: true });
  const peer = await startPeer({
    S1_CLOUDFLARED: connector,
    S1CODE_RELAY_URL: relay.issuer,
    S1CODE_CLERK_URL: relay.issuer,
    S1CODE_CLERK_CLIENT_ID: "s1-cli",
  });
  try {
    await page.route(`${relay.issuer}/v1/client/environment-links`, async (route) => {
      registering.resolve();
      await allowRegister.promise;
      await route.continue();
    });
    await page.addInitScript((config) => {
      localStorage.setItem("nsh:dev.s1code.app:connect-config", config);
    }, JSON.stringify({ relay: relay.issuer, clerk: relay.issuer, clientId: "s1-web" }));
    await page.goto("/");
    await page.getByTestId("sidebar").getByRole("button", { name: "Settings", exact: true }).click();
    await page.getByTestId("settings-nav-machines").click();

    const line = peer.command("pair", "--label", "Linker", ...allScopes.flatMap((scope) => ["--scope", scope]))
      .split("\n").find((entry) => entry.startsWith("Pairing URL: "));
    await page.getByTestId("machines-add").click();
    await page.getByTestId("add-machine-link").click();
    const pairing = page.getByTestId("pair-dialog");
    await pairing.getByTestId("pair-link").locator("input").fill(line!.slice("Pairing URL: ".length));
    await pairing.getByTestId("pair-continue").click();
    await expect(pairing.getByTestId("pair-preview")).toBeVisible();
    await pairing.getByTestId("pair-device-name").locator("input").fill("Browser fixture");
    await pairing.getByTestId("pair-connect").click();
    await expect(pairing).toBeHidden();

    await page.getByTestId("connect-account-sign-in").click();
    await expect(page.getByTestId("connect-account")).toBeVisible();
    const setup = page.getByTestId("connect-setup");
    await expect(setup).toBeVisible();
    await setup.getByTestId(/^connect-setup-(later|done)$/).click();
    await expect(setup).toBeHidden();

    const state = page.getByTestId("sharing-connect-state");
    const toggle = page.getByTestId("sharing-connect-switch");
    await expect(toggle).not.toBeChecked();
    await expect(toggle).toBeEnabled();
    await toggle.click();
    await registering.promise;
    await expect(state).toContainText("Linking this machine…");
    await expect(toggle).toBeDisabled();
    allowRegister.resolve();
    await expect(state).toContainText("Reachable from your other devices");
    await expect(toggle).toBeChecked();
    await expect(toggle).toBeEnabled();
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
  const config = {
    S1_CLOUDFLARED: connector,
    S1CODE_RELAY_URL: relay.issuer,
    S1CODE_CLERK_URL: relay.issuer,
    S1CODE_CLERK_CLIENT_ID: "s1-cli",
  };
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
    await page.addInitScript((value) => {
      localStorage.setItem("nsh:dev.s1code.app:connect-config", value);
    }, JSON.stringify({ relay: relay.issuer, clerk: relay.issuer, clientId: "s1-web" }));
    await page.goto("/");
    const id = (name: string) => page.getByTestId(name);
    await id("nav-settings").click();
    await id("settings-nav-machines").click();
    await id("connect-account-sign-in").click();
    await held.promise;
    await expect(id(`connect-setup-env-${paused}`)).toBeVisible();
    await id("connect-setup-done").click();
    await expect(id("connect-setup")).toBeHidden();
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

for (const policy of ["requested", "already active", "unchanged while linking", "changed in another window"] as const) {
  test("S1 Connect setup protects device approval before publishing when approval is " + policy, async ({ page }) => {
    const required = policy !== "requested";
    const relay = await fakeRelay({ approveDevice: true });
    const peer = await startPeer({
      S1_CLOUDFLARED: connector,
      S1CODE_RELAY_URL: relay.issuer,
      S1CODE_CLERK_URL: relay.issuer,
      S1CODE_CLERK_CLIENT_ID: "s1-cli",
    });
    const release = Promise.withResolvers<void>();
    const first = Promise.withResolvers<string>();
    const id = (key: string) => page.getByTestId(key);
    const mutations: string[] = [];
    let reject = !required;
    const owner = await observePeer(peer);
    const status = () => owner.call("connect.host", { action: "status" });
    try {
      if (required) await owner.call("connect.host", { action: "policy", required: true });
      await page.addInitScript((config) => {
        localStorage.setItem("nsh:dev.s1code.app:connect-config", config);
      }, JSON.stringify({ relay: relay.issuer, clerk: relay.issuer, clientId: "s1-web" }));
      await page.routeWebSocket("**/s1-dev/socket?*", (socket) => {
        const server = socket.connectToServer();
        socket.onMessage(async (wire) => {
          const { id, op, params } = JSON.parse(String(wire));
          if (op === "connect.wait") return;
          if (!["connect.host", "connect.proof", "connect.install"].includes(op)) return server.send(wire);
          const operation = op === "connect.host" ? params.action : op;
          if (operation !== "status") {
            mutations.push(operation);
            first.resolve(operation);
          }
          if (operation === "policy" && reject) {
            await release.promise;
            return socket.send(JSON.stringify({ id, ok: false, error: { code: "insufficient_scope" } }));
          }
          if (operation === "connect.proof" && !(await status()).require_approval) {
            return socket.send(JSON.stringify({ id, ok: false, error: { code: "insufficient_scope" } }));
          }
          const result = await owner.call(op, params);
          socket.send(JSON.stringify({ id, ok: true, result }));
        });
      });
      await page.goto("/");
      await id("nav-settings").click();
      await id("settings-nav-machines").click();
      await id("connect-account-sign-in").click();
      const step = id("connect-setup");
      await expect(step).toBeVisible();
      const approval = id("connect-setup-approval");
      const next = id("connect-setup-continue");
      if (policy === "changed in another window") {
        await expect(approval).toBeChecked();
        await expect(approval).toBeDisabled();
        await owner.call("connect.host", { action: "policy", required: false });
        await next.click();
        await expect(id("connect-setup-error")).toBeVisible();
        expect(mutations).toEqual([]);
        await expect(id("connect-setup-error")).toContainText("Approval was turned off");
        expect((await status()).require_approval).toBe(false);
        await expect(approval).toBeChecked();
        await expect(approval).toBeEnabled();
        await next.click();
        await expect(id("connect-setup-done")).toBeVisible();
        expect(mutations).toEqual(["policy", "connect.proof", "connect.install"]);
        expect((await status()).require_approval).toBe(true);
      } else if (policy === "unchanged while linking") {
        await expect(approval).toBeChecked();
        await expect(approval).toBeDisabled();
        await next.click();
        await expect(id("connect-setup-done")).toBeVisible();
        expect(mutations).toEqual(["connect.proof", "connect.install"]);
        expect((await status()).require_approval).toBe(true);
      } else if (required) {
        await expect(approval).toBeChecked();
        await expect(approval).toBeDisabled();
        await id("connect-setup-publish").click();
        await next.click();
        await expect(id("connect-setup-done")).toBeVisible();
        expect(mutations).toEqual([]);
        expect((await status()).require_approval).toBe(true);
      } else {
        await approval.click();
        await expect(approval).toBeChecked();
        await next.click();
        expect(await first.promise).toBe("policy");
        await expect(next).toBeDisabled();
        await expect(approval).toBeDisabled();
        await expect(id("connect-setup-publish")).toBeDisabled();
        await page.keyboard.press("Escape");
        await expect(step).toBeVisible();
        release.resolve();
        await expect(id("connect-setup-error")).toBeVisible();
        expect(mutations).toEqual(["policy"]);
        expect((await status()).tunnel).toBe("unlinked");
        reject = false;
        await next.click();
        await expect(id("connect-setup-done")).toBeVisible();
        expect(mutations).toEqual(["policy", "policy", "connect.proof", "connect.install"]);
        expect((await status()).require_approval).toBe(true);
      }
      const optOut = step.getByRole("checkbox", { name: "Don't show this again" });
      await expect(optOut).toHaveCount(1);
      await optOut.click();
      await expect(id("connect-setup-hide")).toBeChecked();
      await id("connect-setup-done").click();
      await expect(step).not.toBeVisible();
    } finally {
      release.resolve();
      owner.close();
      await peer.stop();
      relay.close();
    }
  });
}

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
        await expect(id("sharing-connect-approval")).toBeChecked();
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
  await expect(id("sharing-connect-state")).toContainText("No answer in time");
  await id("sharing-connect-retry").click();
  await expect(id("sharing-connect-approval")).toBeChecked();
  await resumed.promise;
  await id("settings-nav-general").click();
  await id("settings-nav-machines").click();
  await expect(id("sharing-connect-switch")).toBeChecked();
  expect({ reads, waits }).toEqual({ reads: 2, waits: 2 });
});
