import { lifecycle, network, wakeCount } from "nsh";
import { watch } from "../lib/reactive";
import { Client } from "s1-native";
import type { BrowserRequest } from "s1-native";

interface Request<T> {
  readonly result: T;
  readonly error: unknown;
  onsuccess: (() => void) | null;
  onerror: (() => void) | null;
}

interface Table {
  get<T>(key: string): Request<T | undefined>;
  getAll<T>(): Request<T[]>;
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

interface CatalogRecord { value: string; revision: number }

async function primitive(request: BrowserRequest): Promise<string> {
  const db = await database();
  try {
    switch (request.operation) {
      case "readAccount": {
        const stored = await result(db.transaction("keys").objectStore("keys").get<string>("connect-account"));
        return JSON.stringify(stored ?? null);
      }
      case "replaceAccount": {
        const [previous, next] = JSON.parse(request.value) as [string | null, string | null];
        const tx = db.transaction("keys", "readwrite");
        const done = completed(tx);
        const keys = tx.objectStore("keys");
        const current = await result(keys.get<string>("connect-account"));
        const matches = (current ?? null) === previous;
        if (matches && next !== null) keys.put(next, "connect-account");
        if (matches && next === null) keys.delete("connect-account");
        await done;
        if (matches) publishChange?.("connect-account");
        return JSON.stringify(matches);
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
        return JSON.stringify(rows.map(row => row.value));
      }
      case "writeCatalog": {
        const tx = db.transaction("environments", "readwrite");
        const done = completed(tx);
        const table = tx.objectStore("environments");
        const current = await result(table.get<CatalogRecord>(request.key));
        const matches = (current?.revision ?? null) === (request.expected ?? null);
        if (matches) table.put({value: request.value, revision: (current?.revision ?? 0) + 1}, request.key);
        await done;
        if (matches) publishChange?.(request.key);
        return JSON.stringify(matches);
      }
      case "removeRow": {
        const tx = db.transaction("environments", "readwrite");
        const done = completed(tx);
        tx.objectStore("environments").delete(request.key);
        await done;
        publishChange?.(request.key);
        return "true";
      }
      case "migrateCatalog": {
        const tx = db.transaction(["environments","migrations"], "readwrite");
        const done = completed(tx);
        const migrations = tx.objectStore("migrations");
        if (!await result(migrations.get<boolean>(request.key))) {
          const table = tx.objectStore("environments");
          if (!await result(table.get<CatalogRecord>(request.key))) table.put({value: request.value, revision: 0}, request.key);
          migrations.put(true, request.key);
        }
        await done;
        return "true";
      }
    }
  } finally { db.close(); }
}

export function installBrowserHost() {
  if (!publishChange && typeof BroadcastChannel === "function") {
    const changes = new BroadcastChannel("s1code:remote-catalog");
    publishChange = changes.postMessage.bind(changes);
    changes.onmessage = (event) => {
      if (event.data === "connect-account") Client.wakeConnections(network().online);
      else void Client.refreshEnvironments();
    };
  }
  Client.installBrowserHost(request => {
    void primitive(request).then(
      value => Client.browserHostResult(request.id, value),
      () => Client.browserHostResult(request.id, undefined),
    );
  });
}

watch(() => ({ network: network(), lifecycle: lifecycle(), wake: wakeCount() }), state => {
  if (state.lifecycle === "active") Client.wakeConnections(state.network.online);
  else Client.setNetworkAvailable(state.network.online);
});
