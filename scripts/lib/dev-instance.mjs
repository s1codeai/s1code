import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

export const PORT_BASE = 18000;
export const PORT_SPAN = 1000;
export const RESERVED_PORT = 8790;

export function worktreeId(root) {
  return createHash("sha256").update(realpathSync(root)).digest("hex").slice(0, 12);
}

export function registryDir(env = process.env) {
  if (env.S1_DEV_REGISTRY) return env.S1_DEV_REGISTRY;
  if (process.platform === "darwin") return join(homedir(), "Library/Caches/s1code-dev");
  return join(env.XDG_CACHE_HOME || join(homedir(), ".cache"), "s1code-dev");
}

export function instancePaths(root, env = process.env) {
  const real = realpathSync(root);
  const id = worktreeId(real);
  const uid = typeof process.getuid === "function" ? process.getuid() : 0;
  const state = join(real, ".s1dev");
  return {
    root: real,
    id,
    state,
    home: join(state, "home"),
    sandbox: join(state, "sandbox.json"),
    runner: join(state, "runner.json"),
    log: join(state, "dev.log"),
    socketDir: join(env.S1_DEV_SOCKET_DIR || "/tmp", `s1dev-${uid}`),
    socket: join(env.S1_DEV_SOCKET_DIR || "/tmp", `s1dev-${uid}`, `${id}.sock`),
    ports: join(registryDir(env), "ports"),
  };
}

export function preferredSlot(root) {
  return createHash("sha256").update(realpathSync(root)).digest().readUInt32BE(0) % PORT_SPAN;
}

function readClaim(file) {
  try {
    return JSON.parse(readFileSync(file, "utf8"));
  } catch {
    return null;
  }
}

export function claims(portsDir) {
  if (!existsSync(portsDir)) return [];
  return readdirSync(portsDir)
    .filter((name) => /^\d+\.json$/.test(name))
    .map((name) => ({ port: Number(name.slice(0, -5)), ...readClaim(join(portsDir, name)) }))
    .filter((claim) => typeof claim.root === "string")
    .sort((a, b) => a.port - b.port);
}

export function claimPort(portsDir, root) {
  const real = realpathSync(root);
  mkdirSync(portsDir, { recursive: true });
  const existing = claims(portsDir).find((claim) => claim.root === real);
  if (existing) return existing.port;
  const start = preferredSlot(real);
  for (let i = 0; i < PORT_SPAN; i++) {
    const port = PORT_BASE + ((start + i) % PORT_SPAN);
    if (port === RESERVED_PORT) continue;
    const file = join(portsDir, `${port}.json`);
    for (let attempt = 0; attempt < 2; attempt++) {
      try {
        writeFileSync(file, JSON.stringify({ root: real }) + "\n", { flag: "wx" });
        return port;
      } catch (error) {
        if (error.code !== "EEXIST") throw error;
      }
      const owner = readClaim(file);
      if (owner?.root === real) return port;
      if (owner && existsSync(owner.root)) break;
      rmSync(file, { force: true });
    }
  }
  throw new Error(`No free development port in ${PORT_BASE}-${PORT_BASE + PORT_SPAN - 1}`);
}

export function releaseClaim(portsDir, port) {
  rmSync(join(portsDir, `${port}.json`), { force: true });
}

export function ensurePrivateDir(dir) {
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const stat = lstatSync(dir);
  const uid = typeof process.getuid === "function" ? process.getuid() : stat.uid;
  if (!stat.isDirectory() || stat.uid !== uid || (stat.mode & 0o077) !== 0) {
    throw new Error(`${dir} must be a directory owned by you with mode 0700`);
  }
}
