import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { constants, existsSync, watch } from "node:fs";
import { copyFile, mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { createConnection, createServer } from "node:net";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { ensurePrivateDir, instancePaths } from "./lib/dev-instance.mjs";
import { createProxy, webReady } from "./lib/web-proxy.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const port = Number(process.argv[2]);
const options = process.argv.slice(3);
const fixture = options[0] === "--fixture" ? options[1] : undefined;
const instanceRoot = options[0] === "--instance" ? options[1] : undefined;
if (options.length && (options.length !== 2 || (fixture !== "schema-v7" && instanceRoot === undefined))) {
  throw new Error("Expected --fixture schema-v7 or --instance <worktree>");
}
if (!Number.isInteger(port) || port < 1024 || port > 65535 || port === 8790) {
  throw new Error("Choose a port from 1024 to 65535, excluding 8790");
}
const persistent = instanceRoot !== undefined;
const paths = persistent ? instancePaths(instanceRoot) : undefined;
const host = "127.0.0.1";
const origin = `http://${host}:${port}`;
const homeRoot = persistent ? paths.state : await mkdtemp("/tmp/s1web.");
const home = persistent ? paths.home : join(homeRoot, "home");
const socket = persistent ? paths.socket : join(homeRoot, "d.sock");
const daemon = resolve(root, process.env.CARGO_TARGET_DIR ?? "target", "debug/s1-daemon");
const restartExitStatus = 75;
const secret = randomBytes(32).toString("hex");
const upstream = {};
const status = { daemon: "building", web: "starting", error: null };
const { proxy, setDaemonOnline } = createProxy(secret, upstream, health);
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
  setDaemonOnline(daemonOnline && status.daemon === "online");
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

async function reachable(port) {
  const connection = createConnection({ host, port, timeout: 1000 });
  try {
    await Promise.race([once(connection, "connect"), once(connection, "timeout")]);
    return connection.readyState === "open";
  } catch (error) {
    if (error.code === "ECONNREFUSED") return false;
    throw error;
  } finally {
    connection.destroy();
  }
}

async function health() {
  if (status.web === "starting" && upstream.web !== undefined && await webReady(upstream.web)) {
    status.web = "online";
  }
  return {
    id: paths?.id ?? null,
    root: paths?.root ?? null,
    pid: process.pid,
    url: `${origin}/`,
    home,
    daemon: status.daemon,
    web: status.web,
    error: status.error,
  };
}

async function pickPort() {
  const server = createServer();
  server.listen(0, host);
  await once(server, "listening");
  const webPort = server.address().port;
  await new Promise((resolve) => server.close(resolve));
  return webPort;
}

const env = { ...process.env, S1_HOME: home, S1_SOCKET: socket, S1_FAKE_AGENT: "mixed" };
if (!persistent) {
  env.S1_TEST_ACP_REGISTRY_EXECUTABLE = join(root, "crates/s1-daemon/tests/fixtures/acp-registry/agent.py");
}
let backend;
let daemonWork = Promise.resolve();
let daemonFailed;
const daemonFailure = new Promise((resolve) => { daemonFailed = resolve; });

function exclusive(task) {
  const run = daemonWork.then(task);
  daemonWork = run.catch(() => {});
  return run;
}

async function buildDaemon() {
  await command("cargo", ["build", "-q", "-p", "s1-daemon", "--features", "dev-ws,fake-agent"]);
}

async function startDaemon() {
  const back = child(daemon, ["--home", home, "--socket", socket, "serve", "--dev-ws", "--supervised"], {
    env: { ...env, S1_DEV_WS_ORIGIN: origin, S1_DEV_WS_SECRET: secret },
    stdio: ["ignore", "pipe", "inherit"],
  });
  const lines = createInterface({ input: back.process.stdout });
  let reported;
  for await (const line of lines) {
    const ready = /^S1_DEV_WS_PORT=(\d+)$/.exec(line);
    if (ready) {
      reported = Number(ready[1]);
      break;
    }
  }
  if (reported === undefined) throw new Error("Daemon did not report its development WebSocket port");
  back.process.stdout.resume();
  back.closed.then((code) => {
    if (backend !== back || stopping) return;
    backend = undefined;
    upstream.daemon = undefined;
    setDaemonOnline(false, false);
    if (code === restartExitStatus) {
      restartDaemon();
      return;
    }
    status.daemon = "failed";
    status.error = "Daemon exited; save a daemon source file or run scripts/dev.sh restart";
    console.error(status.error);
    daemonFailed(code);
  }, () => {});
  upstream.daemon = reported;
  backend = back;
  status.daemon = "online";
  status.error = null;
  setDaemonOnline(daemonOnline);
  return back;
}

function restartDaemon() {
  console.log("Daemon asked to restart");
  status.daemon = "building";
  exclusive(async () => {
    if (backend || stopping) return;
    await startDaemon();
    console.log("Daemon restarted");
  }).catch((error) => {
    if (stopping) return;
    status.daemon = "failed";
    status.error = String(error.message ?? error);
    console.error(`Daemon restart failed: ${status.error}`);
    daemonFailed(1);
  });
}

async function stopDaemon() {
  setDaemonOnline(false);
  const running = backend;
  backend = undefined;
  upstream.daemon = undefined;
  if (!running) return;
  running.process.kill("SIGTERM");
  const timer = setTimeout(() => running.process.kill("SIGKILL"), 5000);
  await running.closed.catch(() => {});
  clearTimeout(timer);
}

async function sandbox() {
  if (!persistent) {
    return { workspace: await captured(join(root, "scripts/sandbox-repo.sh"), [homeRoot]), seeded: false };
  }
  try {
    const saved = JSON.parse(await readFile(paths.sandbox, "utf8"));
    if (existsSync(saved.workspace)) return saved;
  } catch {}
  const created = { workspace: await captured(join(root, "scripts/sandbox-repo.sh"), [paths.state]), seeded: false };
  await writeFile(paths.sandbox, JSON.stringify(created) + "\n");
  return created;
}

function watchDaemonSources() {
  let timer;
  let rebuilding = false;
  let again = false;
  const rebuild = async () => {
    if (rebuilding) {
      again = true;
      return;
    }
    rebuilding = true;
    do {
      again = false;
      console.log("Daemon sources changed; rebuilding");
      status.daemon = "building";
      try {
        await buildDaemon();
        await exclusive(async () => {
          await stopDaemon();
          await startDaemon();
        });
        console.log("Daemon restarted");
      } catch (error) {
        if (stopping) break;
        status.daemon = backend ? "online" : "failed";
        status.error = String(error.message ?? error);
        console.error(`Daemon rebuild failed; ${backend ? "keeping the previous daemon" : "no daemon running"}: ${status.error}`);
      }
    } while (again && !stopping);
    rebuilding = false;
  };
  const schedule = () => {
    clearTimeout(timer);
    timer = setTimeout(rebuild, 300);
  };
  watch(join(root, "crates"), { recursive: true }, (_event, file) => {
    if (!file || !String(file).split("/").includes("target")) schedule();
  }).unref();
  watch(root, (_event, file) => {
    if (file === "Cargo.toml" || file === "Cargo.lock") schedule();
  }).unref();
}

function exitWhenWorktreeIsRemoved() {
  const timer = setInterval(() => {
    if (!existsSync(join(paths.root, ".git"))) {
      console.log("Worktree removed; stopping");
      finish(0);
    }
  }, 30_000);
  timer.unref();
}

async function launch() {
  await mkdir(home, { recursive: true });
  if (persistent) {
    ensurePrivateDir(join(socket, ".."));
  } else {
    await writeFile(join(home, "settings.json"), JSON.stringify({
      add_project_base_directory: join(homeRoot, "projects"),
    }));
  }
  if (await reachable(port)) throw new Error(`Port ${port} is already in use on loopback`);
  if (stopping) return;
  proxy.listen(port, host);
  await once(proxy, "listening");
  if (persistent) {
    await writeFile(paths.runner, JSON.stringify({ pid: process.pid, port, id: paths.id }) + "\n");
  }
  await buildDaemon();
  if (fixture) {
    await copyFile(
      join(root, "crates/s1-daemon/tests/fixtures/schema-v7.sqlite3"),
      join(home, "s1code.db"),
      constants.COPYFILE_EXCL,
    );
  }
  const seed = await sandbox();
  await exclusive(startDaemon);
  if (!seed.seeded) {
    await command(join(root, "scripts/seed-development.sh"), [daemon, seed.workspace], {
      env,
      stdio: ["ignore", "ignore", "inherit"],
    });
    if (persistent) await writeFile(paths.sandbox, JSON.stringify({ ...seed, seeded: true }) + "\n");
  }
  do {
    upstream.web = await pickPort();
  } while (upstream.web === 8790 || upstream.web === port);
  const web = child("nsh", ["run", "--target", "web", "--port", String(upstream.web)], {
    cwd: join(root, "app"),
    env: { ...env, CARGO: join(root, "scripts/lib/web-cargo.sh") },
  });
  console.log(`S1 web development proxy ${origin}/ (PID ${process.pid}, data ${home})`);
  if (!persistent) return Promise.race([daemonFailure, web.closed]);
  watchDaemonSources();
  exitWhenWorktreeIsRemoved();
  return web.closed;
}

try {
  process.exitCode = (await Promise.race([launch(), finished])) ?? 1;
} catch (error) {
  console.error(error.message ?? error);
  process.exitCode = 1;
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
  if (persistent) {
    try {
      const recorded = JSON.parse(await readFile(paths.runner, "utf8"));
      if (recorded.pid === process.pid) await rm(paths.runner, { force: true });
    } catch {}
  } else {
    await rm(homeRoot, { recursive: true, force: true });
  }
}
