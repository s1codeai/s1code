import { spawn, spawnSync } from "node:child_process";
import { closeSync, existsSync, mkdirSync, openSync, readFileSync, rmSync, writeSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { claimPort, claims, instancePaths, releaseClaim } from "./lib/dev-instance.mjs";

const root = fileURLToPath(new URL("..", import.meta.url));
const paths = instancePaths(root);
const [action = "start", ...rest] = process.argv.slice(2);
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function health(port) {
  try {
    const response = await fetch(`http://127.0.0.1:${port}/s1-dev/health`, { signal: AbortSignal.timeout(1500) });
    if (!response.ok) return { foreign: true };
    const body = await response.json();
    return typeof body.pid === "number" ? body : { foreign: true };
  } catch (error) {
    return error.cause?.code === "ECONNREFUSED" ? null : { foreign: true };
  }
}

function alive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

function recordedRunner() {
  try {
    return JSON.parse(readFileSync(paths.runner, "utf8"));
  } catch {
    return null;
  }
}

function isOurRunner(pid) {
  const result = spawnSync("ps", ["-o", "command=", "-p", String(pid)], { encoding: "utf8" });
  const commandLine = result.stdout ?? "";
  return commandLine.includes("scripts/web-daemon.mjs") && commandLine.includes(`--instance ${paths.root}`);
}

function tail(lines = 40) {
  if (!existsSync(paths.log)) return "";
  return readFileSync(paths.log, "utf8").split("\n").slice(-lines - 1).join("\n");
}

function describe(state) {
  if (state.daemon === "failed") return `daemon failed: ${state.error}`;
  if (state.daemon === "building") return "building the daemon";
  if (state.web !== "online") return "building the web client (the first run in a worktree takes several minutes)";
  return "ready";
}

async function waitUntilReady(port, runner) {
  let last = "";
  for (;;) {
    const state = await health(port);
    if (state && !state.foreign && state.id === paths.id) {
      runner = state.pid;
      const phase = describe(state);
      if (phase !== last) console.error(`s1code dev: ${phase}`);
      last = phase;
      if (state.daemon === "online" && state.web === "online") return state;
      if (state.daemon === "failed" && state.web === "online") return state;
    }
    if (runner !== undefined && !alive(runner)) {
      console.error(tail());
      throw new Error(`The dev runner exited during startup; full log: ${paths.log}`);
    }
    await pause(500);
  }
}

function printReady(state) {
  console.log(state.url);
  console.error(`  worktree ${paths.root}`);
  console.error(`  data     ${paths.home}`);
  console.error(`  log      ${paths.log}`);
  if (state.daemon === "failed") console.error(`  warning  ${state.error}`);
}

async function running() {
  const recorded = recordedRunner();
  if (!recorded) return null;
  const state = await health(recorded.port);
  if (state && !state.foreign && state.id === paths.id && state.pid === recorded.pid) return { ...recorded, state };
  return null;
}

async function start() {
  const current = await running();
  if (current) {
    printReady(await waitUntilReady(current.port, current.pid));
    return;
  }
  const port = claimPort(paths.ports, paths.root);
  const occupant = await health(port);
  if (occupant) {
    throw new Error(
      `Port ${port} is registered to this worktree but another process listens on it.\n` +
      `Inspect it with: lsof -nP -iTCP:${port} -sTCP:LISTEN`,
    );
  }
  mkdirSync(paths.state, { recursive: true });
  const log = openSync(paths.log, "a");
  writeSync(log, `\n=== s1code dev ${new Date().toISOString()} port ${port} ===\n`);
  const runner = spawn(process.execPath, [join(root, "scripts/web-daemon.mjs"), String(port), "--instance", paths.root], {
    cwd: root,
    detached: true,
    stdio: ["ignore", log, log],
  });
  closeSync(log);
  runner.unref();
  console.error(`s1code dev: starting on port ${port} (PID ${runner.pid})`);
  printReady(await waitUntilReady(port, runner.pid));
}

async function stop() {
  const current = await running();
  const recorded = recordedRunner();
  const pid = current?.pid ?? (recorded && alive(recorded.pid) && isOurRunner(recorded.pid) ? recorded.pid : undefined);
  if (pid === undefined) {
    rmSync(paths.runner, { force: true });
    console.error("s1code dev: not running");
    return;
  }
  process.kill(pid, "SIGTERM");
  for (let i = 0; i < 100 && alive(pid); i++) await pause(100);
  if (alive(pid)) throw new Error(`The dev runner (PID ${pid}) did not stop; see ${paths.log}`);
  console.error(`s1code dev: stopped PID ${pid}`);
}

async function status() {
  const current = await running();
  if (!current) {
    console.log("not running");
    return;
  }
  console.log(JSON.stringify(current.state, null, 2));
}

function reset() {
  let sandbox;
  try {
    sandbox = JSON.parse(readFileSync(paths.sandbox, "utf8")).workspace;
  } catch {}
  rmSync(paths.home, { recursive: true, force: true });
  rmSync(paths.sandbox, { force: true });
  if (sandbox && sandbox.startsWith(paths.state + "/")) {
    rmSync(join(sandbox, ".."), { recursive: true, force: true });
  }
}

async function list(pruneGone) {
  for (const claim of claims(paths.ports)) {
    const gone = !existsSync(claim.root);
    const state = await health(claim.port);
    const owned = state && !state.foreign && state.root === claim.root;
    if (pruneGone && gone) {
      if (owned) {
        process.kill(state.pid, "SIGTERM");
        for (let i = 0; i < 100 && alive(state.pid); i++) await pause(100);
      }
      releaseClaim(paths.ports, claim.port);
      console.log(`${claim.port}  released  ${claim.root}`);
      continue;
    }
    const label = owned ? describe(state) : gone ? "worktree removed" : state ? "port used by another process" : "stopped";
    console.log(`${claim.port}  ${label.padEnd(12)}  ${claim.root}`);
  }
}

const actions = {
  start,
  stop,
  status,
  restart: async () => { await stop(); await start(); },
  reset: async () => { await stop(); reset(); await start(); },
  url: async () => console.log(`http://127.0.0.1:${claimPort(paths.ports, paths.root)}/`),
  logs: async () => {
    if (rest[0] === "-f") spawnSync("tail", ["-n", "100", "-f", paths.log], { stdio: "inherit" });
    else console.log(tail(100));
  },
  ls: () => list(false),
  prune: () => list(true),
};

if (!actions[action]) {
  console.error("usage: scripts/dev.sh [start|stop|restart|status|url|logs [-f]|reset|ls|prune]");
  process.exit(2);
}
try {
  await actions[action]();
} catch (error) {
  console.error(`s1code dev: ${error.message ?? error}`);
  process.exit(1);
}
