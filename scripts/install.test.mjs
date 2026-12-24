import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";

const installer = new URL("./install.sh", import.meta.url).pathname;

const daemon = (services) => `#!/bin/sh
root="$2"
shift 2
case "$*" in
  "service install")
    ${services ? "" : "exit 1"}
    mkdir -p "$root/runtime"
    cp "$0" "$root/runtime/s1-launcher"
    touch "$root/up"
    ;;
  "service uninstall") ${services ? 'rm -f "$root/up"' : "exit 1"} ;;
  "service-launcher --detached")
    mkdir -p "$root/runtime"
    cp "$0" "$root/runtime/s1-launcher"
    exec "$root/runtime/s1-launcher" --home "$root" service-launcher
    ;;
  service-launcher)
    touch "$root/up"
    trap 'rm -f "$root/up"; exit 0' TERM
    while [ -f "$root/up" ]; do sleep 0.05; done
    ;;
  "devices list") [ -f "$root/up" ] ;;
  "connect --for "*) echo "asked $3"; echo unlink_pending >"$root/listed" ;;
  "connect unlink") printf '{"tunnel":"%s"}\n' "$(cat "$root/listed" 2>/dev/null || echo unlinked)" | tee "$root/account" ;;
esac
`;

function machine(t, { services = true, damaged = false } = {}) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "s1install.")));
  const home = join(dir, "home");
  const release = join(dir, "releases/latest/download");
  const build = join(dir, "build");
  for (const path of [home, release, build]) mkdirSync(path, { recursive: true });
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(join(build, "s1-daemon"), daemon(services), { mode: 0o755 });
  const os = process.platform === "darwin" ? "macos" : "linux";
  const asset = `s1-daemon-${os}-${process.arch}.tar.gz`;
  execFileSync("tar", ["-czf", join(release, asset), "-C", build, "s1-daemon"]);
  const digest = createHash("sha256").update(readFileSync(join(release, asset))).digest("hex");
  writeFileSync(join(release, "SHA256SUMS"), `${damaged ? "0".repeat(64) : digest}  ${asset}\n`);
  const env = { PATH: process.env.PATH, HOME: home, S1CODE_RELEASES_URL: `file://${dir}/releases`, S1CODE_APPLICATIONS: join(dir, "Applications") };
  const run = (...args) => spawnSync("sh", ["-s", "--", ...args], { env, input: readFileSync(installer), encoding: "utf8" });
  return { root: join(home, ".s1code"), link: join(home, ".local/bin/s1-daemon"), run };
}

test("one command installs, starts and asks to join, and another removes it but keeps the chats", (t) => {
  const { root, link, run } = machine(t);
  const installed = run("--for", "you@example.com");
  assert.equal(installed.status, 0, installed.stderr);
  assert.match(installed.stdout, /Downloading s1code\.\.\.\nStarting s1code\.\.\.\n\nasked you@example\.com\n/);
  assert.ok(existsSync(join(root, "up")));
  assert.ok(lstatSync(link).isSymbolicLink());
  const again = run();
  assert.match(again.stdout, /already running here/);
  assert.doesNotMatch(again.stdout, /Downloading/);
  const other = run("--version", "9.9.9");
  assert.equal(other.status, 1);
  assert.match(other.stderr, /already installed here/);
  writeFileSync(join(root, "s1.db"), "chats");
  const removed = run("--uninstall");
  assert.equal(removed.status, 0, removed.stderr);
  assert.match(removed.stdout, /Your chats stay in/);
  assert.match(removed.stdout, /stays in your S1 Connect account until you remove it/);
  assert.match(readFileSync(join(root, "account"), "utf8"), /unlink_pending/);
  assert.ok(!existsSync(link));
  assert.ok(!existsSync(join(root, "runtime")));
  assert.equal(readFileSync(join(root, "s1.db"), "utf8"), "chats");
});

test("a system without user services runs it in the background and says so", (t) => {
  const { root, run } = machine(t, { services: false });
  const installed = run();
  assert.equal(installed.status, 0, installed.stderr);
  assert.match(installed.stdout, /no user services/);
  assert.match(installed.stdout, /choose Add machine/);
  const pid = Number(readFileSync(join(root, "runtime/install.pid"), "utf8"));
  assert.doesNotThrow(() => process.kill(pid, 0));
  const removed = run("--uninstall");
  assert.equal(removed.status, 0, removed.stderr);
  assert.doesNotMatch(removed.stdout, /S1 Connect/);
  assert.throws(() => process.kill(pid, 0));
});

test("a damaged download is refused and leaves nothing behind", (t) => {
  const { root, run } = machine(t, { damaged: true });
  const refused = run();
  assert.equal(refused.status, 1);
  assert.match(refused.stderr, /the download is damaged/);
  assert.ok(!existsSync(root) || readdirSync(root).length === 0);
});
