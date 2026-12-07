import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtempSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";

test("a restored remote environment synchronizes and disconnects when its owner revokes the device", async ({ page }) => {
  const home = mkdtempSync("/tmp/s1-paired-");
  const socket = join(home, "d.sock");
  const binary = resolve("../../target/debug/s1-daemon");
  const env = { ...process.env, S1_HOME: home, S1_SOCKET: socket, S1_FAKE_AGENT: "1", S1_LOG: "info", S1_REMOTE_BIND: "127.0.0.1:0" };
  const peer = spawn(binary, ["--socket", socket, "serve"], { env, stdio: ["ignore", "pipe", "pipe"] });
  const exited = once(peer, "exit");
  const command = (...args: string[]) => execFileSync(binary, ["--socket", socket, ...args], { env, encoding: "utf8" });

  try {
    await new Promise<void>((ready, fail) => {
      let startup = "";
      const receive = (chunk: Buffer) => {
        startup = (startup + chunk.toString()).slice(-4096);
        if (startup.includes("remote origin listening")) ready();
      };
      peer.stdout.on("data", receive);
      peer.stderr.on("data", receive);
      peer.once("error", fail);
      peer.once("exit", () => fail(new Error("Fixture daemon stopped before listening")));
    });
    const line = command("pair").split("\n").find(line => line.startsWith("Pairing URL: "));
    expect(line).toBeDefined();
    const invitation = new URL(line!.slice("Pairing URL: ".length));

    const local = page.waitForEvent("websocket", socket => new URL(socket.url()).pathname === "/s1-dev/socket");
    await page.goto("/");
    await local;
    await page.evaluate(async raw => {
      const link = new URL(raw);
      const origin = link.origin;
      const descriptor = await fetch(origin + "/.well-known/s1/environment");
      if (!descriptor.ok) throw new Error("Could not load the environment descriptor");
      const { environmentId: id, label } = await descriptor.json();
      const exchange = await fetch(origin + "/oauth/token", {
        method: "POST",
        body: new URLSearchParams({
          grant_type: "urn:ietf:params:oauth:grant-type:token-exchange",
          subject_token: new URLSearchParams(link.hash.slice(1)).get("token")!,
          subject_token_type: "urn:s1:params:oauth:token-type:environment-bootstrap",
          requested_token_type: "urn:ietf:params:oauth:token-type:access_token",
          client_label: "Browser fixture",
        }),
      });
      if (!exchange.ok) throw new Error("Could not exchange the pairing code");
      const { access_token: token } = await exchange.json();
      function loopback(origin: string) {
        const id = origin;
        return { id, origin, network: "loopback", learned: false };
      }
      const entry = { id, label, paired_origin: origin, routes: [loopback(origin)], token };
      localStorage.setItem("nsh:dev.s1code.app:remote-environment/" + id, JSON.stringify(entry));
    }, invitation.href);

    const synchronized = page.waitForEvent("websocket", ws => new URL(ws.url()).host === invitation.host)
      .then(async ws => {
        await ws.waitForEvent("framereceived", frame => frame.payload.toString().includes('"projects"'));
        return ws;
      });
    await page.reload();
    const remote = await synchronized;
    const device = command("devices", "list").split("\n").find(line => line.includes("Browser fixture"));
    expect(device).toContain("\tpaired\t");
    const closed = remote.waitForEvent("close");
    command("devices", "revoke", device!.split("\t")[0]);
    await closed;
  } finally {
    peer.kill("SIGTERM");
    await exited;
    rmSync(home, { recursive: true, force: true });
  }
});
