import assert from "node:assert/strict";
import test from "node:test";
import { peer } from "./peers.mjs";
import { fakeRelay } from "./relay.mjs";
import { observePeer } from "./session.mjs";

async function pair(t) {
  const relay = await fakeRelay();
  t.after(() => relay.close());
  const [host, viewer] = await Promise.all([peer(t, relay), peer(t, relay)]);
  const { environment_id: id } = JSON.parse(await host.cmd("link"));
  await relay.untilReady(id);
  const admin = await observePeer(host);
  t.after(admin.close);
  const join = (...args) => viewer.cmd("join", id, ...args);
  const status = async () => JSON.parse(await host.cmd("status"));
  const allow = async () => {
    const waiting = (await status()).devices.filter((device) => device.state === "pending");
    assert.equal(waiting.length, 1);
    await host.cmd("approve", waiting[0].key);
  };
  return { relay, host, viewer, id, admin, join, status, allow };
}

test("turning S1 Connect off and on again keeps the devices that were allowed", { timeout: 30_000 }, async (t) => {
  const { relay, host, id, join, status, allow } = await pair(t);
  await host.cmd("approval", "true");
  await assert.rejects(join(), /approval_pending/);
  await allow();
  await join();
  await host.cmd("unlink");
  await host.cmd("link");
  await relay.untilReady(id);
  await join();
  assert.equal((await status()).require_approval, true);
});

test("asking about new devices leaves the ones already in use alone", { timeout: 30_000 }, async (t) => {
  const { host, join } = await pair(t);
  await join();
  await host.cmd("approval", "true");
  await join();
});

test("a waiting device comes in as soon as new devices are welcome again", { timeout: 30_000 }, async (t) => {
  const { host, join } = await pair(t);
  await host.cmd("approval", "true");
  await assert.rejects(join(), /approval_pending/);
  await host.cmd("approval", "false");
  await join();
});

test("one device is one row under its own name, however often it connects", { timeout: 30_000 }, async (t) => {
  const { admin, join } = await pair(t);
  await join("--label", "Studio MacBook");
  await join("--label", "Studio MacBook");
  await join("--label", "Studio MacBook Pro");
  const access = await admin.call("remote.access");
  assert.deepEqual(access.links, []);
  assert.deepEqual(
    access.devices.map(({ name, account }) => ({ name, account })),
    [{ name: "Studio MacBook Pro", account: true }],
  );
});

test("a removed device stays out until it asks and is allowed again", { timeout: 30_000 }, async (t) => {
  const { admin, join, status, allow } = await pair(t);
  await join("--label", "Studio MacBook");
  const [device] = (await admin.call("remote.access")).devices;
  await admin.call("remote.revoke", { id: device.id });
  await assert.rejects(join(), /device_removed/);
  assert.deepEqual((await admin.call("remote.access")).devices, []);
  assert.deepEqual((await status()).devices, []);
  await assert.rejects(join("--ask"), /approval_pending/);
  await allow();
  await join("--label", "Studio MacBook");
  assert.equal((await admin.call("remote.access")).devices.length, 1);
});

test("a computer closed to other devices says so, and opening it asks nobody again", { timeout: 30_000 }, async (t) => {
  const { host, admin, join } = await pair(t);
  await join();
  await host.cmd("approval", "true");
  await host.run("devices", "close");
  assert.equal((await admin.call("remote.access")).sharing, false);
  await assert.rejects(join(), /sharing_off/);
  await host.run("devices", "open");
  await join();
});

test("leaving the account works here even while S1 Connect does not answer", { timeout: 30_000 }, async (t) => {
  const { relay, host, status } = await pair(t);
  relay.setAvailable(false);
  assert.equal(JSON.parse(await host.cmd("unlink")).tunnel, "unlink_pending");
  relay.setAvailable(true);
  assert.equal(JSON.parse(await host.cmd("unlink")).tunnel, "unlinked");
  assert.equal((await status()).tunnel, "unlinked");
});
