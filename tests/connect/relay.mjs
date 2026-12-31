import assert from "node:assert/strict";
import { createHash, createPublicKey, generateKeyPairSync, randomUUID, sign, verify } from "node:crypto";
import { once } from "node:events";
import http from "node:http";
import net from "node:net";

const encode = (value) => Buffer.from(JSON.stringify(value)).toString("base64url");
const decode = (value) => JSON.parse(Buffer.from(value, "base64url"));
const hash = (value) => createHash("sha256").update(value).digest("base64url");
const now = () => Math.floor(Date.now() / 1000);
const iso = (seconds) => new Date(seconds * 1000).toISOString();
const claims = (iss, aud, sub, ttl) => ({ iss, aud, sub, iat: now(), exp: now() + ttl, jti: randomUUID() });

export function jwt(key, typ, payload) {
  const body = [encode({ alg: "EdDSA", typ }), encode(payload)].join(".");
  return body + "." + sign(null, Buffer.from(body), key).toString("base64url");
}
function verified(token, key, typ, iss, aud) {
  const [header, body, sig, extra] = token.split(".");
  assert.equal(extra, undefined);
  assert.deepEqual(decode(header), { alg: "EdDSA", typ });
  assert.ok(verify(null, Buffer.from(header + "." + body), key, Buffer.from(sig, "base64url")));
  const c = decode(body);
  assert.equal(c.iss, iss);
  assert.equal(c.aud, aud);
  assert.ok(c.exp > now() && c.iat <= now() + 60);
  return c;
}
async function listen(server, port = 0) {
  server.listen(port, "127.0.0.1");
  await once(server, "listening");
  return "http://127.0.0.1:" + server.address().port;
}

export async function fakeRelay({ approveDevice = false, reportStatus = (status) => status } = {}) {
  const signer = generateKeyPairSync("ed25519");
  const publicKey = signer.publicKey.export({ format: "pem", type: "spki" }).toString();
  const user = "fixture-owner";
  const verifiedEmail = "owner@example.test";
  const requests = new Map();
  const clerk = randomUUID();
  const refresh = randomUUID();
  const devices = new Map();
  const authorizations = new Map();
  const consumed = new Set();
  const links = new Map();
  const ports = new Map();
  let available = true;
  let unfinishedLinks = 0;
  let keepConnectors = false;
  const ready = new EventTarget();
  const consume = (jti) => {
    assert.ok(jti && !consumed.has(jti));
    consumed.add(jti);
  };
  const invalidate = (link) => {
    link.connector?.end();
    link.connector = null;
    for (const socket of link.sockets) socket.destroy();
    link.lease = randomUUID();
  };
  const dpop = (request, url, token) => {
    const [header, body, signature] = request.headers.dpop.split(".");
    const { alg, typ, jwk } = decode(header);
    assert.equal(alg, "ES256");
    assert.equal(typ, "dpop+jwt");
    assert.equal(jwk.d, undefined);
    const key = createPublicKey({ key: jwk, format: "jwk" });
    assert.ok(
      verify(
        "sha256",
        Buffer.from(header + "." + body),
        { key, dsaEncoding: "ieee-p1363" },
        Buffer.from(signature, "base64url"),
      ),
    );
    const c = decode(body);
    assert.equal(c.htm, request.method);
    assert.equal(c.htu, url);
    assert.equal(c.ath, token ? hash(token) : undefined);
    assert.ok(Math.abs(now() - c.iat) <= 60);
    consume(c.jti);
    return hash(JSON.stringify({ crv: jwk.crv, kty: jwk.kty, x: jwk.x, y: jwk.y }));
  };
  const provision = async (id, registration) => {
    const link = { id, registration, lease: randomUUID(), credential: randomUUID(), sockets: new Set() };
    const edge = net.createServer((socket) => {
      if (!link.connector || !link.ready) return socket.destroy();
      const upstream = net.connect(registration.origin.localHttpPort, "127.0.0.1");
      link.sockets.add(socket);
      socket.on("error", () => upstream.destroy());
      upstream.on("error", () => socket.destroy());
      socket.on("close", () => {
        upstream.destroy();
        link.sockets.delete(socket);
      });
      socket.pipe(upstream).pipe(socket);
    });
    link.edge = edge;
    const url = await listen(edge, ports.get(id));
    ports.set(id, edge.address().port);
    link.endpoint = {
      providerKind: "cloudflare_tunnel",
      httpBaseUrl: url,
      wsBaseUrl: url.replace("http:", "ws:"),
    };
    links.set(id, link);
    return link;
  };
  const runtime = (link) => ({
    providerKind: "cloudflare_tunnel",
    tunnelId: link.id,
    connectorToken: issuer + "/connector/" + link.lease,
  });
  const callback = async (link, mint, thumbprint) => {
    const kind = mint ? "mint" : "health";
    const env = "s1-env:" + link.id;
    const c = {
      ...claims(issuer, env, user, 120),
      environmentId: link.id,
      nonce: randomUUID(),
      scope: ["environment:" + (mint ? "connect" : "status")],
      ...(mint ? { cnf: { jkt: thumbprint }, clientProofKeyThumbprint: thumbprint } : {}),
    };
    const result = await fetch(
      link.endpoint.httpBaseUrl + "/api/s1-connect/" + (mint ? "mint-credential" : "health"),
      {
        method: "POST",
        headers: { "content-type": "application/json" },
        redirect: "error",
        body: JSON.stringify({ proof: jwt(signer.privateKey, "s1-cloud-" + kind + "+jwt", c) }),
      },
    ).catch(() => null);
    if (!result) return null;
    assert.ok(result.ok);
    const data = await result.json();
    const signed = verified(
      data.proof,
      link.registration.environmentPublicKey,
      "s1-env-" + kind + "+jwt",
      env,
      issuer,
    );
    assert.equal(signed.requestNonce, c.nonce);
    assert.equal(signed.environmentId, link.id);
    if (mint) {
      assert.equal(signed.clientProofKeyThumbprint, thumbprint);
      assert.equal(signed.credential, data.credential);
      assert.equal(signed.exp, Math.floor(Date.parse(data.expiresAt) / 1000));
      return {
        environmentId: link.id,
        endpoint: link.endpoint,
        credential: data.credential,
        expiresAt: data.expiresAt,
      };
    }
    assert.deepEqual(signed.descriptor, data.descriptor);
    assert.equal(signed.status, data.status);
    assert.equal(signed.checkedAt, data.checkedAt);
    return {
      environmentId: link.id,
      endpoint: link.endpoint,
      status: data.status,
      descriptor: data.descriptor,
      checkedAt: data.checkedAt,
    };
  };
  const issueChallenge = () => {
    const c = {
      ...claims(issuer, issuer, user, 300),
      managedTunnelsEnabled: true,
      kind: "environment_link_challenge",
    };
    return {
      challenge: jwt(signer.privateKey, "s1-link-challenge+jwt", c),
      expiresAt: iso(c.exp),
    };
  };
  const register = async (proof, row) => {
    const p = decode(proof.split(".")[1]);
    const c = verified(
      proof,
      p.environmentPublicKey,
      "s1-env-link+jwt",
      "s1-env:" + p.environmentId,
      issuer,
    );
    assert.equal(c.sub, c.environmentId);
    assert.equal(c.descriptor.environmentId, c.sub);
    assert.deepEqual(c.scopes, ["managed_tunnels"]);
    assert.equal(c.origin.localHttpHost, "127.0.0.1");
    const challenge = verified(c.challenge, signer.publicKey, "s1-link-challenge+jwt", issuer, issuer);
    assert.equal(challenge.sub, user);
    assert.equal(challenge.managedTunnelsEnabled, true);
    if (row) {
      assert.equal(c.environmentId, row.environmentId);
      assert.equal(c.environmentPublicKey, row.environmentPublicKey);
      assert.equal(row.status, "approved");
      row.status = "linked";
    }
    consume(challenge.jti);
    consume(c.jti);
    let link = links.get(c.sub);
    if (link) assert.equal(link.registration.environmentPublicKey, c.environmentPublicKey);
    else link = await provision(c.sub, c);
    return {
      ok: true,
      environmentId: c.sub,
      cloudUserId: user,
      environmentCredential: link.credential,
      relayIssuer: issuer,
      cloudMintPublicKey: publicKey,
      endpoint: link.endpoint,
      endpointRuntime: runtime(link),
    };
  };
  const devBrowsers = new Set();
  const server = http.createServer(async (req, res) => {
    const send = (body, status = 200) =>
      res.writeHead(status, { "content-type": "application/json" }).end(JSON.stringify(body));
    try {
      res.setHeader("access-control-allow-origin", "*");
      res.setHeader("access-control-allow-methods", "GET, POST, DELETE, OPTIONS");
      res.setHeader("access-control-allow-headers", "authorization, content-type, dpop");
      if (req.method === "OPTIONS") {
        res.writeHead(204).end();
        return;
      }
      const path = req.url;
      if (!available) return send({ code: "internal_error" }, 503);
      const url = issuer + path;
      if (path.startsWith("/connector-state/")) {
        const link = [...links.values()].find((l) => path === "/connector-state/" + l.lease);
        if (!link) return send({}, 403);
        let raw = "";
        for await (const chunk of req) raw += chunk;
        const update = JSON.parse(raw);
        link.ready = update.ready;
        ready.dispatchEvent(new Event(update.id));
        return send({});
      }
      if (path.startsWith("/connector/")) {
        const link = [...links.values()].find((link) => path === "/connector/" + link.lease);
        if (!link) return send({}, 403);
        const origin = "http://127.0.0.1:" + link.registration.origin.localHttpPort;
        link.connector = res;
        link.ready = true;
        res.writeHead(200, {
          "x-fake-ingress": JSON.stringify([
            { hostname: "127.0.0.1", service: origin },
            { service: "http_status:404" },
          ]),
        });
        res.flushHeaders();
        ready.dispatchEvent(new Event(link.id));
        res.on("close", () => {
          if (link.connector !== res) return;
          link.connector = null;
          ready.dispatchEvent(new Event("closed:" + link.id));
          for (const socket of link.sockets) socket.destroy();
        });
        return;
      }
      let raw = "";
      for await (const chunk of req) raw += chunk;
      const b = raw.startsWith("{") ? JSON.parse(raw) : Object.fromEntries(new URLSearchParams(raw));
      if (path.startsWith("/oauth/authorize?")) {
        const params = new URL(url).searchParams;
        const callback = new URL(params.get("redirect_uri"));
        assert.equal(callback.hostname, "127.0.0.1");
        assert.equal(callback.pathname, "/callback");
        assert.equal(params.get("code_challenge_method"), "S256");
        const code = randomUUID();
        authorizations.set(code, {
          challenge: params.get("code_challenge"),
          redirect: callback.href,
          client: params.get("client_id"),
        });
        callback.searchParams.set("state", params.get("state"));
        callback.searchParams.set("code", code);
        res.writeHead(302, { location: callback.href }).end();
        return;
      }
      const [route, search = ""] = path.split("?");
      if (route === "/v1/dev_browser") {
        const token = randomUUID();
        devBrowsers.add(token);
        return send({ id: token, token });
      }
      if (
        (route === "/oauth/device_authorization" || route === "/oauth/token") &&
        req.headers.origin &&
        !devBrowsers.has(new URLSearchParams(search).get("__clerk_db_jwt"))
      )
        return send({ errors: [{ code: "dev_browser_unauthenticated" }] }, 401);
      if (route === "/oauth/device_authorization") {
        const code = randomUUID();
        devices.set(code, approveDevice);
        return send({
          device_code: code,
          user_code: code,
          verification_uri: issuer + "/activate",
          expires_in: 600,
          interval: 1,
        });
      }
      if (route === "/oauth/token") {
        if (b.grant_type === "authorization_code") {
          const grant = authorizations.get(b.code);
          assert.equal(grant?.challenge, hash(b.code_verifier));
          assert.equal(grant.redirect, b.redirect_uri);
          assert.equal(grant.client, b.client_id);
          authorizations.delete(b.code);
        } else if (b.refresh_token !== refresh) {
          if (!devices.get(b.device_code)) return send({ error: "authorization_pending" }, 400);
          devices.delete(b.device_code);
        }
        return send({ access_token: clerk, refresh_token: refresh, token_type: "Bearer", expires_in: 3600 });
      }
      if (path === "/v1/client/dpop-token") {
        assert.equal(b.subject_token, clerk);
        assert.equal(b.grant_type, "urn:ietf:params:oauth:grant-type:token-exchange");
        assert.equal(b.subject_token_type, "urn:ietf:params:oauth:token-type:access_token");
        assert.equal(b.requested_token_type, "urn:ietf:params:oauth:token-type:access_token");
        assert.equal(b.resource, issuer);
        assert.ok(["s1-web", "s1-native"].includes(b.client_id));
        const jkt = dpop(req, url);
        const token = jwt(signer.privateKey, "s1-relay-dpop-access+jwt", {
          ...claims(issuer, issuer, user, 1800),
          cnf: { jkt },
          scope: b.scope,
        });
        return send({
          access_token: token,
          issued_token_type: b.requested_token_type,
          token_type: "DPoP",
          expires_in: 1800,
          scope: b.scope,
        });
      }
      if (route.startsWith("/v1/host-requests") || route.startsWith("/v1/client/host-requests")) {
        const active = (row) => row.status === "pending" || row.status === "approved";
        for (const { record } of requests.values()) {
          if (active(record) && Date.parse(record.expiresAt) <= Date.now()) record.status = "expired";
        }
        const hostView = (record, challenge = null) => ({
          requestId: record.requestId, status: record.status, expiresAt: record.expiresAt, challenge,
        });
        const notFound = () => send({ code: "host_request_not_found" }, 404);
        const conflict = (record) => send({ code: "host_request_conflict", status: record.status }, 409);
        const invalid = (reason) => send({ code: "host_request_invalid", reason }, 400);
        const expires = () => iso(now() + 7 * 86400);
        if (route.startsWith("/v1/client/")) {
          assert.equal(req.headers.authorization, "Bearer " + clerk);
          const [, , , , requestId, operation] = route.split("/");
          if (!requestId && req.method === "GET") {
            return send({ requests: [...requests.values()].filter(({ address, record }) =>
              address === verifiedEmail && active(record)).map(({ record }) => record).reverse() });
          }
          const row = requests.get(requestId);
          if (!row || row.address !== verifiedEmail) return notFound();
          const { record } = row;
          if (operation === "approve") {
            if (b.hostKeyThumbprint !== record.hostKeyThumbprint) return invalid("key_mismatch");
            if (record.status !== "pending") return conflict(record);
            record.status = "approved";
            record.expiresAt = expires();
          } else if (operation === "reject" && active(record)) {
            record.status = "rejected";
          } else return conflict(record);
          record.decidedAt = iso(now());
          return send(record);
        }
        assert.equal(req.headers.authorization, undefined);
        const [, , , requestId, operation] = route.split("/");
        const row = requests.get(requestId);
        if (requestId && !row) return notFound();
        if (operation === "link") {
          if (row.record.status !== "approved") return conflict(row.record);
          if (unfinishedLinks > 0) {
            unfinishedLinks -= 1;
            ready.dispatchEvent(new Event("unfinished"));
            return send({ error: "relay_request_deadline_exceeded" }, 504);
          }
          return send(await register(b.proof, row.record));
        }
        let proof;
        try {
          const claims = decode(b.proof.split(".")[1]);
          const id = row?.record.environmentId ?? claims.environmentId;
          proof = verified(b.proof, row?.record.environmentPublicKey ?? claims.environmentPublicKey,
            "s1-env-host-request+jwt", "s1-env:" + id, issuer);
          assert.equal(proof.sub, id);
          assert.equal(proof.environmentId, id);
          assert.ok(proof.iat >= now() - 360);
          assert.equal(proof.action, operation ?? "create");
          assert.equal(proof.requestId, requestId);
          consume(proof.jti);
        } catch { return invalid("invalid_proof"); }
        if (!requestId) {
          const address = proof.address.trim().toLowerCase();
          if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/u.test(address)) return invalid("invalid_address");
          const thumbprint = hash(createPublicKey(proof.environmentPublicKey).export({ type: "spki", format: "der" }));
          const previous = [...requests.values()].find(({ record }) => active(record) &&
            record.environmentId === proof.environmentId && record.hostKeyThumbprint === thumbprint);
          if (previous?.address === address && previous.record.managedTunnelsEnabled === proof.managedTunnelsEnabled)
            return send(hostView(previous.record));
          if ([...requests.values()].filter((r) => r !== previous && r.address === address && r.record.status === "pending").length >= 10)
            return send({ code: "host_request_rate_limited" }, 429);
          if (previous) previous.record.status = "cancelled";
          const record = {
            requestId: "hr_" + randomUUID(), environmentId: proof.environmentId, status: "pending",
            environmentPublicKey: proof.environmentPublicKey, hostKeyThumbprint: thumbprint,
            managedTunnelsEnabled: proof.managedTunnelsEnabled, reported: proof.reported, observed: null,
            createdAt: iso(now()), lastSeenAt: iso(now()), expiresAt: expires(), decidedAt: null,
          };
          requests.set(record.requestId, { address, record });
          return send(hostView(record));
        }
        if (operation === "cancel" && active(row.record)) row.record.status = "cancelled";
        row.record.lastSeenAt = iso(now());
        return send(hostView(row.record, operation === "poll" && row.record.status === "approved" ? issueChallenge().challenge : null));
      }
      if (path.startsWith("/v1/client/") || path === "/v1/environments") {
        assert.equal(req.headers.authorization, "Bearer " + clerk);
        if (path.endsWith("/environment-link-challenges")) return send(issueChallenge());
        if (path.endsWith("/environment-links")) return send(await register(b.proof));
        if (req.method === "DELETE") {
          const requestUrl = new URL(url);
          const expectedUser = requestUrl.searchParams.get("cloudUserId");
          if (expectedUser !== null && expectedUser !== user) return send({code:"auth_invalid"}, 401);
          const id = requestUrl.pathname.split("/").pop();
          const l = links.get(id);
          if (l) {
            if (keepConnectors) for (const socket of l.sockets) socket.destroy();
            else invalidate(l);
            links.delete(id);
            await new Promise((closed) => l.edge.close(closed));
          }
          return send({ ok: l !== undefined });
        }
        if (path === "/v1/environments")
          return send({
            environments: [...links.values()].map((l) => ({
              environmentId: l.id,
              label: l.registration.descriptor.label,
              endpoint: l.endpoint,
              linkedAt: iso(l.registration.iat),
            })),
          });
      }
      const [, , , id, op, registration] = path.split("/");
      const link = links.get(id);
      if (!link)
        return send(
          { code: "environment_connect_not_authorized", reason: "environment_link_not_found" },
          403,
        );
      if (op === "tunnel") {
        assert.equal(req.headers.authorization, "Bearer " + link.credential);
        const c = verified(
          b.proof,
          link.registration.environmentPublicKey,
          "s1-env-managed-tunnel-recovery+jwt",
          "s1-env:" + id,
          issuer,
        );
        assert.equal(c.action, registration ? "register" : "recover");
        assert.equal(c.cloudUserId, user);
        assert.deepEqual(c.origin, b.origin);
        consume(c.jti);
        if (registration) return send({ status: link.invalid ? "recovery_required" : "ready" });
        link.invalid = false;
        link.registration.origin = c.origin;
        return send({ endpoint: link.endpoint, endpointRuntime: runtime(link) });
      }
      const token = req.headers.authorization?.slice("DPoP ".length);
      const access = verified(token, signer.publicKey, "s1-relay-dpop-access+jwt", issuer, issuer);
      const jkt = dpop(req, url, token);
      assert.equal(access.cnf.jkt, jkt);
      assert.ok(access.scope.split(" ").includes("environment:" + op));
      if (op === "connect") assert.equal(b.clientProofKeyThumbprint ?? b.clientKeyThumbprint, jkt);
      const result = await callback(link, op === "connect", jkt);
      const unreachable = { endpointFailure: "tunnel_down", endpointStatus: 530, traceId: randomUUID() };
      if (op === "status") return send(await reportStatus(result ?? {
        environmentId: link.id, endpoint: link.endpoint, status: "offline", checkedAt: iso(now()),
        error: "Managed endpoint health request failed.", ...unreachable,
      }));
      if (result) return send(result);
      return send({ code: "environment_endpoint_unavailable", reason: "endpoint_request_failed", ...unreachable }, 502);
    } catch {
      send({ code: "auth_invalid" }, 401);
    }
  });
  const issuer = await listen(server);
  return {
    issuer,
    setAvailable: (value) => {
      available = value;
    },
    keepConnectorsAfterRemoval: () => {
      keepConnectors = true;
    },
    leaveNextLinkUnfinished: () => {
      unfinishedLinks = 1;
      return once(ready, "unfinished", { signal: AbortSignal.timeout(30_000) });
    },
    approveLogin: (code) => {
      assert.ok(devices.has(code));
      devices.set(code, true);
    },
    setReady: async (id, value) => {
      const link = links.get(id);
      assert.ok(link.connector);
      const ack = randomUUID();
      const acknowledged = once(ready, ack);
      link.connector.write(JSON.stringify({ id: ack, ready: value }) + "\n");
      await acknowledged;
    },
    exit: (id) => {
      const link = links.get(id);
      assert.ok(link.connector);
      link.connector.end();
    },
    invalidate: (id) => {
      const l = links.get(id);
      l.invalid = true;
      invalidate(l);
    },
    untilDisconnected: (id) => links.get(id)?.connector ? once(ready, "closed:" + id) : Promise.resolve(),
    untilReady: (id, signal) => (links.get(id)?.connector ? Promise.resolve() : once(ready, id, { signal })),
    close: () => {
      for (const l of links.values()) {
        invalidate(l);
        l.edge.close();
      }
      server.close();
      server.closeAllConnections();
    },
  };
}
