import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash, randomBytes, randomUUID } from "node:crypto";
import { EventEmitter, once } from "node:events";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { createServer as createHttpServer, request } from "node:http";
import { createServer } from "node:net";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { keepOwnPorts, ownPort } from "./lib/own-ports.mjs";
import { createProxy, webReady } from "./lib/web-proxy.mjs";

test("no two tests get the same port", async () => {
  const ports = await Promise.all(Array.from({ length: 400 }, ownPort));
  assert.equal(new Set(ports).size, ports.length);
});

test("preview readiness waits for NSH to serve its runtime without downloading it", async (t) => {
  let ready = false;
  const requests = [];
  const server = createHttpServer((request, response) => {
    requests.push(`${request.method} ${request.url}`);
    if (!ready) response.writeHead(404).end();
    else response.writeHead(200, { "content-type": "application/wasm" }).end();
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => new Promise(resolve => server.close(resolve)));
  const port = server.address().port;
  assert.equal(await webReady(port), false);
  ready = true;
  assert.equal(await webReady(port), true);
  assert.deepEqual(requests, ["HEAD /nsh.wasm", "HEAD /nsh.wasm"]);
});

test("the preview compresses its runtime for clients that accept it", async (t) => {
  const runtime = Buffer.alloc(300_000, "wasm");
  const server = createHttpServer((request, response) => {
    const type = request.url === "/nsh.wasm" ? "application/wasm" : "text/html";
    response.writeHead(200, { "content-type": type, "content-length": runtime.length }).end(runtime);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const { proxy } = createProxy("secret", { web: server.address().port });
  proxy.listen(0, "127.0.0.1");
  await once(proxy, "listening");
  t.after(() => Promise.all([proxy, server].map((each) => new Promise((resolve) => each.close(resolve)))));
  const origin = `http://127.0.0.1:${proxy.address().port}`;
  for (const [path, accepts, encoding] of [["/nsh.wasm", "gzip", "gzip"], ["/nsh.wasm", "identity", null], ["/", "gzip", null]]) {
    const response = await fetch(origin + path, { headers: { "accept-encoding": accepts } });
    assert.equal(response.headers.get("content-encoding"), encoding, path);
    assert.deepEqual(Buffer.from(await response.arrayBuffer()), runtime);
  }
});

test("developer WebSocket rejects invalid access and resumes a missed turn", { timeout: 15_000 }, async (t) => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const daemon = resolve(root, process.env.CARGO_TARGET_DIR ?? "target", "debug/s1-daemon");
  const home = await mkdtemp("/tmp/s1wstest.");
  await writeFile(join(home, "settings.json"), JSON.stringify({
    add_project_base_directory: join(home, "projects"),
  }));
  const workspace = join(home, "workspace");
  await mkdir(workspace);
  const secret = randomBytes(32).toString("hex");
  const upstream = {};
  const { proxy, setDaemonOnline } = createProxy(secret, upstream);
  const sockets = new Set();
  proxy.on("connection", (socket) => {
    sockets.add(socket);
    socket.once("close", () => sockets.delete(socket));
  });
  proxy.listen(0, "127.0.0.1");
  await once(proxy, "listening");
  const port = proxy.address().port;
  const origin = `http://127.0.0.1:${port}`;
  const proc = spawn(daemon, ["--home", home, "serve", "--dev-ws"], {
    env: { ...process.env, S1_DEV_WS_SECRET: secret, S1_DEV_WS_ORIGIN: origin, S1_FAKE_AGENT: "1" },
    stdio: ["ignore", "pipe", "inherit"],
  });
  const closed = once(proc, "close");
  t.after(async () => {
    for (const socket of sockets) socket.destroy();
    proxy.close();
    proc.kill("SIGTERM");
    await closed;
    await rm(home, { recursive: true, force: true });
  });

  const lines = createInterface({ input: proc.stdout });
  for await (const line of lines) {
    const match = /^S1_DEV_WS_PORT=(\d+)$/.exec(line);
    if (match) {
      upstream.daemon = Number(match[1]);
      break;
    }
  }
  assert.ok(upstream.daemon, "fake daemon reported its loopback port");

  const ticketPath = "/s1-dev/ticket";
  const socketPath = "/s1-dev/socket";
  const foreignOrigin = "http://foreign.invalid";
  const rejected = await fetch(origin + ticketPath, {
    headers: { Origin: foreignOrigin, "X-S1-Dev": "1" },
  });
  assert.equal(rejected.status, 403);
  assert.equal(rejected.headers.has("access-control-allow-origin"), false);
  assert.equal((await fetch(origin + ticketPath)).status, 403);
  assert.equal(await upgradeStatus(port, socketPath + "?ticket=bad", { Origin: origin }), 403);
  assert.equal(await upgradeStatus(upstream.daemon, "/socket", { Origin: origin }), 403);
  assert.equal(await upgradeStatus(upstream.daemon, "/socket", {
    Origin: foreignOrigin,
    "X-S1-Dev-Secret": secret,
  }), 403);

  async function ticket() {
    const response = await fetch(origin + ticketPath, { headers: { "X-S1-Dev": "1" } });
    assert.equal(response.status, 200);
    assert.equal(response.headers.get("cache-control"), "no-store");
    return response.text();
  }

  async function connect(value = null, direct = false) {
    const url = direct
      ? `ws://127.0.0.1:${upstream.daemon}/socket`
      : origin.replace("http:", "ws:") + `${socketPath}?ticket=${value ?? await ticket()}`;
    const headers = { Origin: origin };
    if (direct) headers["X-S1-Dev-Secret"] = secret;
    const socket = new WebSocket(url, { headers });
    const pending = [];
    const messages = new EventEmitter();
    socket.addEventListener("message", (event) => {
      pending.push(JSON.parse(event.data));
      messages.emit("received");
    });
    await once(socket, "open", { signal: AbortSignal.timeout(5000) });
    async function next(matches) {
      for (;;) {
        const index = pending.findIndex(matches);
        if (index !== -1) return pending.splice(index, 1)[0];
        await once(messages, "received", { signal: AbortSignal.timeout(5000) });
      }
    }
    async function call(op, params = {}) {
      const id = randomUUID();
      socket.send(JSON.stringify({ id, op, params }));
      const reply = await next((message) => message.id === id);
      assert.equal(reply.ok, true, JSON.stringify(reply.error));
      return reply.result;
    }
    await call("hello", {
      version: { major: 1, minor: 0 },
      client_name: "web-daemon-test",
      client_version: "0",
    });
    return { socket, call, next };
  }

  const firstTicket = await ticket();
  const firstPath = `${socketPath}?ticket=${firstTicket}`;
  assert.equal(await upgradeStatus(port, firstPath, { Origin: origin, Host: "foreign.invalid" }), 403);
  assert.equal(await upgradeStatus(port, firstPath, { Origin: foreignOrigin }), 403);
  const observer = await connect(firstTicket);
  assert.equal(await upgradeStatus(port, firstPath, { Origin: origin }), 403);

  const project = await observer.call("project.create", { workspace_root: workspace });
  const thread = await observer.call("thread.create", {
    project_id: project.project_id,
    agent_id: "fake", model_id: "profile",
    title: "Reconnect test",
  });
  const thread_id = thread.thread_id;
  const snapshot = await observer.call("thread.subscribe", { thread_id });
  assert.equal(snapshot.mode, "snapshot");
  const disconnected = once(observer.socket, "close", { signal: AbortSignal.timeout(5000) });
  setDaemonOnline(false);
  await disconnected;
  assert.equal((await fetch(origin + ticketPath, { headers: { "X-S1-Dev": "1" } })).status, 503);
  assert.equal(await upgradeStatus(port, firstPath, { Origin: origin }), 503);

  const writer = await connect(null, true);
  await writer.call("thread.subscribe", { thread_id });
  const sent = await writer.call("message.send", { thread_id, text: "Show capabilities", client_msg_id: "cm_web_test" });
  const ended = await writer.next((frame) => frame.event?.type === "turn_ended");
  writer.socket.close();

  setDaemonOnline(true);
  const resumed = await connect();
  const env = await resumed.call("env.subscribe");
  assert.ok(env.threads.some((item) => item.thread_id === thread_id));
  assert.equal(env.agents.length, 1);
  assert.ok(env.agents.every((agent) => agent.kind === "fake"));
  const replay = await resumed.call("thread.subscribe", { thread_id, after_seq: snapshot.snapshot_seq });
  assert.deepEqual(replay, { mode: "catchup", from_seq: snapshot.snapshot_seq });
  const item = await resumed.next((frame) => frame.event?.item?.item_id === sent.item_id);
  assert.equal(item.stream, `thread:${thread_id}`);
  const end = await resumed.next((frame) => frame.event?.type === "turn_ended");
  assert.equal(end.seq, ended.seq);
  resumed.socket.close();
});

test("startup handles the link signal and stops its subprocess on interrupt", { timeout: 10_000 }, async (t) => {
  const temp = await mkdtemp("/tmp/s1ws-stop.");
  t.after(() => rm(temp, { recursive: true, force: true }));
  await writeFile(join(temp, "cargo"), [
    "#!/bin/sh",
    'printf "cargo-started:%s\\n" "$$" >&2',
    "exec node -e 'const hold = new (require(\"node:worker_threads\").MessageChannel)(); hold.port1.on(\"message\", () => {});'",
    "",
  ].join("\n"), { mode: 0o700 });
  const port = await ownPort();
  const origin = `http://127.0.0.1:${port}`;
  const launcher = fileURLToPath(new URL("./web-daemon.mjs", import.meta.url));
  const proc = spawn(process.execPath, [launcher, String(port)], {
    env: { ...process.env, PATH: `${temp}:${process.env.PATH}` },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const closed = once(proc, "close");
  t.after(async () => {
    proc.kill("SIGTERM");
    await closed;
  });
  const lines = createInterface({ input: proc.stderr });
  let child;
  for await (const line of lines) {
    const ready = /^cargo-started:(\d+)$/.exec(line);
    if (ready) {
      child = Number(ready[1]);
      break;
    }
  }
  assert.ok(child, "cargo was still running");
  assert.equal((await fetch(origin)).status, 503);
  const output = createInterface({ input: proc.stdout })[Symbol.asyncIterator]();
  proc.kill("SIGUSR1");
  assert.equal((await output.next()).value, "Daemon connection paused");
  proc.kill("SIGUSR1");
  assert.equal((await output.next()).value, "Daemon connection resumed");
  proc.kill("SIGINT");
  assert.deepEqual(await closed, [0, null]);
  assert.throws(() => process.kill(child, 0), { code: "ESRCH" });
  await assert.rejects(fetch(origin));
});

test("startup leaves an existing wildcard listener in place", { timeout: 10_000 }, async (t) => {
  const listener = createServer((socket) => socket.end()).listen(0, "0.0.0.0");
  await once(listener, "listening");
  t.after(() => new Promise((resolve) => listener.close(resolve)));
  const port = listener.address().port;
  const launcher = fileURLToPath(new URL("./web-daemon.mjs", import.meta.url));
  const child = spawn(process.execPath, [launcher, String(port)], { stdio: ["ignore", "ignore", "pipe"] });
  t.after(() => child.kill("SIGTERM"));
  const closed = once(child, "close");
  let stderr = "";
  for await (const chunk of child.stderr) stderr += chunk;
  assert.deepEqual(await closed, [1, null]);
  assert.match(stderr, /already in use on loopback/);
  assert.equal(listener.address().port, port);
});

test("only a supervised daemon accepts a restart, and it answers before it exits for its supervisor", { timeout: 15_000 }, async (t) => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const daemon = resolve(root, process.env.CARGO_TARGET_DIR ?? "target", "debug/s1-daemon");
  const home = await mkdtemp("/tmp/s1wsrestart.");
  t.after(() => rm(home, { recursive: true, force: true }));
  await keepOwnPorts(home);
  await writeFile(join(home, "settings.json"), JSON.stringify({
    add_project_base_directory: join(home, "projects"),
  }));

  async function start(flags) {
    const secret = randomBytes(32).toString("hex");
    const origin = "http://127.0.0.1:9";
    const proc = spawn(daemon, ["--home", home, "serve", "--dev-ws", ...flags], {
      env: { ...process.env, S1_DEV_WS_SECRET: secret, S1_DEV_WS_ORIGIN: origin, S1_FAKE_AGENT: "1" },
      stdio: ["ignore", "pipe", "inherit"],
    });
    const closed = once(proc, "close");
    t.after(async () => {
      if (proc.exitCode === null && proc.signalCode === null) proc.kill("SIGTERM");
      await closed;
    });
    let port;
    for await (const line of createInterface({ input: proc.stdout })) {
      const match = /^S1_DEV_WS_PORT=(\d+)$/.exec(line);
      if (match) {
        port = Number(match[1]);
        break;
      }
    }
    assert.ok(port, "daemon reported its loopback port");
    proc.stdout.resume();
    const socket = new WebSocket(`ws://127.0.0.1:${port}/socket`, {
      headers: { Origin: origin, "X-S1-Dev-Secret": secret },
    });
    const replies = new Map();
    const arrived = new EventEmitter();
    socket.addEventListener("message", (event) => {
      const message = JSON.parse(event.data);
      replies.set(message.id, message);
      arrived.emit("reply");
    });
    await once(socket, "open", { signal: AbortSignal.timeout(5000) });
    async function call(op, params = {}) {
      const id = randomUUID();
      socket.send(JSON.stringify({ id, op, params }));
      while (!replies.has(id)) await once(arrived, "reply", { signal: AbortSignal.timeout(5000) });
      return replies.get(id);
    }
    const hello = await call("hello", {
      version: { major: 1, minor: 0 },
      client_name: "web-daemon-restart-test",
      client_version: "0",
    });
    assert.equal(hello.ok, true);
    return { proc, closed, call };
  }

  const alone = await start([]);
  const unsupervised = await alone.call("daemon.info");
  assert.equal(unsupervised.result.restart_unavailable, "restart_unsupported");
  const refused = await alone.call("daemon.restart");
  assert.equal(refused.ok, false);
  assert.equal(refused.error.code, "restart_unsupported");
  alone.proc.kill("SIGTERM");
  assert.deepEqual(await alone.closed, [0, null]);

  const supervised = await start(["--supervised"]);
  const info = await supervised.call("daemon.info");
  assert.equal(info.result.restart_unavailable, undefined);
  const accepted = await supervised.call("daemon.restart");
  assert.equal(accepted.ok, true, JSON.stringify(accepted.error));
  assert.deepEqual(await supervised.closed, [75, null]);
});

test("a reply the daemon sends as it exits still reaches the browser", { timeout: 10_000 }, async (t) => {
  const upstream = {};
  const { proxy, setDaemonOnline } = createProxy(randomBytes(32).toString("hex"), upstream);
  const daemon = createServer((socket) => {
    socket.on("error", () => {});
    let handshake = "";
    socket.on("data", function upgrade(chunk) {
      handshake += chunk.toString("latin1");
      if (!handshake.includes("\r\n\r\n")) return;
      socket.off("data", upgrade);
      const key = /sec-websocket-key: (\S+)/i.exec(handshake)[1];
      const accept = createHash("sha1").update(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").digest("base64");
      socket.write(`HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ${accept}\r\n\r\n`);
      socket.once("data", () => {
        const reply = Buffer.from(JSON.stringify({ id: "restart", ok: true }));
        socket.end(Buffer.concat([Buffer.from([0x81, reply.length]), reply]));
        setDaemonOnline(false, false);
      });
    });
  });
  daemon.listen(0, "127.0.0.1");
  proxy.listen(0, "127.0.0.1");
  await Promise.all([once(daemon, "listening"), once(proxy, "listening")]);
  t.after(() => {
    daemon.close();
    proxy.close();
  });
  upstream.daemon = daemon.address().port;
  const origin = `http://127.0.0.1:${proxy.address().port}`;
  const ticket = await (await fetch(origin + "/s1-dev/ticket", { headers: { "X-S1-Dev": "1" } })).text();
  const socket = new WebSocket(`${origin.replace("http:", "ws:")}/s1-dev/socket?ticket=${ticket}`, { headers: { Origin: origin } });
  const replies = [];
  socket.addEventListener("message", (event) => replies.push(JSON.parse(event.data)));
  await once(socket, "open", { signal: AbortSignal.timeout(5000) });
  socket.send(JSON.stringify({ id: "restart", op: "daemon.restart", params: {} }));
  await once(socket, "close", { signal: AbortSignal.timeout(5000) });
  assert.deepEqual(replies, [{ id: "restart", ok: true }]);
});

function upgradeStatus(port, path, headers) {
  return new Promise((resolve, reject) => {
    const client = request({
      hostname: "127.0.0.1",
      port,
      path,
      headers: {
        Connection: "Upgrade",
        Upgrade: "websocket",
        "Sec-WebSocket-Key": randomBytes(16).toString("base64"),
        "Sec-WebSocket-Version": "13",
        ...headers,
      },
    });
    client.once("response", (response) => {
      response.resume();
      resolve(response.statusCode);
    });
    client.once("upgrade", (response, socket) => {
      socket.destroy();
      resolve(response.statusCode);
    });
    client.once("error", reject);
    client.end();
  });
}
