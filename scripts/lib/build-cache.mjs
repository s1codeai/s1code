import { execFileSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { registryDir } from "./dev-instance.mjs";

export const SLOTS = 4;
const STALE_MS = 7 * 86_400_000;
const LOCKFILES = ["Cargo.lock", "app/ext/s1-native/Cargo.lock", "app/.nsh/rust/Cargo.lock"];
const TARGETS = ["target", "app/target"];

function writeChanged(file, text) {
  if (existsSync(file) && readFileSync(file, "utf8") === text) return;
  const staged = `${file}.${process.pid}`;
  writeFileSync(staged, text);
  renameSync(staged, file);
}

export function configure(root, env = process.env) {
  const slots = join(registryDir(env), "slots");
  mkdirSync(slots, { recursive: true });
  const names = [...Array(SLOTS).keys()].map((index) => `slot-${index}`).concat("s1_daemon");
  for (const name of names) {
    if (!existsSync(join(slots, name))) writeFileSync(join(slots, name), "");
  }
  writeChanged(join(root, ".cargo/local.toml"), [
    "[build]",
    `jobs = ${SLOTS}`,
    'rustc-wrapper = "scripts/lib/rustc-slot"',
    "",
    "[env]",
    `S1_BUILD_SLOTS = ${JSON.stringify(slots)}`,
    "",
  ].join("\n"));
}

function packages(root) {
  const local = new Set();
  const published = new Map();
  for (const lockfile of LOCKFILES) {
    const path = join(root, lockfile);
    if (!existsSync(path)) continue;
    for (const block of readFileSync(path, "utf8").split("[[package]]").slice(1)) {
      const name = /^name = "(.+)"$/m.exec(block)[1];
      if (/^source = /m.test(block)) published.set(block.trim(), name);
      else local.add(name);
    }
  }
  const blocks = [...published].filter(([, name]) => !local.has(name));
  return {
    names: new Set(blocks.map(([, name]) => name)),
    digest: blocks.map(([block]) => block).sort().join("\n"),
  };
}

function unitRoots(dir, depth = 0) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).filter((entry) => entry.isDirectory()).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (entry.name === "build") return [path];
    return depth < 3 && !["incremental", "examples", "nsh-web"].includes(entry.name) ? unitRoots(path, depth + 1) : [];
  });
}

function finished(unit) {
  const marks = join(unit, "fingerprint");
  if (!existsSync(marks)) return false;
  const files = readdirSync(marks);
  return files.some((name) => name.endsWith(".json") && statSync(join(marks, name.slice(0, -5)), { throwIfNoEntry: false })?.size > 0);
}

function shareable(units, name, names) {
  const patched = units.includes("/wasm32-unknown-unknown/") && name.startsWith("nsh-");
  return names.has(name) && !patched;
}

function clone(sources, destination) {
  execFileSync("/bin/cp", ["-Rcp", ...sources, destination]);
}

export function harvest(from, seed, names) {
  const staging = join(seed, `staging-${process.pid}-${randomBytes(4).toString("hex")}`);
  let added = 0;
  try {
    for (const target of TARGETS) {
      for (const units of unitRoots(join(from, target))) {
        for (const name of readdirSync(units).filter((entry) => shareable(units, entry, names))) {
          const kept = join(seed, "tree", relative(from, units), name);
          const missing = readdirSync(join(units, name)).filter((unit) => !existsSync(join(kept, unit)) && finished(join(units, name, unit)));
          if (missing.length === 0) continue;
          mkdirSync(staging, { recursive: true });
          mkdirSync(kept, { recursive: true });
          clone(missing.map((unit) => join(units, name, unit)), staging);
          for (const unit of missing) {
            try {
              renameSync(join(staging, unit), join(kept, unit));
              added += 1;
            } catch (error) {
              if (error.code !== "ENOTEMPTY" && error.code !== "EEXIST") throw error;
              rmSync(join(staging, unit), { recursive: true, force: true });
            }
          }
        }
      }
    }
  } finally {
    rmSync(staging, { recursive: true, force: true });
  }
  return added;
}

export function plant(seed, root) {
  const planted = [];
  for (const target of TARGETS) {
    const source = join(seed, "tree", target);
    const destination = join(root, target);
    if (!existsSync(source) || existsSync(destination)) continue;
    const staging = `${destination}.seed-${process.pid}`;
    try {
      clone([source], staging);
      renameSync(staging, destination);
      planted.push(target);
    } catch (error) {
      if (error.code !== "ENOTEMPTY" && error.code !== "EEXIST") throw error;
    } finally {
      rmSync(staging, { recursive: true, force: true });
    }
  }
  return planted;
}

function siblings(root) {
  const listed = execFileSync("git", ["-C", root, "worktree", "list", "--porcelain"], { encoding: "utf8" });
  return listed.split("\n").filter((line) => line.startsWith("worktree ")).map((line) => line.slice(9))
    .filter((path) => path !== root && existsSync(join(path, "Cargo.lock")));
}

export function seed(root, env = process.env) {
  const rustc = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const { names, digest } = packages(root);
  const key = createHash("sha256").update(rustc).update(digest).digest("hex").slice(0, 16);
  const seeds = join(registryDir(env), "seeds");
  const current = join(seeds, key);
  mkdirSync(current, { recursive: true });
  utimesSync(current, new Date(), new Date());
  let added = 0;
  for (const other of siblings(root)) {
    if (packages(other).digest === digest) added += harvest(other, current, names);
  }
  for (const name of readdirSync(seeds)) {
    if (name !== key && Date.now() - statSync(join(seeds, name)).mtimeMs > STALE_MS) {
      rmSync(join(seeds, name), { recursive: true, force: true });
    }
  }
  return { added, planted: plant(current, root) };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = join(dirname(fileURLToPath(import.meta.url)), "../..").replace(/\/$/, "");
  if (process.argv[2] === "configure") configure(root);
  else if (process.argv[2] === "seed") {
    const { added, planted } = seed(root);
    console.error(`s1code build cache: ${added} new units, started ${planted.join(" and ") || "nothing"} from the shared cache`);
  } else throw new Error("usage: build-cache.mjs configure|seed");
}
