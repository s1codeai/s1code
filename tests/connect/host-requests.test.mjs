import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { peer } from "./peers.mjs";
import { fakeRelay } from "./relay.mjs";

test("a signed-in device verifies a headless host and the restarted daemon spends the approval once", async (t) => {
  const relay = await fakeRelay();
  t.after(() => relay.close());
  const [host, viewer] = await Promise.all([
    peer(t, relay, false, { signIn: false }),
    peer(t, relay),
  ]);
  const request = async () => JSON.parse(await host.cmd("--for", "Owner@Example.Test", "--json"));
  const status = async () => JSON.parse(await host.cmd("request", "status", "--json"));
  const decide = (record, decision) => promisify(execFile)(
    "cargo",
    [
      "test", "--locked", "-q", "-p", "s1-client-core", "--features", "remote", "--test", "host_requests",
      "decide_listed_host_request", "--", "--exact", "--ignored",
    ],
    {
      cwd: fileURLToPath(new URL("../../", import.meta.url)),
      env: {
        ...process.env,
        S1_HOST_TEST_CLIENT: viewer.home,
        S1CODE_RELAY_URL: relay.issuer,
        S1_HOST_TEST_ID: record.requestId,
        S1_HOST_TEST_CODE: record.code,
        S1_HOST_TEST_DECISION: decision,
      },
    },
  );

  await host.cmd("status");
  const first = await request();
  assert.match(first.code, /^[0-9A-HJKMNP-TV-Z]{4}-[0-9A-HJKMNP-TV-Z]{4}$/);
  assert.equal(first.for, "O***@Example.Test");
  const { service, ...saved } = first;
  assert.equal(service, "Daemon running.");
  assert.deepEqual(await status(), saved);
  assert.deepEqual(await request(), first);
  assert.equal(JSON.parse(await host.cmd("request", "cancel", "--json")).status, "cancelled");

  await request();
  await host.stop();
  assert.equal(JSON.parse(await host.cmd("unlink")).tunnel, "unlinked");
  await assert.rejects(status(), /no_host_request/);
  await host.restart();

  const rejected = await request();
  await decide(rejected, "reject");
  assert.equal(JSON.parse(await host.cmd("request", "cancel", "--json")).status, "rejected");

  const approved = await request();
  await host.stop();
  await decide(approved, "approve");
  const id = (await readFile(host.home + "/environment-id", "utf8")).trim();
  await host.restart();
  await relay.untilReady(id, AbortSignal.timeout(30_000));
  assert.equal((await status()).status, "linked");
  assert.equal((await request()).status, "already_linked");
  const hostStatus = JSON.parse(await host.cmd("status"));
  assert.equal((await fetch(hostStatus.endpoint + "/.well-known/s1/environment")).status, 200);
  assert.equal(JSON.parse(await viewer.cmd("list"))[0].environmentId, id);
  assert.equal((await fetch(relay.issuer + "/v1/host-requests/" + approved.requestId + "/link", {
    method: "POST", body: JSON.stringify({ proof: "spent" }),
  })).status, 409);
  await assert.rejects(readFile(host.home + "/secrets/connect-account.json"), { code: "ENOENT" });
});
