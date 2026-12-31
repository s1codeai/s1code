import { BlockList } from "node:net";
import { expect, test as base, type Page } from "@playwright/test";
import { mapRpcFrames } from "../connect/session.mjs";
import { changesTo, rowOf } from "./changes";
import { observePeer, startPeer, type Peer } from "./daemon";
import { closeAddMachine, connectedTo, deviceName, openDevices, openMachines, pairFromMachines } from "./pairing";
import { chooseScenario } from "./scenarios";

function localNetwork(page: Page) {
  const routes = new Map<string, string>();
  let reject: string | undefined;
  const refuseNext = (op: string) => { reject = op; };
  let tailscale: { on: boolean; running: boolean } | undefined;
  const runTailscale = (running = true) => { tailscale = { on: tailscale?.on ?? false, running }; };
  let hold: { op: string; ready: (send: () => void) => void } | undefined;
  const untilRequested = (op: string) => new Promise<() => void>((ready) => { hold = { op, ready }; });
  const register = async (invitation: URL, lan: boolean) => {
    const address = lan ? "http://192.168.1." + (20 + routes.size) : "https://machine-" + routes.size + ".example.invalid";
    routes.set(address, invitation.origin);
    await page.routeWebSocket((url) => url.host === invitation.host && url.pathname === "/ws", (socket) => {
      const peer = socket.connectToServer();
      const snapshots = new Set<string>();
      let gate: typeof hold;
      socket.onMessage(mapRpcFrames((data: Buffer) => {
        const paused = gate;
        gate = undefined;
        if (paused) paused.ready(() => peer.send(data));
        else peer.send(data);
      }, (frame) => {
        if (reject && frame.op === reject) {
          reject = undefined;
          frame.params = "invalid parameters";
          return true;
        }
        if (hold && frame.op === hold.op) {
          gate = hold;
          hold = undefined;
        }
        if (frame.op === "remote.access") snapshots.add(frame.id);
        if (tailscale && frame.op === "remote.tailnet_access.configure") {
          tailscale.on = frame.params.enabled;
          frame.op = "remote.echo";
          frame.params = {};
          return true;
        }
        if (frame.op !== "peer.create") return false;
        frame.params.urls = frame.params.urls.map((url: string) => routes.get(url) ?? url);
        return true;
      }));
      peer.onMessage(mapRpcFrames((data: Buffer) => socket.send(data), (frame) => {
        if (!snapshots.delete(frame.id) || !frame.result?.endpoints) return false;
        frame.result.endpoints.push({ origin: address, state: "ready" });
        if (tailscale) frame.result.tailnet_access = tailscale.on;
        if (tailscale?.on && tailscale.running) frame.result.endpoints.push({ origin: "http://100.64.0.9:4100", state: "ready" });
        return true;
      }));
    });
  };
  return { register, untilRequested, refuseNext, runTailscale };
}

function machineAccess(page: Page, peers: Peer[]) {
  const network = localNetwork(page);
  const tailnet = process.env.S1_WEB_TEST_PEER_IP;
  if (tailnet) {
    const range = new BlockList();
    range.addSubnet("100.64.0.0", 10);
    if (!range.check(tailnet)) throw new Error("Expected the local Tailscale IPv4 address");
  }
  const id = (name: string) => page.getByTestId(name);
  const addHost = async (name: string, lan: boolean, scopes: string[]) => {
    const peer = await startPeer(tailnet ? { S1_REMOTE_BIND: tailnet + ":0" } : {});
    peers.push(peer);
    await peer.run("environment", "name", name);
    const invitation = peer.invitation(...scopes);
    if (!tailnet) await network.register(invitation, lan);
    await pairFromMachines(page, invitation.href);
    const node = page.getByTestId(/^env-map-node-[0-9a-f]{8}-/).filter({ hasText: name });
    await expect(node).toHaveAttribute("aria-selected", "true");
    const env = (await node.getAttribute("data-testid"))!.slice("env-map-node-".length);
    const choose = async () => {
      await node.click();
      await expect(node).toHaveAttribute("aria-selected", "true");
      await expect(id("env-remote-" + env)).toContainText(name);
    };
    const grants = async () => (await peer.run("devices", "list")).split("\n").filter(line => line.includes("\tpaired\t"));
    return { peer, env, name, node, choose, grants };
  };
  const link = async (target: string) => {
    await id("peer-add-menu").click();
    await id("peer-add").click();
    await id("peer-target").click();
    await id("peer-target-" + target).click();
    await expect(id("peer-return")).not.toBeChecked();
    await expect(id("peer-confirm")).toBeEnabled();
  };
  const add = (name: string, ...scopes: string[]) => addHost(name, false, scopes);
  const addLan = (name: string) => addHost(name, true, []);
  return { add, addLan, link, id, hold: network.untilRequested, refuse: network.refuseNext, runTailscale: network.runTailscale };
}

const test = base.extend<{ machines: ReturnType<typeof machineAccess> }>({
  machines: async ({ page }, use) => {
    const peers: Peer[] = [];
    try {
      await page.goto("/");
      await openMachines(page);
      await use(machineAccess(page, peers));
    } finally {
      await Promise.all(peers.map((peer) => peer.stop()));
    }
  },
});

test("the heading owns Add machine and map help explains how agent access differs", async ({ page, machines }) => {
  const { add, id } = machines;
  await expect(id("env-map")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Add machine", exact: true })).toHaveCount(1);
  await id("machines-add").click();
  await expect(id("add-machine")).not.toContainText("SSH");
  await page.keyboard.press("Escape");
  await expect(id("add-machine")).toHaveCount(0);
  await add("Studio");
  await expect(id("env-map")).toBeVisible();
  await expect(id("env-map").getByRole("button", { name: "Add machine" })).toHaveCount(0);
  await id("env-map-help").click();
  await expect(id("env-map-instructions")).toContainText("MCP");
  await page.keyboard.press("Escape");
  await expect(id("env-map-instructions")).toHaveCount(0);
  await expect(id("env-map")).toBeVisible();
});

test("a private LAN link works without Connect and asks before sending credentials over HTTP", async ({ machines }) => {
  test.skip(!!process.env.S1_WEB_TEST_PEER_IP, "The LAN fixture uses loopback address mapping");
  const { add, addLan, id } = machines;
  const a = await add("Studio");
  const b = await addLan("Laptop");
  await a.choose();
  await id("peer-add-menu").click();
  await id("peer-add").click();
  await id("peer-target").click();
  await id("peer-target-" + b.env).click();
  await expect(id("peer-lan-trust")).toContainText("unencrypted");
  await expect(id("peer-confirm")).toBeDisabled();
  await id("peer-lan-trust").click();
  await expect(id("peer-confirm")).toBeEnabled();
  await id("peer-return").click();
  await expect(id("peer-lan-trust")).not.toBeChecked();
  await id("peer-lan-trust").click();
  await id("peer-confirm").click();
  await expect(id("peer-dialog")).toHaveCount(0);
  const row = `peer-level-${a.env}-${b.env}`;
  await expect(id(row)).toHaveText("Ask every time");
  await b.choose();
  await expect(id(row)).toHaveText("Ask every time");
});

test("loading access for a newly selected machine does not look like creating a device", async ({ machines }) => {
  test.skip(!!process.env.S1_WEB_TEST_PEER_IP, "This test controls RPC delivery");
  const { add, id, hold } = machines;
  const a = await add("Studio");
  const devices = id("sharing-devices");
  await expect(devices).toContainText("1 device");
  await id("env-map-node-local").click();
  await expect(id("env-remote-local")).toBeVisible();
  const reading = hold("remote.access");
  await a.choose();
  const release = await reading;
  try {
    await expect(devices).not.toContainText("device");
    await devices.click();
    await expect(id("sharing-create")).toBeDisabled();
    await expect(id("sharing-create")).not.toHaveAttribute("aria-busy", "true");
  } finally {
    release();
  }
  await expect(devices).toContainText("1 device");
  await expect(id("sharing-create")).toBeEnabled();
});

test("Tailscale shows as soon as it is added and leaves as soon as it is turned off, while the machine catches up", async ({ page, machines }) => {
  machines.runTailscale();
  await machines.add("Lab");
  const { id, hold } = machines;
  const row = id("way-tailnet");
  const add = async () => {
    await id("ways-add").click();
    await expect(id("ways-add-tailnet")).toContainText("Direct and fast inside your Tailscale network");
    await id("ways-add-tailnet").click();
  };
  await expect(id("way-loopback")).toContainText("In use");
  await expect(row).toHaveCount(0);
  const changes = await changesTo(page, rowOf, { row: "way-tailnet" });
  let confirmed = hold("remote.access");
  await add();
  let answer = await confirmed;
  await expect(row).toContainText("Turning on…");
  answer();
  await expect(row).toContainText("On. Checking the connection…");
  confirmed = hold("remote.access");
  await row.hover();
  await id("way-tailnet-menu").click();
  await id("way-tailnet-off").click();
  answer = await confirmed;
  await expect(row).toHaveCount(0);
  answer();
  const steps = (await changes()).map((text) => text.replace("Tailscale", ""));
  expect(steps).toEqual(["gone", "Turning on…", "On. Checking the connection…", "Turning off…", "gone"]);
  machines.runTailscale(false);
  await add();
  await expect(row).toContainText("Needs Tailscale running on that machine");
});

test("a failed link lookup is not displayed as zero grants and refresh recovers it", async ({ page, machines }) => {
  test.skip(!!process.env.S1_WEB_TEST_PEER_IP, "This test controls RPC delivery");
  const { add, id, refuse } = machines;
  const a = await add("Studio");
  await expect(id("env-map-handle-" + a.env)).toBeVisible();
  refuse("peer.list");
  await id("env-map-refresh").click();
  await expect(id("env-map-handle-" + a.env)).toHaveCount(0);
  await expect(id("env-map-note-" + a.env)).toHaveText("Links unavailable");
  await expect(id("env-map-summary")).toContainText("could not be checked");
  await id("env-map-refresh").click();
  await expect(id("env-map-handle-" + a.env)).toBeVisible();
  await expect(id("env-map-summary")).toHaveText(/^\d machines$/);
  await expect(page.locator(".nsh-error")).toHaveCount(0);
});

test("after a partial batch only the failed grant is retried", async ({ page, machines }) => {
  test.skip(!!process.env.S1_WEB_TEST_PEER_IP, "This test controls RPC delivery");
  const { add, id, refuse } = machines;
  const a = await add("Studio");
  const b = await add("Lab");
  const c = await add("Office");
  await id("env-map-batch").click();
  await id("env-map-from-" + a.env).click();
  await id("peer-batch-all").click();
  await expect(id("peer-batch-confirm")).toContainText("(2)");
  refuse("peer.create");
  await id("peer-batch-confirm").click();
  await expect(id("peer-batch-status")).toContainText("Linked 1 of 2");
  await expect(id("peer-batch-confirm")).toContainText("(1)");
  const bFirst = await b.grants();
  const cFirst = await c.grants();
  const linked = bFirst.length === 2 ? b : c;
  const first = linked === b ? bFirst : cFirst;
  await expect(id("peer-batch-pick-" + linked.env)).toBeDisabled();
  await id("peer-batch-confirm").click();
  await expect(id("peer-batch-status")).toContainText("All selected machines linked");
  await expect(id("peer-batch-confirm")).toHaveCount(0);
  expect(await linked.grants()).toEqual(first);
  expect(await b.grants()).toHaveLength(2);
  expect(await c.grants()).toHaveLength(2);
});

test("the map chooses a source, selects eligible machines and shows per-machine progress", async ({ page, machines }) => {
  test.skip(!!process.env.S1_WEB_TEST_PEER_IP, "This test controls RPC delivery");
  const { add, id, hold } = machines;
  const a = await add("Studio");
  const b = await add("Office");
  await id("env-map-peers").getByTestId("env-map-batch").click();
  await expect(id("env-map-from-" + a.env)).toContainText("From Studio");
  await expect(id("env-map-from-" + b.env)).toContainText("From Office");
  await id("env-map-from-" + a.env).click();
  await expect(id("peer-batch-dialog")).toContainText("Link machines from Studio");
  await expect(id("peer-batch-pick-" + b.env)).toBeEnabled();
  await expect(id("peer-batch-confirm")).toBeDisabled();
  await id("peer-batch-all").click();
  await expect(id("peer-batch-pick-" + b.env)).toBeChecked();
  await expect(id("peer-batch-confirm")).toContainText("(1)");
  await id("peer-batch-back").click();
  await id("peer-batch-all").click();
  await expect(id("peer-batch-pick-" + b.env)).not.toBeChecked();
  await expect(id("peer-batch-confirm")).toBeDisabled();
  await id("peer-batch-all").click();
  await expect(id("peer-batch-back")).not.toBeChecked();
  const blocked = hold("peer.create");
  await id("peer-batch-confirm").click();
  const release = await blocked;
  await expect(id("peer-batch-pick-" + b.env)).toContainText("Linking");
  await expect(id("peer-batch-close")).toBeDisabled();
  await expect(id("peer-batch-confirm")).toBeDisabled();
  await page.keyboard.press("Escape");
  await expect(id("peer-batch-dialog")).toBeVisible();
  release();
  await expect(id("peer-batch-pick-" + b.env)).toContainText("Linked");
  await expect(id("peer-batch-confirm")).toHaveCount(0);
  await id("peer-batch-close").click();
  expect(await a.grants()).toHaveLength(1);
  expect(await b.grants()).toHaveLength(2);
});

test("a two-way badge keeps each direction inspectable while one is being removed", async ({ page, machines }) => {
  test.skip(!!process.env.S1_WEB_TEST_PEER_IP, "This test controls RPC delivery");
  const { add, id, hold } = machines;
  const a = await add("Studio");
  const b = await add("Office");
  const badge = id("env-map-viewport").getByTestId(/^env-map-path-/);
  await id("env-map-handle-" + a.env).dragTo(b.node);
  await id("peer-return").click();
  const creating = hold("peer.create");
  await id("peer-confirm").click();
  const create = await creating;
  await expect(id("peer-confirm")).toBeDisabled();
  await expect(id("peer-cancel")).toBeDisabled();
  await expect(id("peer-dialog")).toContainText("Linking");
  await page.keyboard.press("ControlOrMeta+Enter");
  create();
  await expect(id("peer-dialog")).toHaveCount(0);
  await expect(id("notice-text")).toContainText("both ways");
  await expect(badge).toHaveAccessibleName(/↔/);
  await badge.click();
  const details = id("env-map-link-details");
  for (const label of ["Access", "Status", "Expires", "Address", "Linked", "Last reached"]) {
    await expect(details).toContainText(label);
  }
  await expect(details).toContainText("Studio");
  const unlink = id("env-map-unlink-" + a.env);
  await unlink.click();
  await id("confirm-cancel").click();
  await expect(unlink).toBeEnabled();
  const removing = hold("peer.remove");
  await unlink.click();
  await id("confirm-accept").click();
  const release = await removing;
  await expect(id("confirm-dialog")).toHaveCount(0);
  await expect(unlink).toBeDisabled();
  await expect(unlink).toContainText("Unlinking");
  await expect(id("env-map-renew-" + a.env)).toBeDisabled();
  await expect(id("env-map-unlink-" + b.env)).toBeEnabled();
  release();
  await expect(unlink).toHaveCount(0);
  await expect(badge).toHaveAccessibleName("Office → Studio");
  await expect(id("env-map-back")).toBeVisible();
  await details.getByRole("button", { name: "Studio", exact: true }).click();
  await expect(id("env-remote-" + a.env)).toBeVisible();
  await expect(details).toHaveCount(0);
  await badge.click();
  await id("env-map-back").click();
  await expect(id("peer-dialog")).toContainText("Link Studio to Office");
  await id("peer-cancel").click();
  await id("env-map-unlink-" + b.env).click();
  await id("confirm-accept").click();
  await expect(details).toHaveCount(0);
  await expect(badge).toHaveCount(0);
  await expect(id("env-map-summary")).toHaveText(/^\d machines$/);
  await expect(a.node).toBeVisible();
  await expect(b.node).toBeVisible();
});

test("the wire and badge open the same grant and a failed unlink is retryable in place", async ({ page, machines }) => {
  test.skip(!!process.env.S1_WEB_TEST_PEER_IP, "This test controls RPC delivery");
  const { add, id, refuse } = machines;
  const a = await add("Studio");
  const b = await add("Office");
  await id("env-map-handle-" + a.env).dragTo(b.node);
  await id("peer-confirm").click();
  const badge = id("env-map-viewport").getByTestId(/^env-map-path-/);
  await expect(badge).toHaveAccessibleName("Studio → Office");
  const upper = [await a.node.boundingBox(), await b.node.boundingBox()].sort((a, b) => a!.y - b!.y)[0]!;
  await page.mouse.click(upper.x - 7, upper.y + upper.height - 8);
  const details = id("env-map-link-details");
  await expect(details).toBeVisible();
  await expect(id("env-map-details")).toHaveCount(0);
  await b.peer.run("environment", "name", "Office upstairs");
  await expect(b.node).toContainText("Office upstairs");
  await expect(details).toBeVisible();
  await badge.click();
  await expect(details).toHaveCount(0);
  await badge.focus();
  await page.keyboard.press("Enter");
  await expect(details).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(details).toHaveCount(0);
  await expect(badge).toBeVisible();
  await expect(id("env-remote-" + b.env)).toBeVisible();
  await badge.click();
  const revoke = id("env-map-unlink-" + a.env);
  refuse("peer.remove");
  await revoke.click();
  await id("confirm-accept").click();
  await expect(id("env-map-notice")).toBeVisible();
  await expect(revoke).toBeEnabled();
  await expect(badge).toBeVisible();
  expect(await b.grants()).toHaveLength(2);
  await id("env-map-collapse").click();
  await expect(id("env-map-notice")).toHaveCount(0);
  await badge.click();
  await revoke.click();
  await id("confirm-accept").click();
  await expect(badge).toHaveCount(0);
  await expect(id("env-map-notice")).toHaveCount(0);
  expect(await b.grants()).toHaveLength(1);
});

test("a stale confirmation leaves the new grant in place even when both grants have the same permission", async ({ page, machines }) => {
  const { add, id } = machines;
  const a = await add("Studio");
  const b = await add("Office");
  await id("env-map-handle-" + a.env).dragTo(b.node);
  await id("peer-confirm").click();
  const badge = page.getByTestId(/^env-map-path-/);
  await badge.click();
  await id("env-map-unlink-" + a.env).click();
  await expect(id("confirm-dialog")).toBeVisible();
  const source = await observePeer(a.peer);
  const target = await observePeer(b.peer);
  try {
    const previous = (await source.call("peer.list"))[0];
    const access = "approval-required";
    const grant = await target.call("peer.issue", { label: "Another window", access });
    await source.call("peer.create", {
      access, urls: previous.urls, pairing_code: grant.code, expected_environment_id: b.env,
    });
    const current = (await source.call("peer.list"))[0];
    expect(current.grant_id).not.toBe(previous.grant_id);
    await id("confirm-accept").click();
    await expect(id("env-map-notice")).toContainText("This link changed");
    await expect(badge).toHaveAccessibleName("Studio → Office");
    expect((await source.call("peer.list"))[0].grant_id).toBe(current.grant_id);
    expect(await b.grants()).toHaveLength(2);
  } finally {
    source.close();
    target.close();
  }
});

test("dropping a machine handle selects both ends and waits for an explicit agent grant", async ({ page, machines }) => {
  const { add, id } = machines;
  const source = await add("Studio");
  const target = await add("Office");
  const handle = id("env-map-handle-" + source.env);
  await expect(handle).toBeVisible();
  await handle.dragTo(target.node);
  await expect(id("peer-dialog")).toContainText("Link Studio to Office");
  await expect(id("peer-target")).toHaveText("Office");
  await expect(id("peer-access")).toHaveText("Ask every time");
  await expect(id("peer-return")).not.toBeChecked();
  await id("peer-access").click();
  for (const level of ["readOnly", "approvalRequired", "autoAcceptEdits", "auto", "fullAccess"]) {
    await expect(id("peer-access-" + level)).toBeVisible();
  }
  await id("peer-access-readOnly").click();
  await id("peer-cancel").click();
  await expect(id("peer-dialog")).toHaveCount(0);
  expect(await target.grants()).toHaveLength(1);
  await handle.dragTo(source.node);
  await expect(id("peer-dialog")).toHaveCount(0);
  await handle.dragTo(target.node);
  await id("peer-confirm").click();
  await expect(id("peer-dialog")).toHaveCount(0);
  await expect(page.getByTestId(/^env-map-path-/)).toHaveAccessibleName("Studio → Office");
  expect(await source.grants()).toHaveLength(1);
  expect(await target.grants()).toHaveLength(2);
});

test("pairing an existing machine returns to its details even when no new row arrives", async ({ page, machines }) => {
  const { add, id } = machines;
  const saved = await add("Studio");
  await pairFromMachines(page, saved.peer.invitation().href);
  await expect(id("add-machine")).toHaveCount(0);
  await expect(saved.node).toHaveAttribute("aria-selected", "true");
  await expect(id("env-remote-" + saved.env)).toBeVisible();
  await expect(page.getByTestId(/^env-map-node-/).filter({ hasText: "Studio" })).toHaveCount(1);
});

test("a refused saved sign-in can be paired again in place only with the original machine", async ({ page, machines }) => {
  const { add, id } = machines;
  const saved = await add("Studio");
  const status = id("env-remote-status-" + saved.env);
  const pairAgain = id("env-pair-again-" + saved.env);
  await expect(status).toContainText("Connected");
  await expect(pairAgain).toHaveCount(0);
  const menu = id("env-remote-menu-" + saved.env);
  const pin = id("env-remote-pin-" + saved.env);
  await menu.click();
  await pin.click();
  await expect(pin).toBeHidden();
  const [device] = await saved.grants();
  await saved.peer.run("devices", "revoke", device.split("\t")[0]);
  await expect(status).toContainText("This device was removed");
  await expect(id("env-remote-request-" + saved.env)).toHaveCount(0);
  await expect(saved.node).not.toContainText("pairing code");
  await expect(pairAgain).toHaveAccessibleName("Sign in again");
  await expect(id("env-remote-retry-" + saved.env)).toHaveCount(0);
  await pairAgain.click();
  await expect(id("add-machine")).toContainText("Sign in to Studio again");
  const input = id("add-machine-link").locator("input");
  await expect(input).toHaveValue("");
  const other = await startPeer();
  try {
    await other.run("environment", "name", "Studio");
    await input.fill(other.invitation().href);
    await id("add-machine-submit").click();
    await expect(id("add-machine-error")).toContainText("A different machine");
    await expect(id("add-machine-ready")).toHaveCount(0);
    expect(await other.run("devices", "list")).not.toContain("\tpaired\t");
  } finally {
    await other.stop();
  }
  await closeAddMachine(page);
  await pairAgain.click();
  await expect(input).toHaveValue("");
  await input.fill(saved.peer.invitation().href);
  await id("add-machine-submit").click();
  await expect(id("add-machine-ready")).toContainText("Studio is ready");
  await closeAddMachine(page);
  await expect(status).toContainText("Connected");
  await expect(pairAgain).toHaveCount(0);
  await expect(saved.node).toHaveAttribute("aria-selected", "true");
  await expect(page.getByTestId(/^env-map-node-/).filter({ hasText: "Studio" })).toHaveCount(1);
  await menu.click();
  await expect(pin).toHaveText("Unpin");
});

test("reverse access is explicit, resets on permission changes and can be revoked independently", async ({ page, machines }) => {
  const { add, link, id } = machines;
  const a = await add("Aster");
  const b = await add("Birch");
  await a.choose();
  await link(b.env);
  const back = id("peer-return");
  const label = page.getByText("Also let agents on Birch access Aster", { exact: true });
  await label.click();
  await expect(back).toBeChecked();
  await expect(id("peer-confirm")).toHaveText("Link both ways");
  await id("peer-access").click();
  await id("peer-access-readOnly").click();
  await expect(back).not.toBeChecked();
  await expect(id("peer-confirm")).toHaveText("Link machine");
  await label.click();
  await expect(back).toBeChecked();
  await id("peer-cancel").click();
  await expect(id("peer-dialog")).toHaveCount(0);
  expect(await a.grants()).toHaveLength(1);
  expect(await b.grants()).toHaveLength(1);
  await link(b.env);
  await id("peer-access").click();
  await id("peer-access-readOnly").click();
  await back.click();
  await expect(id("peer-confirm")).toHaveText("Link both ways");
  await id("peer-confirm").click();
  await expect(id("peer-dialog")).toHaveCount(0);
  const there = id(`peer-level-${a.env}-${b.env}`);
  const returning = id(`peer-level-${b.env}-${a.env}`);
  await expect(there).toHaveText("Read only");
  expect(await a.grants()).toHaveLength(2);
  expect(await b.grants()).toHaveLength(2);
  await b.choose();
  await expect(returning).toHaveText("Read only");
  await returning.click();
  await id(`peer-level-${b.env}-${a.env}-none`).click();
  await expect(returning).toHaveCount(0);
  await expect(there).toHaveText("Read only");
  expect(await a.grants()).toHaveLength(1);
  expect(await b.grants()).toHaveLength(2);
  await page.reload();
  await openMachines(page);
  await b.choose();
  await expect(there).toHaveText("Read only");
  await expect(returning).toHaveCount(0);
  await a.choose();
  await expect(there).toHaveText("Read only");
  await page.getByTestId(/^env-map-path-/).click();
  await expect(id("env-map-back")).toBeVisible();
  await id("env-map-unlink-" + a.env).click();
  await id("confirm-accept").click();
  await expect(there).toHaveCount(0);
  await expect(page.getByTestId(/^env-map-path-/)).toHaveCount(0);
  expect(await b.grants()).toHaveLength(1);
  await openDevices(page);
  await expect(id("sharing-clients")).toContainText(deviceName + " (this device)");
});

test("a zoomed map links the dropped machine and list view keeps the same choices", async ({ page, machines }) => {
  const { add, id } = machines;
  const a = await add("Studio");
  const b = await add("Build server");
  await expect(id("env-map-plus")).toHaveCount(0);
  await b.node.focus();
  await page.keyboard.press("=");
  await expect(id("env-map-fit")).toHaveText("125%");
  await id("env-map-handle-" + a.env).dragTo(b.node);
  await expect(id("peer-target")).toHaveText("Build server");
  await id("peer-cancel").click();
  await id("env-map-center").click();
  await expect(id("env-map-fit")).toHaveCount(0);
  await id("env-map-list").click();
  await expect(id("env-map-viewport")).not.toContainText("This app");
  await id("env-map-handle-" + b.env).click();
  await expect(id("peer-dialog")).toContainText("Link from Build server");
  await id("peer-cancel").click();
  await id("env-map-graph").click();
  await expect(id("env-map-wire-" + b.env + "-up")).toBeVisible();
  await expect(page.locator(".nsh-error")).toHaveCount(0);
});

test("shift-selected targets open a batch with no reverse grant and no hidden participants", async ({ page, machines }) => {
  const { add, id } = machines;
  const a = await add("Office");
  const b = await add("Build");
  const c = await add("Lab");
  await b.node.click({ modifiers: ["Shift"] });
  await c.node.click({ modifiers: ["Shift"] });
  await expect(id("env-map-deselect")).toContainText("2");
  await id("env-map-handle-" + a.env).dragTo(b.node);
  await expect(id("peer-batch-dialog")).toBeVisible();
  await expect(id("peer-batch-pick-" + b.env)).toBeChecked();
  await expect(id("peer-batch-pick-" + c.env)).toBeChecked();
  await expect(id("peer-batch-pick-" + a.env)).toHaveCount(0);
  await expect(id("peer-batch-back")).not.toBeChecked();
  await id("peer-batch-close").click();
  await id("env-map-deselect").click();
  await expect(id("env-map-deselect")).toHaveCount(0);
  const rows = await Promise.all([a, b, c].map(async ({ node, env }) => ({ env, ...((await node.boundingBox())!) })));
  const [first, last, outside] = rows.sort((left, right) => left.y - right.y);
  const top = first.y;
  const bottom = last.y + last.height;
  await page.keyboard.down("Shift");
  try {
    await page.mouse.move(first.x - 16, top - 5);
    await page.mouse.down();
    await page.mouse.move(first.x + 50, bottom + 5, { steps: 10 });
    await expect(id("env-map-selection")).toBeVisible();
    await page.mouse.up();
  } finally {
    await page.keyboard.up("Shift");
  }
  await expect(id("env-map-deselect")).toContainText("2");
  await id("env-map-handle-" + outside.env).click();
  await expect(id("peer-batch-dialog")).toBeVisible();
  await expect(id("peer-batch-pick-" + first.env)).toBeChecked();
  await expect(id("peer-batch-pick-" + last.env)).toBeChecked();
  await expect(id("peer-batch-pick-" + outside.env)).toHaveCount(0);
  await expect(id("peer-batch-back")).not.toBeChecked();
  await id("peer-batch-close").click();
  expect(await b.grants()).toHaveLength(1);
  expect(await c.grants()).toHaveLength(1);
  await expect(page.locator(".nsh-error")).toHaveCount(0);
});

test("a disconnected drop keeps the destination while switching to a code and reconnecting", async ({ page, machines }) => {
  const { add, id } = machines;
  const source = await add("Office");
  const target = await add("Laptop");
  await id("env-remote-menu-" + target.env).click();
  await id("env-remote-switch-" + target.env).click();
  await expect(id("env-map-wire-" + target.env + "-off")).toBeVisible();
  await expect(id("env-map-handle-" + target.env)).toHaveCount(0);
  await id("env-map-handle-" + source.env).dragTo(target.node);
  await expect(id("peer-offline")).toContainText("Laptop");
  await expect(id("peer-target")).toHaveText("Laptop");
  await expect(id("peer-confirm")).toBeDisabled();
  await expect(id("peer-code")).toHaveCount(0);
  await id("peer-paste").click();
  await id("peer-code").locator("input").fill("DISCARDED");
  await id("peer-paste").click();
  await expect(id("peer-offline")).toBeVisible();
  await id("peer-reconnect").click();
  await expect(id("peer-offline")).toHaveCount(0);
  await expect(id("peer-return")).not.toBeChecked();
  await expect(id("peer-confirm")).toBeEnabled();
  await expect(id("peer-target")).toHaveText("Laptop");
  await id("peer-cancel").click();
  expect(await source.grants()).toHaveLength(1);
  expect(await target.grants()).toHaveLength(1);
});

test("the last of two quick access choices wins", async ({ machines }) => {
  test.skip(!!process.env.S1_WEB_TEST_PEER_IP, "This test controls RPC delivery");
  const { add, link, id, hold } = machines;
  const a = await add("Aster");
  const b = await add("Birch");
  await a.choose();
  await link(b.env);
  await id("peer-confirm").click();
  const row = `peer-level-${a.env}-${b.env}`;
  await expect(id(row)).toHaveText("Ask every time");
  const choose = async (level: string) => {
    await id(row).click();
    await id(`${row}-${level}`).click();
  };
  const requested = hold("peer.create");
  await choose("readOnly");
  const answer = await requested;
  await expect(id(row)).toHaveText("Read only");
  await choose("none");
  await expect(id(row)).toHaveText("Not allowed");
  answer();
  await expect.poll(async () => (await b.grants()).length).toBe(1);
  await expect(id(row)).toHaveCount(0);
});

test("a link being set up keeps its choices while the machines answer and change", async ({ machines }) => {
  test.skip(!!process.env.S1_WEB_TEST_PEER_IP, "This test controls RPC delivery");
  const { add, link, id, hold } = machines;
  const a = await add("Aster");
  const b = await add("Birch");
  await a.choose();
  await link(b.env);
  const requested = hold("remote.access");
  await id("peer-access").click();
  await id("peer-access-readOnly").click();
  const answer = await requested;
  await id("peer-return").click();
  await expect(id("peer-confirm")).toHaveText("Link both ways");
  await expect(id("peer-confirm")).toBeDisabled();
  answer();
  await expect(id("peer-confirm")).toBeEnabled();
  await expect(id("peer-return")).toBeChecked();
  await a.peer.run("environment", "name", "Aster upstairs");
  await expect(a.node).toContainText("Aster upstairs");
  await expect(id("peer-return")).toBeChecked();
  await id("peer-confirm").click();
  await expect(id("peer-dialog")).toHaveCount(0);
  expect(await a.grants()).toHaveLength(2);
  expect(await b.grants()).toHaveLength(2);
});

test("a batch links only selected machines and clears consent whenever the set changes", async ({ page, machines }) => {
  const { add, id } = machines;
  const a = await add("Aster");
  const b = await add("Birch");
  const c = await add("Cedar");
  await a.choose();
  await id("peer-add-menu").click();
  await id("peer-batch").click();
  const dialog = id("peer-batch-dialog");
  const confirm = id("peer-batch-confirm");
  const back = id("peer-batch-back");
  await expect(confirm).toBeDisabled();
  await expect(id("peer-batch-pick-" + b.env)).toBeEnabled();
  await id("peer-batch-pick-" + b.env).click();
  await expect(back).not.toBeChecked();
  await dialog.getByText("Also link back where possible (1)", { exact: true }).click();
  await expect(back).toBeChecked();
  await id("peer-batch-pick-" + c.env).click();
  await expect(back).not.toBeChecked();
  await expect(confirm).toContainText("(2)");
  await confirm.click();
  await expect(id("peer-batch-close")).toHaveText("Done");
  await expect(confirm).toHaveCount(0);
  await id("peer-batch-close").click();
  await expect(dialog).not.toBeVisible();
  for (const target of [b, c]) {
    await expect(id(`peer-level-${a.env}-${target.env}`)).toHaveText("Ask every time");
    expect(await target.grants()).toHaveLength(2);
  }
  expect(await a.grants()).toHaveLength(1);
  await expect(page.getByTestId(/^env-map-path-/)).toHaveCount(2);
  await c.choose();
  const allowed = id(`peer-level-${a.env}-${c.env}`);
  await expect(allowed).toHaveText("Ask every time");
  await openDevices(page);
  await expect(id("sharing-clients")).not.toContainText("Aster");
  await allowed.click();
  await id(`peer-level-${a.env}-${c.env}-none`).click();
  await expect(allowed).toHaveCount(0);
  expect(await c.grants()).toHaveLength(1);
  await expect(id("env-remote-status-" + c.env)).toContainText("Connected");
  await expect(page.getByTestId(/^env-map-path-/)).toHaveCount(1);
  await b.choose();
  await expect(id(`peer-level-${a.env}-${b.env}`)).toHaveText("Ask every time");
});

test("a machine that allows agents links the one that asks, and one that asks first waits for the user", async ({ page, machines }) => {
  const { add, id } = machines;
  const office = await add("Office");
  const build = await add("Build host");
  const ask = async () => {
    await id("new-input").locator("textarea").fill("Use the build host");
    await id("new-send").click();
    const card = page.getByTestId(/^link-card-/);
    await expect(card).toContainText("Run the tests on another machine.", { timeout: 25_000 });
    return card;
  };
  await id("settings-back").click();
  await id("nav-new").click();
  await id("new-project-menu").hover();
  await id("new-project-clear").click();
  await id("new-project-menu").click();
  await id("new-run-on-" + office.env).click();
  await chooseScenario(page, "link-machine");
  const waiting = await ask();
  await expect(id("link-request-choose")).toBeEnabled();
  await expect(waiting).toContainText("Link a machine for agents on Office");
  await id("link-request-decline").click();
  await expect(waiting).toContainText("Machine link declined");

  await openMachines(page);
  await build.choose();
  await id("peer-policy").click();
  await id("peer-policy-allow").click();
  await expect(id("peer-policy")).toHaveText("Allow");
  await id("settings-back").click();
  await id("nav-new").click();
  await expect(await ask()).toContainText("Linked", { timeout: 15_000 });
  await openMachines(page);
  await build.choose();
  await expect(id(`peer-level-${office.env}-${build.env}`)).toHaveText("Read only");
});

test("a device that pairs again keeps one row, and once removed it stays out", async ({ page, browser, baseURL, machines }) => {
  const { add, id } = machines;
  const host = await add("Aster");
  const context = await browser.newContext({ baseURL });
  try {
    const viewer = await context.newPage();
    await viewer.goto("/");
    await openMachines(viewer);
    const status = viewer.getByTestId("env-remote-status-" + host.env);
    const pair = async () => {
      const invite = host.peer.invitation();
      const opened = connectedTo(viewer, invite.host);
      await pairFromMachines(viewer, invite.href);
      await expect(status).toContainText("Connected");
      return opened;
    };
    const first = await pair();
    const closed = first.waitForEvent("close");
    const second = await pair();
    await closed;
    await id("env-map-node-local").click();
    await host.choose();
    await openDevices(page);
    const remove = page.getByTestId(/^sharing-client-revoke-/);
    await expect(remove).toHaveCount(1);
    await remove.click();
    await expect(id("confirm-dialog")).toContainText("can’t come back on its own");
    const disconnected = second.waitForEvent("close");
    await id("confirm-accept").click();
    await disconnected;
    await expect(remove).toHaveCount(0);
    await expect(status).toContainText("This device was removed");
    await expect(viewer.getByTestId("env-pair-again-" + host.env)).toBeVisible();
    await expect(id("env-remote-status-" + host.env)).toContainText("Connected");
  } finally {
    await context.close();
  }
});

test("removing every other device requires confirmation and keeps the current device connected", async ({ page, browser, baseURL, machines }) => {
  const { add, id } = machines;
  const a = await add("Aster");
  const guest = await browser.newContext({ baseURL });
  try {
    const other = await guest.newPage();
    await other.goto("/");
    await openMachines(other);
    await pairFromMachines(other, a.peer.invitation().href);
    await openDevices(other);
    await expect(other.getByTestId("sharing-clients")).toContainText(deviceName + " (this device)");
    await id("env-map-node-local").click();
    await a.choose();
    await openDevices(page);
    await expect(id("sharing-revoke-others")).toHaveCount(0);
    const namesake = id("sharing-clients").getByText(deviceName, { exact: true });
    await expect(namesake).toBeVisible();
    const onlyOther = page.getByTestId(/^sharing-client-revoke-/);
    const otherRow = page.getByTestId(/^sharing-client-/).filter({ has: onlyOther });
    await expect(otherRow).toContainText("Added directly · Online");
    await expect(onlyOther).toHaveAccessibleName("Remove " + deviceName);
    await onlyOther.click();
    await expect(id("confirm-target")).toContainText(deviceName);
    await id("confirm-cancel").click();
    await expect(id("confirm-dialog")).toHaveCount(0);
    await id("sharing-create").click();
    await id("sharing-label").getByRole("textbox").fill("Waiting laptop");
    await id("sharing-create-link").click();
    await id("sharing-create-close").click();
    const invite = id("sharing-clients").getByText("Waiting laptop", { exact: true });
    await expect(invite).toBeVisible();
    const revoke = id("sharing-revoke-others");
    await revoke.click();
    await expect(id("confirm-cancel")).toBeFocused();
    await expect(page.getByText(/unused invite links end too/)).toBeVisible();
    await id("confirm-cancel").click();
    await expect(invite).toBeVisible();
    expect(await a.grants()).toHaveLength(2);
    await revoke.click();
    await id("confirm-accept").click();
    await expect(revoke).toHaveCount(0);
    await expect(invite).toHaveCount(0);
    await expect(id("env-remote-status-" + a.env)).toContainText("Connected");
    await expect(id("sharing-clients")).toContainText(deviceName + " (this device)");
    expect(await a.grants()).toHaveLength(1);
  } finally {
    await guest.close();
  }
});

test("an expired invite stops offering a code, link or QR and leaves the pending list", async ({ page, machines }) => {
  await page.clock.install();
  const { add, id } = machines;
  await add("Aster");
  await openDevices(page);
  await id("sharing-create").click();
  await id("sharing-label").getByRole("textbox").fill("Reader");
  await id("sharing-access-readOnly").click();
  await id("sharing-create-link").click();
  const pending = page.getByTestId(/^sharing-link-(?!revoke)/).filter({ hasText: "Reader" });
  await expect(pending).toContainText("Read only");
  await expect(id("sharing-issued")).toContainText("Each link works once");
  await page.mouse.click(6, 6);
  await expect(id("sharing-copy-code").first()).toBeVisible();
  await page.clock.fastForward(301_000);
  await expect(id("sharing-copy-code")).toHaveCount(0);
  await expect(id("sharing-copy-link")).toHaveCount(0);
  await expect(id("sharing-qr")).toHaveCount(0);
  await expect(id("sharing-issued-expired")).toBeVisible();
  await expect(pending).toHaveCount(0);
  await expect(id("sharing-create-link")).toHaveText("Create a new link");
  await page.clock.setFixedTime(new Date());
  await id("sharing-create-link").click();
  await expect(id("sharing-issued")).toBeVisible();
  await expect(id("sharing-copy-code").first()).toBeVisible();
  await id("sharing-create-close").click();
  await expect(id("sharing-create-dialog")).toHaveCount(0);
  await expect(id("sharing-create")).toBeEnabled();
});

async function receiveInvite(page: Page, guest: Page) {
  const copied = Promise.withResolvers<string>();
  await page.exposeFunction("receivePairingLink", (url: string) => copied.resolve(url));
  await page.evaluate(() => {
    const execCommand = document.execCommand.bind(document);
    document.execCommand = (command, ...args) => command !== "copy" && execCommand(command, ...args);
    const receiver = window as Window & { receivePairingLink?: (text: string) => Promise<void> };
    navigator.clipboard.writeText = (text) => receiver.receivePairingLink!(text);
  });
  await page.getByTestId("sharing-copy-link").first().click();
  await guest.goto("/");
  await openMachines(guest);
  const link = await copied.promise;
  const connected = connectedTo(guest, new URL(link).host);
  await pairFromMachines(guest, link);
  return connected;
}

test("a consumed code is retired on the issuing screen and replaced by the connected device", async ({ page, machines, browser, baseURL }) => {
  await page.clock.install();
  const { id, add } = machines;
  const host = await add("Aster");
  await openDevices(page);
  await id("sharing-create").click();
  await id("sharing-label").getByRole("textbox").fill("Viewer");
  await id("sharing-access-readOnly").click();
  await id("sharing-create-link").click();
  const pending = page.getByTestId(/^sharing-link-(?!revoke)/).filter({ hasText: "Viewer" });
  await expect(pending).toBeVisible();
  const guest = await browser.newContext({ baseURL });
  try {
    const recipient = await guest.newPage();
    const remote = await receiveInvite(page, recipient);
    await expect(recipient.getByTestId(/^env-permissions-/)).toContainText("Read only");
    await page.clock.fastForward(5_000);
    await expect(id("sharing-copy-code")).toHaveCount(0);
    await expect(id("sharing-issued-inactive")).toBeVisible();
    await expect(pending).toHaveCount(0);
    await id("sharing-create-close").click();
    const revoke = page.getByTestId(/^sharing-client-revoke-/);
    await revoke.click();
    await expect(id("confirm-cancel")).toBeFocused();
    await expect(page.getByText(/can’t come back on its own/)).toBeVisible();
    await id("confirm-cancel").click();
    expect(remote.isClosed()).toBe(false);
    expect(await host.grants()).toHaveLength(2);
    await revoke.click();
    const disconnected = remote.waitForEvent("close");
    await id("confirm-accept").click();
    await disconnected;
    await expect(revoke).toHaveCount(0);
    await expect(id("env-remote-status-" + host.env)).toContainText("Connected");
    expect(await host.grants()).toHaveLength(1);
  } finally {
    await guest.close();
  }
});

test("a custom invite grants only the selected permissions and terminal controls stay consistent", async ({ page, machines, browser, baseURL }) => {
  const { add, id } = machines;
  await add("Aster");
  await openDevices(page);
  await id("sharing-create").click();
  await id("sharing-access-readOnly").click();
  await expect(id("sharing-access-custom")).toBeVisible();
  await id("sharing-access-custom").click();
  const scope = (name: string) => id("sharing-scope-" + name);
  await expect(scope("read")).toBeChecked();
  await expect(scope("read")).toBeDisabled();
  await expect(scope("operate")).not.toBeChecked();
  await expect(scope("accessWrite")).not.toBeChecked();
  await scope("terminalRead").click();
  await expect(scope("terminalRead")).not.toBeChecked();
  await scope("terminalOperate").click();
  await expect(scope("terminalRead")).toBeChecked();
  await expect(scope("terminalOperate")).toBeChecked();
  await expect(id("sharing-command-warning")).toBeVisible();
  await scope("terminalRead").click();
  await expect(scope("terminalOperate")).not.toBeChecked();
  await expect(id("sharing-command-warning")).toHaveCount(0);
  await scope("settings").click();
  await expect(scope("settings")).toBeChecked();
  await id("sharing-create-link").click();
  const guest = await browser.newContext({ baseURL });
  try {
    const recipient = await guest.newPage();
    await receiveInvite(page, recipient);
    await expect(recipient.getByTestId(/^env-permissions-/)).toContainText("Custom");
    await expect(recipient.getByTestId("sharing-create")).toHaveCount(0);
    await recipient.getByTestId("settings-nav-chat").click();
    await expect(recipient.getByTestId("setting-follow-up-queue")).toBeEnabled();
    await id("sharing-create-close").click();
    await id("settings-nav-chat").click();
    const steer = id("setting-follow-up-steer");
    await expect(steer).not.toHaveAttribute("aria-selected", "true");
    await recipient.getByTestId("setting-follow-up-steer").click();
    await expect(steer).toHaveAttribute("aria-selected", "true");
    await recipient.reload();
    await openMachines(recipient);
    await recipient.getByTestId(/^env-map-node-[0-9a-f]{8}-/).click();
    await expect(recipient.getByTestId(/^env-permissions-/)).toContainText("Custom");
    await recipient.getByTestId("settings-nav-chat").click();
    await expect(recipient.getByTestId("setting-follow-up-steer")).toHaveAttribute("aria-selected", "true");
    await recipient.getByTestId("settings-nav-agents").click();
    await expect(recipient.getByTestId(/^provider-toggle-/).first()).toHaveAttribute("aria-disabled", "true");
    await recipient.getByTestId("settings-nav-browser").click();
    await expect(recipient.getByTestId("setting-browser-access")).toBeDisabled();
  } finally {
    await guest.close();
  }
});

test("limited issuers cannot offer permissions that were never granted to them", async ({ page, machines }) => {
  const { add, id } = machines;
  await add("Birch", "orchestration:read", "access:read", "access:write", "settings:write");
  await openDevices(page);
  await id("sharing-create").click();
  await expect(id("sharing-access-limited")).toBeVisible();
  await id("sharing-access-custom").click();
  await expect(id("sharing-scope-settings")).toBeChecked();
  await expect(id("sharing-scope-terminalOperate")).toHaveCount(0);
  await expect(id("sharing-scope-providers")).toHaveCount(0);
  await expect(id("sharing-scope-relayConfigure")).toHaveCount(0);
  await id("sharing-access-readOnly").click();
  await id("sharing-access-custom").click();
  await expect(id("sharing-scope-read")).toBeChecked();
  await expect(id("sharing-scope-settings")).not.toBeChecked();
  await expect(id("sharing-scope-accessWrite")).not.toBeChecked();
  await id("sharing-create-cancel").click();
  await expect(id("sharing-create-dialog")).not.toBeVisible();
});

test("on a phone long permission lists scroll between a fixed dialog title and reachable actions", async ({ page, machines }) => {
  const { add, id } = machines;
  await add("Aster");
  await page.setViewportSize({ width: 360, height: 540 });
  await openDevices(page);
  await id("sharing-create").click();
  await id("sharing-access-custom").click();
  const cancel = id("sharing-create-cancel");
  const create = id("sharing-create-link");
  await expect(cancel).toBeInViewport({ ratio: 1 });
  await expect(create).toBeInViewport({ ratio: 1 });
  const bottom = id("sharing-scope-relayWrite");
  await bottom.click();
  await expect(bottom).not.toBeChecked();
  await expect(bottom).toBeInViewport();
  await expect(id("sharing-create-dialog").getByTestId("dialog-title")).toBeInViewport();
  await expect(create).toBeInViewport({ ratio: 1 });
  await cancel.click();
  await expect(id("sharing-create-dialog")).toBeHidden();
});
