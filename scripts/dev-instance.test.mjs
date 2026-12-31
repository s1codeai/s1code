import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { PORT_BASE, PORT_SPAN, claimPort, claims, instancePaths, preferredSlot } from "./lib/dev-instance.mjs";

function scratch(t) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "s1devtest.")));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const ports = join(dir, "registry");
  const tree = (name) => {
    const path = join(dir, name);
    mkdirSync(path);
    return path;
  };
  return { dir, ports, tree };
}

test("a worktree keeps the port it claimed first", (t) => {
  const { ports, tree } = scratch(t);
  const a = tree("a");
  const port = claimPort(ports, a);
  assert.equal(port, PORT_BASE + preferredSlot(a));
  assert.equal(claimPort(ports, a), port);
  assert.deepEqual(claims(ports), [{ port, root: a }]);
});

test("colliding worktrees get distinct ports", (t) => {
  const { ports, tree } = scratch(t);
  const a = tree("a");
  const b = tree("b");
  const taken = PORT_BASE + preferredSlot(b);
  mkdirSync(ports, { recursive: true });
  writeFileSync(join(ports, `${taken}.json`), JSON.stringify({ root: a }));
  const port = claimPort(ports, b);
  assert.notEqual(port, taken);
  assert.ok(port >= PORT_BASE && port < PORT_BASE + PORT_SPAN);
  assert.equal(claimPort(ports, a), taken);
});

test("a claim held by a removed worktree is reclaimed", (t) => {
  const { dir, ports, tree } = scratch(t);
  const b = tree("b");
  const slot = PORT_BASE + preferredSlot(b);
  mkdirSync(ports, { recursive: true });
  writeFileSync(join(ports, `${slot}.json`), JSON.stringify({ root: join(dir, "gone") }));
  assert.equal(claimPort(ports, b), slot);
});

test("instance paths stay short and private to the worktree", (t) => {
  const { tree } = scratch(t);
  const a = tree("a");
  const paths = instancePaths(a, { S1_DEV_REGISTRY: "/r" });
  assert.equal(paths.home, join(a, ".s1dev/home"));
  assert.match(paths.id, /^[0-9a-f]{12}$/);
  assert.ok(paths.socket.length < 60, paths.socket);
  assert.equal(paths.ports, "/r/ports");
});
