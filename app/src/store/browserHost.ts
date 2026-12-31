import { lifecycle, network, wakeCount } from "nsh";
import { withinBudget } from "../lib/collections";
import { watch } from "../lib/reactive";
import { Client } from "s1-native";
import type { BrowserOperation, BrowserRequest } from "s1-native";

interface Request<T> {
  readonly result: T;
  readonly error: unknown;
  onsuccess: (() => void) | null;
  onerror: (() => void) | null;
}

interface Table {
  get<T>(key: string): Request<T | undefined>;
  getAll<T>(): Request<T[]>;
  getAllKeys(): Request<string[]>;
  put(value: unknown, key: string): void;
  delete(key: string): void;
}

interface Database {
  createObjectStore(name: string): void;
  transaction(stores: string | string[], mode?: "readwrite"): Transaction;
  close(): void;
}

interface Transaction {
  objectStore(name: string): Table;
  oncomplete: (() => void) | null;
  onabort: (() => void) | null;
  onerror: (() => void) | null;
  readonly error: unknown;
}

declare const indexedDB: {
  open(name: string, version: number): Request<Database> & { onupgradeneeded: (() => void) | null };
};

interface CatalogChannel {
  postMessage(value: string): void;
  onmessage: ((event: {data: string}) => void) | null;
}
declare const BroadcastChannel: new (name: string) => CatalogChannel;
let publishChange: ((key: string) => void) | undefined;

function result<T>(request: Request<T>): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

function completed(tx: Transaction): Promise<void> {
  return new Promise((resolve, reject) => {
    tx.oncomplete = resolve;
    tx.onerror = () => reject(tx.error);
    tx.onabort = () => reject(tx.error);
  });
}

async function database() {
  const request = indexedDB.open("s1code:remote", 1);
  request.onupgradeneeded = () => {
    for (const name of ["keys", "environments", "migrations"]) request.result.createObjectStore(name);
  };
  return result(request);
}

async function listDatabase() {
  const request = indexedDB.open("s1code:lists", 1);
  request.onupgradeneeded = () => request.result.createObjectStore("environments");
  return result(request);
}

const PAGE_BUDGET = 32 * 1024 * 1024;

interface SavedPage { key: string; size: number }

async function pageDatabase() {
  const request = indexedDB.open("s1code:pages", 1);
  request.onupgradeneeded = () => {
    for (const name of ["pages", "saved"]) request.result.createObjectStore(name);
  };
  return result(request);
}

async function readPage(key: string) {
  const db = await pageDatabase();
  try {
    return await result(db.transaction("pages").objectStore("pages").get<string>(key)) ?? "";
  } finally { db.close(); }
}

async function changePages(change: (saved: SavedPage[]) => SavedPage[], written?: { key: string; text: string }) {
  const db = await pageDatabase();
  try {
    const tx = db.transaction(["pages", "saved"], "readwrite");
    const done = completed(tx);
    const [pages, order] = [tx.objectStore("pages"), tx.objectStore("saved")];
    const before = await result(order.get<SavedPage[]>("order")) ?? [];
    const after = change(before);
    const kept = new Set(after.map((page) => page.key));
    for (const page of before) if (!kept.has(page.key)) pages.delete(page.key);
    if (written) pages.put(written.text, written.key);
    order.put(after, "order");
    await done;
  } finally { db.close(); }
}

const writePage = (key: string, text: string) => changePages((saved) => {
  const others = saved.filter((page) => page.key !== key);
  return text ? withinBudget([{ key, size: text.length }, ...others], (page) => page.size, PAGE_BUDGET) : others;
}, text ? { key, text } : undefined);

function forgetPages(prefix: string, kept: string[]) {
  const stays = new Set(kept.map((page) => prefix + page));
  return changePages((saved) => saved.filter((page) => !page.key.startsWith(prefix) || stays.has(page.key)));
}

function generateKey() {
  return crypto.subtle.generateKey({name: "ECDSA", namedCurve: "P-256"}, false, ["sign", "verify"]);
}

async function signingKey(db: Database) {
  type Key = Awaited<ReturnType<typeof generateKey>>;
  const existing = await result(db.transaction("keys").objectStore("keys").get<Key>("direct"));
  if (existing) return existing;
  const generated = await generateKey();
  const write = db.transaction("keys", "readwrite");
  const done = completed(write);
  const keys = write.objectStore("keys");
  const winner = await result(keys.get<Key>("direct"));
  if (!winner) keys.put(generated, "direct");
  await done;
  return winner ?? generated;
}

interface CatalogCleanup { expected: Record<string, number>; changes: Record<string, {revision: number} | null> }
interface CatalogRecord { value: string; revision: number }
interface RenewalTurn { owner: string; until: number }

const RENEWAL_KEY = "connect-renewal";
const RENEWAL_LEASE_MS = 40_000;

async function primitive(request: BrowserRequest): Promise<string> {
  switch (request.operation) {
    case "readPage": return readPage(request.key);
    case "writePage": return writePage(request.key, request.value).then(() => "true");
    case "forgetPages": return forgetPages(request.key, JSON.parse(request.value) as string[]).then(() => "true");
    default: return remotePrimitive({ ...request, operation: request.operation });
  }
}

type RemoteRequest = BrowserRequest & { operation: Exclude<BrowserOperation, "readPage" | "writePage" | "forgetPages"> };

async function remotePrimitive(request: RemoteRequest): Promise<string> {
  const db = await database();
  try {
    switch (request.operation) {
      case "readAccount": {
        const stored = await result(db.transaction("keys").objectStore("keys").get<string>("connect-account"));
        return JSON.stringify(stored ?? null);
      }
      case "replaceAccount": {
        const [previous, next, cleanup] = JSON.parse(request.value) as [string | null, string | null, CatalogCleanup | null];
        const tx = db.transaction(["keys", "environments"], "readwrite");
        const done = completed(tx);
        const keys = tx.objectStore("keys");
        const current = await result(keys.get<string>("connect-account"));
        if ((current ?? null) !== previous) { await done; return "null"; }
        if (cleanup) {
          const rows = tx.objectStore("environments");
          const [ids, records] = await Promise.all([result(rows.getAllKeys()), result(rows.getAll<CatalogRecord>())]);
          if (ids.length !== Object.keys(cleanup.expected).length || ids.some((id, i) => records[i]?.revision !== cleanup.expected[id])) {
            await done;
            return "false";
          }
          for (const [id, row] of Object.entries(cleanup.changes)) {
            if (row) rows.put({value: JSON.stringify(row), revision: row.revision}, id);
            else rows.delete(id);
          }
        }
        if (next === null) keys.delete("connect-account");
        else keys.put(next, "connect-account");
        await done;
        publishChange?.("connect-account");
        return "true";
      }
      case "takeRenewal": {
        const tx = db.transaction("keys", "readwrite");
        const done = completed(tx);
        const keys = tx.objectStore("keys");
        const held = await result(keys.get<RenewalTurn>(RENEWAL_KEY));
        const free = !held || held.until <= Date.now();
        if (free) keys.put({ owner: request.key, until: Date.now() + RENEWAL_LEASE_MS } satisfies RenewalTurn, RENEWAL_KEY);
        await done;
        return JSON.stringify(free);
      }
      case "leaveRenewal": {
        const tx = db.transaction("keys", "readwrite");
        const done = completed(tx);
        const keys = tx.objectStore("keys");
        const held = await result(keys.get<RenewalTurn>(RENEWAL_KEY));
        if (held?.owner === request.key) keys.delete(RENEWAL_KEY);
        await done;
        return "true";
      }
      case "readEnvironment": {
        const lists = await listDatabase();
        try {
          return JSON.stringify(await result(lists.transaction("environments").objectStore("environments").get<string>(request.key)) ?? null);
        } finally { lists.close(); }
      }
      case "writeEnvironment": {
        const text = JSON.parse(request.value) as string | null;
        const lists = await listDatabase();
        try {
          const tx = lists.transaction("environments", "readwrite");
          const done = completed(tx);
          if (text === null) tx.objectStore("environments").delete(request.key);
          else tx.objectStore("environments").put(text, request.key);
          await done;
          return "true";
        } finally { lists.close(); }
      }
      case "proofMaterial": {
        const pair = await signingKey(db);
        const {crv, kty, x, y} = await crypto.subtle.exportKey("jwk", pair.publicKey);
        return JSON.stringify([{crv, kty, x, y}, crypto.randomUUID()]);
      }
      case "sign": {
        const pair = await signingKey(db);
        const bytes = await crypto.subtle.sign({name: "ECDSA", hash: "SHA-256"}, pair.privateKey, new TextEncoder().encode(request.value));
        return JSON.stringify(Array.from(new Uint8Array(bytes)));
      }
      case "readCatalog": {
        const rows = await result(db.transaction("environments").objectStore("environments").getAll<CatalogRecord>());
        return JSON.stringify(rows.map(row => JSON.stringify({...JSON.parse(row.value), revision: row.revision})));
      }
      case "writeCatalog": {
        const [next, generation] = JSON.parse(request.value) as [{revision: number} | null, string | null];
        const tx = db.transaction(["keys", "environments"], "readwrite");
        const done = completed(tx);
        const table = tx.objectStore("environments");
        if (generation !== null) {
          const raw = await result(tx.objectStore("keys").get<string>("connect-account"));
          if (!raw || JSON.parse(raw).generation !== generation) {
            await done;
            return "null";
          }
        }
        const current = await result(table.get<CatalogRecord>(request.key));
        const matches = (current?.revision ?? null) === (request.expected ?? null);
        if (matches && next) table.put({value: JSON.stringify(next), revision: next.revision}, request.key);
        if (matches && !next) table.delete(request.key);
        await done;
        if (matches) publishChange?.(request.key);
        return JSON.stringify(matches);
      }
      case "migrateCatalog": {
        const tx = db.transaction(["environments","migrations"], "readwrite");
        const done = completed(tx);
        const migrations = tx.objectStore("migrations");
        if (!await result(migrations.get<boolean>(request.key))) {
          const table = tx.objectStore("environments");
          if (!await result(table.get<CatalogRecord>(request.key))) {
            const row = JSON.parse(request.value) as { revision?: number };
            table.put({value: request.value, revision: row.revision ?? 0}, request.key);
          }
          migrations.put(true, request.key);
        }
        await done;
        return "true";
      }
    }
  } finally { db.close(); }
}

function pageName() {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

export function installBrowserHost() {
  if (!publishChange && typeof BroadcastChannel === "function") {
    const changes = new BroadcastChannel("s1code:remote-catalog");
    publishChange = changes.postMessage.bind(changes);
    changes.onmessage = (event) => {
      if (event.data === "connect-account") Client.wakeConnections(network().online, true);
      void Client.refreshEnvironments();
    };
  }
  Client.installBrowserHost(pageName(), request => {
    void primitive(request).then(
      value => Client.browserHostResult(request.id, value),
      () => Client.browserHostResult(request.id, undefined),
    );
  });
}

interface Reachability {
  readonly online: boolean;
  readonly link: string;
  readonly visible: boolean;
  readonly active: boolean;
  readonly wakes: number;
}

let reachability: Reachability | undefined;

watch((): Reachability => ({
  online: network().online,
  link: network().kind,
  visible: lifecycle() !== "background",
  active: lifecycle() === "active",
  wakes: wakeCount(),
}), next => {
  const before = reachability;
  reachability = next;
  if (!before || next.wakes !== before.wakes) return Client.wakeConnections(next.online, before !== undefined);
  if ((next.visible && !before.visible) || (next.online && next.link !== before.link)) return Client.wakeConnections(next.online, false);
  Client.setNetworkAvailable(next.online);
  if (next.active && !before.active) Client.refreshConnectDiscovery();
});
