import { execFile, execFileSync, spawn } from "node:child_process";
import { promisify } from "node:util";
import { once } from "node:events";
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

type Push = { event?: { type?: string } };

async function connect(origin: string, pushed: (push: Push) => void = () => {}) {
  const ticket = await fetch(`${origin}/s1-dev/ticket`, { headers: { "X-S1-Dev": "1" } });
  expect(ticket.status).toBe(200);
  const url = `${origin.replace("http:", "ws:")}/s1-dev/socket?ticket=${await ticket.text()}`;
  const socket = new WebSocket(url, { headers: { Origin: origin } } as unknown as string[]);
  const waiting = new Map<string, (reply: Reply<unknown>) => void>();
  socket.addEventListener("message", (event) => {
    const message = JSON.parse(String(event.data)) as Reply<unknown> & Push & { id?: string };
    if (message.id) waiting.get(message.id)?.(message);
    else pushed(message);
  });
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, { once: true });
    socket.addEventListener("error", reject, { once: true });
  });
  const request = <T>(op: string, params: object) =>
    new Promise<Reply<T>>((resolve) => {
      waiting.set(op, resolve as (reply: Reply<unknown>) => void);
      socket.send(JSON.stringify({ id: op, op, params }));
    });
  const hello = await request("hello", { version: { major: 1, minor: 0 }, client_name: "web-spec", client_version: "0" });
  expect(hello.ok).toBe(true);
  return { request, close: () => socket.close() };
}

export async function call<T = Record<string, unknown>>(origin: string, op: string, params: object = {}): Promise<Reply<T>> {
  const daemon = await connect(origin);
  const reply = await daemon.request<T>(op, params);
  daemon.close();
  return reply;
}

export async function firstTurnEnded(origin: string, thread_id: string) {
  let ended = () => {};
  const event = new Promise<void>((resolve) => { ended = resolve; });
  const daemon = await connect(origin, ({ event }) => { if (event?.type === "turn_ended") ended(); });
  const open = await daemon.request<{ turns: { ended_at?: number | null }[] }>("thread.subscribe", { thread_id });
  if (!open.result?.turns.some((turn) => turn.ended_at)) await event;
  daemon.close();
}

export { observePeer } from "../connect/session.mjs";
