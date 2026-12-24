import { execFile, execFileSync, spawn } from "node:child_process";
import { promisify } from "node:util";
import { once } from "node:events";
import { connect } from "node:net";
import { framedSession } from "../connect/session.mjs";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { expect } from "@playwright/test";

export type Peer = {
  socket: string;
  command: (...args: string[]) => string;
  run: (...args: string[]) => Promise<string>;
  invitation: (...scopes: string[]) => URL;
  stop: () => Promise<void>;
};

export async function startPeer(extra: Record<string, string> = {}, supervised = false): Promise<Peer> {
  const home = mkdtempSync("/tmp/s1-paired-");
  const socket = join(home, "d.sock");
  const binary = resolve("../../target/debug/s1-daemon");
  const env = { ...process.env, S1_HOME: home, S1_SOCKET: socket, S1_FAKE_AGENT: "1", S1_LOG: "info", S1_REMOTE_BIND: "127.0.0.1:0", ...extra };
  writeFileSync(join(home, "settings.json"), JSON.stringify({
    add_project_base_directory: join(home, "projects"),
  }));
  mkdirSync(join(home, "web"));
  writeFileSync(join(home, "web/index.html"), "<!doctype html><title>s1code fixture</title>");
  const peer = spawn(binary, ["--socket", socket, "serve", ...(supervised ? ["--supervised"] : [])], { env, stdio: ["ignore", "pipe", "pipe"] });
  const exited = once(peer, "exit");
  const stop = async () => {
    peer.kill("SIGTERM");
    await exited;
    rmSync(home, { recursive: true, force: true });
  };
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
  } catch (error) {
    await stop();
    throw error;
  }
  const command = (...args: string[]) => execFileSync(binary, ["--socket", socket, ...args], { env, encoding: "utf8" });
  const run = async (...args: string[]) => (await promisify(execFile)(binary, ["--socket", socket, ...args], { env, encoding: "utf8" })).stdout;
  const invitation = (...scopes: string[]) => {
    const line = command("pair", ...scopes.flatMap((scope) => ["--scope", scope])).split("\n").find((entry) => entry.startsWith("Pairing URL: "));
    expect(line).toBeDefined();
    return new URL(line!.slice("Pairing URL: ".length));
  };
  return { socket, command, run, invitation, stop };
}

export type Reply<T = Record<string, unknown>> = { ok: boolean; result?: T; error?: { code: string } };

export async function call<T = Record<string, unknown>>(origin: string, op: string, params: object = {}): Promise<Reply<T>> {
  const ticket = await fetch(`${origin}/s1-dev/ticket`, { headers: { "X-S1-Dev": "1" } });
  expect(ticket.status).toBe(200);
  const url = `${origin.replace("http:", "ws:")}/s1-dev/socket?ticket=${await ticket.text()}`;
  const socket = new WebSocket(url, { headers: { Origin: origin } } as unknown as string[]);
  const replies = new Map<string, Reply<T>>();
  const waiting = new Map<string, (reply: Reply<T>) => void>();
  socket.addEventListener("message", (event) => {
    const message = JSON.parse(String(event.data)) as Reply<T> & { id?: string };
    if (!message.id) return;
    replies.set(message.id, message);
    waiting.get(message.id)?.(message);
  });
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, { once: true });
    socket.addEventListener("error", reject, { once: true });
  });
  const request = (id: string, name: string, body: object) =>
    new Promise<Reply<T>>((resolve) => {
      waiting.set(id, resolve);
      socket.send(JSON.stringify({ id, op: name, params: body }));
      const early = replies.get(id);
      if (early) resolve(early);
    });
  const hello = await request("hello", "hello", { version: { major: 1, minor: 0 }, client_name: "web-spec", client_version: "0" });
  expect(hello.ok).toBe(true);
  const reply = await request("call", op, params);
  socket.close();
  return reply;
}

export async function observePeer(peer: Peer) {
  const socket = connect(peer.socket);
  try {
    await once(socket, "connect");
    const rpc = framedSession((data: Buffer) => socket.write(data));
    socket.on("data", rpc.receive);
    await rpc.call("hello", { version: { major: 1, minor: 0 }, client_name: "Settings test", client_version: "0" });
    return { ...rpc, close: () => socket.destroy() };
  } catch (error) {
    socket.destroy();
    throw error;
  }
}
