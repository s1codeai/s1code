import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { generateKeyPairSync } from "node:crypto";
import { once } from "node:events";
import http from "node:http";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { fakeRelay, jwt } from "./relay.mjs";

test("signed registration, connector readiness, invalidation and generation recovery", async (t) => {
  const relay = await fakeRelay();
  t.after(() => relay.close());
  const origin = http.createServer((req, res) => res.end("origin"));
  origin.listen(0, "127.0.0.1");
  await once(origin, "listening");
  t.after(() => origin.close());
  const post = (path, data, token) =>
    fetch(relay.issuer + path, {
      method: "POST",
      headers: { "content-type": "application/json", ...(token ? { authorization: "Bearer " + token } : {}) },
      body: JSON.stringify(data),
    });
  const prompt = await (await post("/oauth/device_authorization", {})).json();
  assert.equal((await post("/oauth/token", { device_code: prompt.device_code })).status, 400);
  relay.approveLogin(prompt.user_code);
  const { access_token } = await (await post("/oauth/token", { device_code: prompt.device_code })).json();
  const { challenge } = await (await post("/v1/client/environment-link-challenges", {}, access_token)).json();
  const keys = generateKeyPairSync("ed25519");
  const id = crypto.randomUUID();
  const iat = Math.floor(Date.now() / 1000);
  const common = { iss: "s1-env:" + id, aud: relay.issuer, sub: id, environmentId: id, iat, exp: iat + 300 };
  const target = { localHttpHost: "127.0.0.1", localHttpPort: origin.address().port };
  const proof = jwt(keys.privateKey, "s1-env-link+jwt", {
    ...common,
    challenge,
    scopes: ["managed_tunnels"],
    descriptor: { environmentId: id, label: "Test" },
    origin: target,
    jti: crypto.randomUUID(),
    environmentPublicKey: keys.publicKey.export({ type: "spki", format: "pem" }),
  });
  const link = await (await post("/v1/client/environment-links", { proof }, access_token)).json();
  assert.equal(link.environmentId, id);
  assert.equal((await post("/v1/client/environment-links", { proof }, access_token)).status, 401);
  const child = spawn(fileURLToPath(new URL("./cloudflared.mjs", import.meta.url)), ["tunnel", "run"], {
    env: { ...process.env, TUNNEL_TOKEN: link.endpointRuntime.connectorToken },
    stdio: "ignore",
  });
  t.after(() => child.kill());
  const exit = once(child, "exit");
  await relay.untilReady(id);
  await relay.setReady(id, false);
  await assert.rejects(fetch(link.endpoint.httpBaseUrl));
  await relay.setReady(id, true);
  assert.equal(await (await fetch(link.endpoint.httpBaseUrl)).text(), "origin");
  relay.invalidate(id);
  assert.equal((await exit)[0], 1);
  const recover = async (action) => {
    const body = {
      cloudUserId: link.cloudUserId,
      origin: target,
      ...(action === "register" ? { tunnelId: id } : {}),
    };
    return (
      await post(
        "/v1/environments/" + id + "/tunnel" + (action === "register" ? "/recovery" : ""),
        {
          ...body,
          proof: jwt(keys.privateKey, "s1-env-managed-tunnel-recovery+jwt", {
            ...common,
            ...body,
            jti: crypto.randomUUID(),
            action,
          }),
        },
        link.environmentCredential,
      )
    ).json();
  };
  assert.equal((await recover("register")).status, "recovery_required");
  assert.notEqual(
    (await recover("recover")).endpointRuntime.connectorToken,
    link.endpointRuntime.connectorToken,
  );
  const removed = await fetch(relay.issuer + "/v1/client/environment-links/" + id, {
    method: "DELETE",
    headers: { authorization: "Bearer " + access_token },
  });
  assert.equal(removed.status, 200);
});
