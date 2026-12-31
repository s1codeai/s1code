import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, randomUUID, sign } from "node:crypto";
import { mkdir, readFile, watch, writeFile } from "node:fs/promises";
import { basename, dirname } from "node:path";
import test from "node:test";
import { session as openSession } from "./session.mjs";
import { peer } from "./peers.mjs";
import { fakeRelay } from "./relay.mjs";

const hash = (value) => createHash("sha256").update(value).digest("base64url");
const base64 = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");

async function untilCleared(path) {
  for await (const { filename } of watch(dirname(path), { signal: AbortSignal.timeout(30_000) })) {
    if (filename === basename(path) && (await readFile(path, "utf8")) === "null") return;
  }
}

function device() {
  const keys = generateKeyPairSync("ec", { namedCurve: "P-256" });
  const jwk = keys.publicKey.export({ format: "jwk" });
  const thumbprint = hash(JSON.stringify({ crv: jwk.crv, kty: jwk.kty, x: jwk.x, y: jwk.y }));
  const prove = (url, token, method = "POST") => {
    const claims = {
      htu: url,
      htm: method,
      iat: Math.floor(Date.now() / 1000),
      jti: randomUUID(),
      ...(token ? { ath: hash(token) } : {}),
    };
    const input = base64({ alg: "ES256", typ: "dpop+jwt", jwk }) + "." + base64(claims);
    return (
      input +
      "." +
      sign("sha256", Buffer.from(input), { key: keys.privateKey, dsaEncoding: "ieee-p1363" }).toString(
        "base64url",
      )
    );
  };
  return Object.assign(prove, { thumbprint });
}

test(
  "a linked daemon gates Connect grants, signs callbacks and withdraws sessions",
  { timeout: 30000 },
  async (t) => {
    const relay = await fakeRelay();
    t.after(() => relay.close());
    const [host, viewer] = await Promise.all([peer(t, relay), peer(t, relay, true)]);
    const linked = JSON.parse(await host.cmd("link"));
    await relay.untilReady(linked.environment_id);
    await mkdir(host.home + "/web", { recursive: true });
    await writeFile(host.home + "/web/index.html", "<title>Local desktop</title>");
    const landing = await fetch(linked.endpoint + "/pair");
    assert.equal(landing.status, 200);
    assert.equal(landing.headers.get("referrer-policy"), "no-referrer");
    assert.match(await landing.text(), /id="browser" hidden/);
    assert.equal((await fetch(linked.endpoint + "/")).status, 404);
    assert.equal((await fetch(linked.endpoint + "/mcp")).status, 404);
    assert.equal(
      (
        await fetch(linked.endpoint + "/api/s1-connect/health", {
          method: "POST",
          body: JSON.stringify({ proof: "bad" }),
        })
      ).status,
      401,
    );
    const account = JSON.parse(await readFile(viewer.home + "/secrets/connect-account.json", "utf8"));
    const key = device();
    const url = relay.issuer + "/v1/client/dpop-token";
    const scope = "environment:connect environment:status";
    const access = await (
      await fetch(url, {
        method: "POST",
        headers: { dpop: key(url) },
        body: new URLSearchParams({
          grant_type: "urn:ietf:params:oauth:grant-type:token-exchange",
          subject_token_type: "urn:ietf:params:oauth:token-type:access_token",
          resource: relay.issuer,
          client_id: "s1-native",
          subject_token: account.access,
          scope,
          requested_token_type: "urn:ietf:params:oauth:token-type:access_token",
        }),
      })
    ).json();
    const broker = async (op) => {
      const url = relay.issuer + "/v1/environments/" + linked.environment_id + "/" + op;
      const res = await fetch(url, {
        method: "POST",
        headers: {
          dpop: key(url, access.access_token),
          authorization: "DPoP " + access.access_token,
          "content-type": "application/json",
        },
        body: op === "connect" ? JSON.stringify({ clientKeyThumbprint: key.thumbprint }) : "{}",
      });
      assert.equal(res.status, 200);
      return res.json();
    };
    assert.equal((await broker("status")).status, "online");
    assert.equal(JSON.parse(await viewer.cmd("list"))[0].environmentId, linked.environment_id);
    const catalogPath = (peer) => peer.home + "/environments/" + linked.environment_id + ".json";
    const adopted = JSON.parse(await readFile(catalogPath(viewer), "utf8"));
    assert.equal(adopted.routes[0].connect, true);
    await host.cmd("list");
    await assert.rejects(readFile(catalogPath(host)), {code: "ENOENT"});
    assert.equal((await viewer.cmd("join", linked.environment_id)).trim(), linked.environment_id);
    await host.cmd("approval", "true");
    const mint = await broker("connect");
    const token = linked.endpoint + "/oauth/token";
    const exchange = async (
      credential,
      proof = key,
      type = "urn:s1:params:oauth:token-type:environment-bootstrap",
      more = {},
    ) =>
      fetch(token, {
        method: "POST",
        headers: { dpop: proof(token) },
        body: new URLSearchParams({
          grant_type: "urn:ietf:params:oauth:grant-type:token-exchange",
          requested_token_type: "urn:ietf:params:oauth:token-type:access_token",
          subject_token_type: type,
          subject_token: credential,
          client_label: "Test viewer",
          ...more,
        }),
      });
    assert.equal((await exchange(mint.credential, device())).status, 401);
    assert.equal((await (await exchange(mint.credential)).json()).code, "approval_pending");
    const pending = JSON.parse(await host.cmd("status")).devices;
    assert.equal(pending[0].label, "Test viewer");
    assert.equal((await broker("connect")).credential, mint.credential);
    await host.cmd("deny", pending[0].key);
    assert.equal((await exchange(mint.credential)).status, 401);
    const next = await broker("connect");
    assert.equal((await (await exchange(next.credential)).json()).code, "request_denied");
    const asked = await exchange(next.credential, key, undefined, { ask: "true" });
    assert.equal((await asked.json()).code, "approval_pending");
    await host.cmd("approve", pending[0].key);
    const session = await (await exchange(next.credential)).json();
    assert.equal(session.token_type, "DPoP");
    assert.equal(
      (await exchange(session.access_token, key, "urn:ietf:params:oauth:token-type:access_token")).status,
      200,
    );
    const ticketUrl = linked.endpoint + "/api/auth/websocket-ticket/rpc";
    const ticket = () =>
      fetch(ticketUrl, {
        method: "POST",
        headers: {
          dpop: key(ticketUrl, session.access_token),
          authorization: "DPoP " + session.access_token,
        },
      });
    const open = async () => openSession(linked.endpoint, (await (await ticket()).json()).ticket, key);
    const connection = await open();
    await connection.call("env.subscribe");
    const name = "Build machine";
    assert.equal((await host.run("environment", "name", name)).trim(), name);
    await connection.event((m) => m.event?.settings?.environment_name === name);
    assert.equal((await connection.call("remote.descriptor")).label, name);
    assert.equal(JSON.parse(await viewer.cmd("list"))[0].label, name);
    const machine = (await host.run("environment", "name", "--reset")).trim();
    assert.equal((await connection.call("remote.descriptor")).label, machine);
    const before = await connection.call("connect.host", { action: "status" });
    const changed = connection.call("connect.wait", before.revision);
    await host.cmd("approval", "false");
    await changed;
    const updated = await connection.call("connect.host", { action: "status" });
    assert.notEqual(updated.revision, before.revision);
    assert.equal(updated.require_approval, false);
    const project = await connection.call("project.create", {
      workspace_root: host.home,
      name: "Relay approvals",
    });
    const thread = await connection.call("thread.create", {
      project_id: project.project_id,
      agent_id: "fake",
      model_id: "approvals",
      permission_mode: "approval-required",
    });
    await connection.call("message.send", {
      thread_id: thread.thread_id,
      client_msg_id: "cm_" + randomUUID(),
      text: "Check the proposed tool actions",
    });
    const barrier = await connection.event((m) => m.event?.permission?.thread_id === thread.thread_id);
    relay.invalidate(linked.environment_id);
    await connection.closed;
    await relay.untilReady(linked.environment_id);
    const restored = await open();
    const snapshot = await restored.call("env.subscribe");
    const matches = snapshot.permissions.filter((p) => p.request_id === barrier.event.permission.request_id);
    assert.equal(matches.length, 1);
    await restored.call("permission.resolve", { request_id: matches[0].request_id, decision: "allow_once" });
    await host.cmd("revoke", pending[0].key);
    await restored.closed;
    assert.equal((await (await ticket()).json()).code, "device_removed");
    await host.stop();
    relay.setAvailable(false);
    assert.equal(JSON.parse(await host.cmd("logout")).tunnel, "unlink_pending");
    assert.equal(JSON.parse(await host.cmd("unlink")).tunnel, "unlink_pending");
    assert.equal(JSON.parse(await readFile(host.home + "/secrets/connect-link.json", "utf8")).disabled, true);
    await assert.rejects(readFile(host.home + "/secrets/connect-account.json"), { code: "ENOENT" });
    relay.setAvailable(true);
    await host.restart();
    assert.equal(JSON.parse(await host.cmd("status")).tunnel, "unlink_pending");
    await viewer.cmd("unlink", "--environment", linked.environment_id);
    assert.deepEqual(JSON.parse(await viewer.cmd("list")), []);
    await host.stop();
    const forgotten = untilCleared(host.home + "/secrets/connect-link.json");
    await host.restart();
    await forgotten;
    assert.equal(JSON.parse(await host.cmd("status")).tunnel, "unlinked");
    await viewer.cmd("logout");
    await assert.rejects(readFile(catalogPath(viewer)), {code: "ENOENT"});
  },
);

test("discovery waits for compatibility and sign-out invalidates a pending listing", {timeout: 30000}, async (t) => {
  let check = Promise.withResolvers();
  let statusRequested = Promise.withResolvers();
  const relay = await fakeRelay({
    reportStatus: async (status) => {
      statusRequested.resolve();
      return {...status, descriptor: {...status.descriptor, orchestrationProtocolVersion: await check.promise}};
    },
  });
  t.after(() => relay.close());
  const [host, viewer] = await Promise.all([peer(t, relay), peer(t, relay)]);
  const linked = JSON.parse(await host.cmd("link"));
  await relay.untilReady(linked.environment_id);
  const catalog = viewer.home + "/environments/" + linked.environment_id + ".json";
  const first = viewer.cmd("list");
  await statusRequested.promise;
  await assert.rejects(readFile(catalog), {code: "ENOENT"});
  check.resolve(2);
  await first;
  await assert.rejects(readFile(catalog), {code: "ENOENT"});

  check = Promise.withResolvers();
  statusRequested = Promise.withResolvers();
  const stale = viewer.cmd("list");
  await statusRequested.promise;
  await viewer.cmd("logout");
  check.resolve(1);
  await assert.rejects(stale, /authentication/);
  await assert.rejects(readFile(catalog), {code: "ENOENT"});
});

test("discovery ignores a status for a different endpoint even if its machine id matches", { timeout: 30000 }, async (t) => {
  let mismatch;
  const relay = await fakeRelay({
    reportStatus: (status) => ({ ...status, endpoint: { ...status.endpoint, ...mismatch } }),
  });
  t.after(() => relay.close());
  const [host, viewer] = await Promise.all([peer(t, relay), peer(t, relay)]);
  const linked = JSON.parse(await host.cmd("link"));
  await relay.untilReady(linked.environment_id);
  const catalog = viewer.home + "/environments/" + linked.environment_id + ".json";
  for (const change of [
    { httpBaseUrl: "https://other.invalid/" },
    { wsBaseUrl: "wss://other.invalid/ws" },
    { providerKind: "other" },
  ]) {
    mismatch = change;
    await viewer.cmd("list");
    await assert.rejects(readFile(catalog), { code: "ENOENT" });
  }
  mismatch = undefined;
  await viewer.cmd("list");
  const saved = JSON.parse(await readFile(catalog, "utf8"));
  assert.equal(saved.id, linked.environment_id);
});

test("a host replaces an unavailable relay without reusing its account or approvals", { timeout: 30000 }, async (t) => {
  const old = await fakeRelay();
  const next = await fakeRelay({ approveDevice: true });
  t.after(() => old.close());
  t.after(() => next.close());
  const [host, viewer] = await Promise.all([peer(t, old), peer(t, old)]);
  const first = JSON.parse(await host.cmd("link"));
  await old.untilReady(first.environment_id);
  await host.cmd("approval", "true");
  await assert.rejects(viewer.cmd("join", first.environment_id), /approval_pending/);
  const [pending] = JSON.parse(await host.cmd("status")).devices;
  await host.cmd("approve", pending.key);
  await viewer.cmd("join", first.environment_id);
  host.useRelay(next);
  old.setAvailable(false);
  await assert.rejects(host.cmd("list"), /authentication/);
  await assert.rejects(readFile(host.home + "/secrets/connect-account.json"), { code: "ENOENT" });
  await host.cmd("login", "--headless");
  const second = JSON.parse(await host.cmd("link"));
  assert.equal(second.environment_id, first.environment_id);
  assert.equal(second.relay, next.issuer);
  assert.equal(second.require_approval, true);
  assert.deepEqual(second.devices, []);
  await Promise.all([next.untilReady(second.environment_id), old.untilDisconnected(first.environment_id)]);
  assert.equal(JSON.parse(await host.cmd("list"))[0].environmentId, first.environment_id);
  await assert.rejects(host.cmd("link"), /already_exists/);
  await host.restart();
  assert.equal(JSON.parse(await host.cmd("status")).relay, next.issuer);
});
