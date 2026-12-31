import { UrlScheme } from "nsh";
import { Client } from "s1-native";
import type { AssetView } from "./types";

interface Port {
  onmessage: ((message: { data: string }) => void) | null;
  postMessage(message: unknown, transfer?: unknown[]): void;
  close(): void;
}

type AssetRequest = { type: string; token: string; path: string; head: boolean; range?: string; ifRange?: string };
type WorkerMessage = { data: AssetRequest; ports: Port[] };
interface Workers {
  ready: Promise<{ active: Port }>;
  register(url: string, options: { scope: string }): Promise<unknown>;
  addEventListener(event: "message", listener: (message: WorkerMessage) => void): void;
}

declare const parent: { navigator: { serviceWorker: Workers } };
declare const MessageChannel: new () => { port1: Port; port2: Port };

const grants = new Map<string, { envId: string; base: string; expiresAt: number }>();
const allowed = new Set(["content-length", "content-range", "accept-ranges", "etag", "last-modified", "content-disposition", "content-type", "content-security-policy"]);
let client: Promise<string> | undefined;
let opened: string | undefined;

async function read(id: number) {
  const bytes = await Client.webAssetRead(id);
  if (!bytes) throw new Error("Asset stream closed");
  return bytes;
}

async function respond(request: AssetRequest, port: Port) {
  const grant = grants.get(request.token);
  if (!grant || grant.expiresAt <= Date.now()) return port.postMessage(null);
  const url = new URL(request.path, grant.base);
  if (!url.href.startsWith(grant.base)) return port.postMessage(null);
  const id = await Client.webAssetOpen({
    envId: grant.envId, url: url.href, head: request.head, range: request.range, ifRange: request.ifRange,
  });
  if (id === null) return port.postMessage(null);
  const close = () => Client.webAssetClose(id);
  try {
    let data = await read(id);
    const boundary = () => data.findIndex((byte, i) => byte === 13 && data[i + 1] === 10 && data[i + 2] === 13 && data[i + 3] === 10);
    while (boundary() < 0) {
      if (!data.length || data.length >= 16_384) throw new Error("Invalid asset response");
      const more = await read(id);
      if (!more.length) throw new Error("Incomplete asset response");
      data = Buffer.concat([data, more]);
    }
    const end = boundary();
    const [line, ...fields] = new TextDecoder().decode(data.subarray(0, end)).split("\r\n");
    const status = Number(line?.split(" ")[1]);
    if (![200, 206, 404, 416].includes(status)) throw new Error("Unexpected asset status");
    const headers: Record<string, string> = {};
    for (const field of fields) {
      const at = field.indexOf(":");
      const key = field.slice(0, at).toLowerCase();
      if (at > 0 && allowed.has(key)) headers[key] = field.slice(at + 1).trim();
    }
    if (request.head) {
      close();
      return port.postMessage({ status, headers, body: null });
    }
    const initial = data.subarray(end + 4);
    const body = new ReadableStream<Uint8Array>({
      start(controller) { if (initial.length) controller.enqueue(initial); },
      async pull(controller) {
        const bytes = await read(id);
        if (bytes.length) controller.enqueue(bytes);
        else controller.close();
      },
      cancel: close,
    });
    port.postMessage({ status, headers, body }, [body]);
  } catch (error) {
    close();
    throw error;
  }
}

async function register() {
  const workers = parent.navigator.serviceWorker;
  await workers.register("/s1-dev/asset-worker.js", { scope: "/" });
  const worker = (await workers.ready).active;
  workers.addEventListener("message", ({ data, ports }) => {
    const port = ports[0];
    if (!port || data?.type !== "s1-asset") return;
    void respond(data, port).catch(() => port.postMessage(null)).finally(() => port.close());
  });
  return new Promise<string>((resolve) => {
    const channel = new MessageChannel();
    channel.port1.onmessage = event => {
      channel.port1.close();
      resolve(event.data);
    };
    worker.postMessage("s1-asset-client", [channel.port2]);
  });
}

function grant(envId: string, asset: AssetView, host: string, owner: string): AssetView {
  const base = new URL(".", asset.url).href;
  const now = Date.now();
  let token: string | undefined;
  for (const [key, held] of grants) {
    if (held.expiresAt <= now) grants.delete(key);
    else if (held.base === base && held.envId === envId) token = key;
  }
  token ??= crypto.randomUUID();
  grants.set(token, { envId, base, expiresAt: asset.expiresAt });
  const path = `/s1-dev/assets/${owner}/${token}/${asset.url.slice(base.length)}`;
  return { ...asset, url: new URL(path, host).href };
}

export function openedWebAsset(envId: string, asset: AssetView): AssetView | null {
  const host = UrlScheme.url();
  return host && opened ? grant(envId, asset, host, opened) : null;
}

export async function webAsset(envId: string, asset: AssetView): Promise<AssetView> {
  const host = UrlScheme.url();
  if (!host) throw new Error("Missing Web host");
  client ??= register().catch((error) => { client = undefined; throw error; });
  opened = await client;
  return grant(envId, asset, host, opened);
}
