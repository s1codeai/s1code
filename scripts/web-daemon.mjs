import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { constants } from "node:fs";
import { copyFile, mkdtemp, mkdir, rm } from "node:fs/promises";
import { createConnection, createServer } from "node:net";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { createProxy } from "./lib/web-proxy.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const port = Number(process.argv[2]);
const fixture = process.argv.slice(3);
if (fixture.length && (fixture.length !== 2 || fixture[0] !== "--fixture" || fixture[1] !== "schema-v7")) {
  throw new Error("Expected --fixture schema-v7");
}
if (!Number.isInteger(port) || port < 1024 || port > 65535 || port === 8790) {
  throw new Error("Choose a port from 1024 to 65535, excluding 8790");
}
const host = "127.0.0.1";
const origin = `http://${host}:${port}`;
const homeRoot = await mkdtemp("/tmp/s1web.");
const home = join(homeRoot, "home");
const socket = join(homeRoot, "d.sock");
const daemon = resolve(root, process.env.CARGO_TARGET_DIR ?? "target", "debug/s1-daemon");
const secret = randomBytes(32).toString("hex");
const upstream = {};
const { proxy, setDaemonOnline } = createProxy(secret, upstream);
const children = new Set();
const sockets = new Set();
proxy.on("connection", (connection) => {
  sockets.add(connection);
  connection.once("close", () => sockets.delete(connection));
});

let stopping = false;
let finish;
const finished = new Promise((resolve) => { finish = resolve; });
for (const signal of ["SIGINT", "SIGTERM"]) {
  process.once(signal, () => finish(0));
}

let daemonOnline = true;
process.on("SIGUSR1", () => {
  daemonOnline = !daemonOnline;
  setDaemonOnline(daemonOnline);
  console.log(daemonOnline ? "Daemon connection resumed" : "Daemon connection paused");
});

function child(command, args, options = {}) {
  if (stopping) throw new Error("Web development proxy is shutting down");
  const process = spawn(command, args, { cwd: root, stdio: ["ignore", "inherit", "inherit"], ...options });
  const closed = new Promise((resolve, reject) => {
    process.once("error", reject);
    process.once("close", (code) => resolve(code));
  });
  const running = { process, closed };
  children.add(running);
  closed.then(() => children.delete(running), () => children.delete(running));
  return running;
}

async function command(program, args, options) {
  const running = child(program, args, options);
  const code = await running.closed;
  if (code !== 0) throw new Error(`${program} exited with status ${code}`);
}

async function captured(program, args) {
  const running = child(program, args, { stdio: ["ignore", "pipe", "inherit"] });
  let output = "";
  for await (const chunk of running.process.stdout) output += chunk;
  if (await running.closed !== 0) throw new Error(`${program} failed`);
  return output.trim();
}

async function requireUnusedPort(port) {
  const connection = createConnection({ host, port, timeout: 1000 });
  try {
    await Promise.race([
      once(connection, "connect"),
      once(connection, "timeout"),
    ]);
  } catch (error) {
    if (error.code === "ECONNREFUSED") return;
    throw error;
  } finally {
    connection.destroy();
  }
  throw new Error(`Port ${port} is already in use on loopback`);
}

async function pickPort() {
  const server = createServer();
  server.listen(0, host);
  await once(server, "listening");
  const webPort = server.address().port;
  await new Promise((resolve) => server.close(resolve));
  return webPort;
}

async function launch() {
  await mkdir(home);
  await requireUnusedPort(port);
  if (stopping) return;
  proxy.listen(port, host);
  await once(proxy, "listening");
  await command("cargo", ["build", "-q", "-p", "s1-daemon", "--features", "dev-ws"]);
  if (fixture.length) {
    await copyFile(
      join(root, "crates/s1-daemon/tests/fixtures/schema-v7.sqlite3"),
      join(home, "s1code.db"),
      constants.COPYFILE_EXCL,
    );
  }
  const workspace = await captured(join(root, "scripts/sandbox-repo.sh"), [homeRoot]);
  const daemonArgs = ["--home", home, "--socket", socket];
  const env = { ...process.env, S1_HOME: home, S1_SOCKET: socket, S1_FAKE_AGENT: "1" };
  const back = child(daemon, [...daemonArgs, "serve", "--dev-ws"], {
    env: { ...env, S1_DEV_WS_ORIGIN: origin, S1_DEV_WS_SECRET: secret },
    stdio: ["ignore", "pipe", "inherit"],
  });
  const lines = createInterface({ input: back.process.stdout });
  for await (const line of lines) {
    const ready = /^S1_DEV_WS_PORT=(\d+)$/.exec(line);
    if (ready) {
      upstream.daemon = Number(ready[1]);
      break;
    }
  }
  if (upstream.daemon === undefined) throw new Error("Daemon did not report its development WebSocket port");
  await command(daemon, [...daemonArgs, "chat", "--agent", "fake", "--model", "tools-rich", "--project", workspace, "Show tool activity"], {
    env,
    stdio: ["ignore", "ignore", "inherit"],
  });
  do {
    upstream.web = await pickPort();
  } while (upstream.web === 8790 || upstream.web === port);
  const web = child("nsh", ["run", "--target", "web", "--port", String(upstream.web)], {
    cwd: join(root, "app"),
    env,
  });
  console.log(`S1 web development proxy ${origin}/ (PID ${process.pid}, data ${home})`);
  return Promise.race([back.closed, web.closed]);
}

try {
  process.exitCode = (await Promise.race([launch(), finished])) ?? 1;
} finally {
  stopping = true;
  proxy.close();
  for (const socket of sockets) socket.destroy();
  const active = [...children];
  for (const running of active) running.process.kill("SIGTERM");
  const timeout = setTimeout(() => {
    for (const running of children) running.process.kill("SIGKILL");
  }, 2000);
  await Promise.allSettled(active.map((running) => running.closed));
  clearTimeout(timeout);
  await rm(homeRoot, { recursive: true, force: true });
}
