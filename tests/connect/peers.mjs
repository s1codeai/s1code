import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { keepOwnPorts } from "../../scripts/lib/own-ports.mjs";
import { fakeRelay } from "./relay.mjs";

const binary =
  process.env.S1_CONNECT_TEST_BINARY ??
  fileURLToPath(new URL("../../target/debug/s1-daemon", import.meta.url));
const connector = fileURLToPath(new URL("./cloudflared.mjs", import.meta.url));
export async function peer(t, relay, browser = false, { signIn = true } = {}) {
  const home = await mkdtemp("/tmp/s1-connect-");
  await keepOwnPorts(home);
  const env = {
    ...process.env,
    S1_HOME: home,
    S1_SOCKET: home + "/d.sock",
    S1_CLOUDFLARED: connector,
    S1_FAKE_AGENT: "1",
    S1CODE_RELAY_URL: relay.issuer,
    S1CODE_CLERK_URL: relay.issuer,
    S1CODE_CLERK_CLIENT_ID: "s1-cli",
    S1_REMOTE_BIND: "127.0.0.1:0",
    S1_LOG: "info",
  };
  const args = ["--socket", env.S1_SOCKET];
  let proc;
  let exited;
  const start = async () => {
    proc = spawn(binary, [...args, "serve"], { env, stdio: ["ignore", "ignore", "pipe"] });
    exited = once(proc, "exit");
    const lines = createInterface({ input: proc.stderr });
    const said = [];
    let listening = false;
    for await (const line of lines) {
      said.push(line);
      if (line.includes("remote origin listening")) {
        listening = true;
        break;
      }
    }
    assert.ok(listening, "the daemon ended while it started:\n" + said.slice(-5).join("\n"));
  };
  const stop = async () => {
    if (proc) {
      proc.kill();
      await exited;
      proc = undefined;
    }
  };
  t.after(async () => {
    await stop();
    await rm(home, { recursive: true, force: true });
  });
  await start();
  const run = async (...command) =>
    (await promisify(execFile)(binary, [...args, ...command], { env })).stdout;
  const cmd = (...command) => run("connect", ...command);
  if (signIn) {
    const login = spawn(
      binary,
      [...args, "connect", "login", ...(browser ? ["--browser", "--callback-port", "0"] : [])],
      { env, stdio: ["ignore", "pipe", "pipe"] },
    );
    t.after(() => login.kill());
    const done = once(login, "exit");
    for await (const line of createInterface({ input: login.stdout })) {
      if (line.startsWith("Authorization URL: ")) {
        const url = new URL(line.slice("Authorization URL: ".length));
        const wrong = new URL(url.searchParams.get("redirect_uri"));
        wrong.searchParams.set("state", "wrong");
        wrong.searchParams.set("code", "wrong");
        assert.equal((await fetch(wrong)).status, 400);
        const callback = await fetch(url);
        assert.equal(callback.status, 200);
        assert.match(await callback.text(), /close this tab/i);
      }
      if (line.startsWith("User code: ")) relay.approveLogin(line.slice("User code: ".length));
    }
    assert.equal((await done)[0], 0);
  }
  return {
    home,
    socket: env.S1_SOCKET,
    cmd,
    run,
    useRelay: (next) => {
      env.S1CODE_RELAY_URL = next.issuer;
      env.S1CODE_CLERK_URL = next.issuer;
    },
    stop,
    restart: async () => {
      await stop();
      await start();
    },
  };
}

if (import.meta.main) {
  const cleanups = [];
  const t = { after: (fn) => cleanups.push(fn) };
  try {
    const relay = await fakeRelay();
    t.after(() => relay.close());
    const [host, viewer] = await Promise.all([peer(t, relay), peer(t, relay)]);
    const linked = JSON.parse(await host.cmd("link"));
    await relay.untilReady(linked.environment_id);
    await viewer.cmd("join", linked.environment_id);
    const output = await host.run("pair");
    const link = output
      .split("\n")
      .find((line) => line.startsWith("Pairing URL: "))
      .slice("Pairing URL: ".length);
    const test = spawn(process.argv[2], process.argv.slice(3), {
      stdio: "inherit",
      env: {
        ...process.env,
        S1CODE_RELAY_URL: relay.issuer,
        S1_CONNECT_ROUTE_FIXTURE: JSON.stringify({ viewer: viewer.home, connect: linked.endpoint, link }),
      },
    });
    assert.equal((await once(test, "exit"))[0], 0);
  } finally {
    for (const cleanup of cleanups.reverse()) await cleanup();
  }
}
