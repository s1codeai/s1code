import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { SLOTS, configure, harvest, plant } from "./lib/build-cache.mjs";

const wrapper = fileURLToPath(new URL("lib/rustc-slot", import.meta.url));
const compiler = "process.stdout.write('started'); process.stdin.resume(); process.stdin.on('end', () => process.exit(0));";

function scratch(t) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "s1cache.")));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

function slots(t, count) {
  const dir = scratch(t);
  for (const name of [...Array(count).keys()].map((index) => `slot-${index}`).concat("s1_daemon")) writeFileSync(join(dir, name), "");
  return dir;
}

function compile(t, dir, crate) {
  const child = spawn(wrapper, [process.execPath, "-e", compiler, "--", "--crate-name", crate], {
    env: { ...process.env, S1_BUILD_SLOTS: dir },
    stdio: ["pipe", "pipe", "inherit"],
  });
  t.after(() => child.kill("SIGKILL"));
  let running = false;
  const started = once(child.stdout, "data").then(() => { running = true; });
  return { child, started, running: () => running, closed: once(child, "close"), finish: () => child.stdin.end() };
}

test("compilers from different builds share the slots", async (t) => {
  const dir = slots(t, 2);
  const first = compile(t, dir, "a");
  const second = compile(t, dir, "b");
  await Promise.all([first.started, second.started]);
  const third = compile(t, dir, "c");
  await compile(t, dir, "___").started;
  assert.equal(third.running(), false);
  first.finish();
  await third.started;
});

test("only one daemon compiler runs while other crates continue", async (t) => {
  const dir = slots(t, 3);
  const daemon = compile(t, dir, "s1_daemon");
  await daemon.started;
  const next = compile(t, dir, "s1_daemon");
  await compile(t, dir, "other").started;
  assert.equal(next.running(), false);
  daemon.finish();
  await next.started;
});

test("a killed compiler gives its slot back", async (t) => {
  const dir = slots(t, 1);
  const killed = compile(t, dir, "a");
  await killed.started;
  const next = compile(t, dir, "b");
  killed.child.kill("SIGKILL");
  await next.started;
});

test("a missing slot directory never blocks a build", async (t) => {
  await compile(t, join(scratch(t), "gone"), "s1_daemon").started;
});

test("the wrapper passes on the compiler's exit status", async (t) => {
  const child = spawn(wrapper, [process.execPath, "-e", "process.exit(7)", "--", "--crate-name", "a"], { env: { ...process.env, S1_BUILD_SLOTS: slots(t, 1) } });
  assert.deepEqual(await once(child, "close"), [7, null]);
});

test("configure points Cargo at the shared slots", (t) => {
  const dir = scratch(t);
  mkdirSync(join(dir, ".cargo"));
  configure(dir, { S1_DEV_REGISTRY: join(dir, "registry") });
  const config = readFileSync(join(dir, ".cargo/local.toml"), "utf8");
  assert.match(config, new RegExp(`^jobs = ${SLOTS}$`, "m"));
  assert.match(config, /^rustc-wrapper = "scripts\/lib\/rustc-slot"$/m);
  assert.equal(readdirSync(join(dir, "registry/slots")).filter((name) => name.startsWith("slot-")).length, SLOTS);
});

test("a new checkout starts with finished dependencies and no workspace crate", { skip: process.platform !== "darwin" }, (t) => {
  const dir = scratch(t);
  const unit = (path, done) => {
    const full = join(dir, "old/target", path.includes("wasm32") ? "" : "debug/build", path);
    mkdirSync(join(full, "fingerprint"), { recursive: true });
    writeFileSync(join(full, "fingerprint/lib-x.json"), "{}");
    writeFileSync(join(full, "fingerprint/lib-x"), done ? "0123456789abcdef" : "");
    writeFileSync(join(full, "artifact"), path);
  };
  unit("serde/1", true);
  unit("serde/2", false);
  unit("s1-daemon/3", true);
  unit("wasm32-unknown-unknown/debug/build/nsh-core/4", true);
  mkdirSync(join(dir, "new"));
  assert.equal(harvest(join(dir, "old"), join(dir, "seed"), new Set(["serde", "nsh-core"])), 1);
  assert.equal(harvest(join(dir, "old"), join(dir, "seed"), new Set(["serde", "nsh-core"])), 0);
  assert.deepEqual(plant(join(dir, "seed"), join(dir, "new")), ["target"]);
  const built = join(dir, "new/target/debug/build");
  assert.equal(readFileSync(join(built, "serde/1/artifact"), "utf8"), "serde/1");
  assert.equal(existsSync(join(built, "serde/2")), false);
  assert.equal(existsSync(join(built, "s1-daemon")), false);
  assert.equal(existsSync(join(dir, "new/target/wasm32-unknown-unknown")), false);
  assert.deepEqual(plant(join(dir, "seed"), join(dir, "new")), []);
  assert.deepEqual(readdirSync(dirname(join(dir, "new/target"))), ["target"]);
});
