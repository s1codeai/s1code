import { signal, Storage, untracked, type Signal } from "nsh";
import { logProblem } from "./problems";

export type Codec<T> = { parse(raw: string): T | undefined; format(value: T): string };

export type Persisted<T> = Signal<T> & { reset(): void };

export const flag: Codec<boolean> = {
  parse(raw) {
    if (raw === "0") return false;
    if (raw === "1") return true;
    return undefined;
  },
  format: (value) => (value ? "1" : "0"),
};

export function number(fit: (value: number) => number): Codec<number> {
  return {
    parse: (raw) => (Number.isFinite(Number(raw)) ? fit(Number(raw)) : undefined),
    format: String,
  };
}

export function json<T>(read: (data: unknown) => T | undefined, invalid?: T): Codec<T> {
  return {
    parse(raw) {
      try {
        return read(JSON.parse(raw));
      } catch {
        return invalid;
      }
    },
    format: (value) => JSON.stringify(value),
  };
}

export const strings: Codec<string[]> = json((data) =>
  Array.isArray(data) && data.every((item) => typeof item === "string") ? data : undefined);

export const loadStored = (key: string): Promise<string | null> => Storage.getItem(key);
export const readStored = (key: string): Promise<string | null> => loadStored(key).catch((error: unknown) => {
  logProblem("Could not read storage key", key, error);
  return null;
});
export const writeStored = (key: string, value: string): Promise<void> => Storage.setItem(key, value);

export function writeStoredInBackground(key: string, value: string) {
  writeStored(key, value).catch((error: unknown) => logProblem("Could not write storage key", key, error));
}

export function latestWrite(failed: (error: unknown) => void) {
  let next: (() => Promise<void>) | undefined;
  let running: Promise<void> | undefined;
  const flush = async () => {
    try {
      while (next) {
        const write = next;
        next = undefined;
        try {
          await write();
        } catch (error) {
          failed(error);
        }
      }
    } finally {
      running = undefined;
    }
  };
  return (write: () => Promise<void>) => {
    next = write;
    running ??= Promise.resolve().then(flush);
    return running;
  };
}

const restorers: { key: string; restore(raw: string | null): void }[] = [];

export function persisted<T>(key: string, initial: T, codec: Codec<T>): Persisted<T> {
  const state = signal(initial);
  let changed = false;
  const save = latestWrite((error) => logProblem("Could not save storage key", key, error));
  const write = (value: T) => {
    changed = true;
    state.set(value);
    void save(() => writeStored(key, codec.format(value)));
  };
  restorers.push({
    key,
    restore(raw) {
      if (changed || raw === null) return;
      const saved = codec.parse(raw);
      if (saved !== undefined) state.set(saved);
      else logProblem("Invalid value for storage key", key);
    },
  });
  return Object.assign(() => state(), {
    set: write,
    update: (change: (value: T) => T) => write(change(untracked(state))),
    reset() {
      changed = true;
      state.set(initial);
      void save(() => Storage.removeItem(key));
    },
  });
}

export async function restorePersisted(): Promise<void> {
  await Promise.all(restorers.map(async ({ key, restore }) => {
    try {
      restore(await loadStored(key));
    } catch (error) {
      logProblem("Could not restore storage key", key, error);
    }
  }));
}

type Change<T> = (before: T) => T;

export function preferenceWrites<T>(initial: T, show: (value: T) => void, save: (value: T) => Promise<void>) {
  let saved = initial;
  let writes = Promise.resolve();
  const changes: Change<T>[] = [];
  const publish = () => show(changes.reduce((value, change) => change(value), saved));
  const receive = (value: T) => {
    saved = value;
    publish();
  };
  const update = (change: Change<T>) => {
    changes.push(change);
    publish();
    const pending = writes.then(async () => {
      try {
        const before = saved;
        const next = change(before);
        await save(next);
        if (saved === before) saved = next;
      } finally {
        changes.shift();
        publish();
      }
    });
    writes = pending.catch(() => undefined);
    return pending;
  };
  return { receive, update };
}

export class PreferenceError extends Error {}

export function devicePreference<T>(
  key: string,
  initial: T,
  codec: Codec<T>,
  options?: { separate?: boolean; apply?: (value: T) => void },
) {
  const current = signal(initial);
  const writer = preferenceWrites(initial, (value) => {
    current.set(value);
    options?.apply?.(value);
  }, (value) => writeStored(key, codec.format(value)));
  let ready = false;
  const receive = (raw: string | null) => {
    const value = raw == null ? initial : codec.parse(raw);
    ready = value !== undefined;
    if (value === undefined) throw new PreferenceError("Invalid device preference: " + key);
    writer.receive(value);
  };
  const restore = async () => receive(await loadStored(key));
  const refresh = (raw: string | null) => {
    try {
      receive(raw);
    } catch (error) {
      logProblem("Could not restore device preference", key, error);
    }
  };
  if (!options?.separate) restorers.push({ key, restore: refresh });
  Storage.on("change", (change) => {
    if (change.key == null || change.key === key) refresh(change.value ?? null);
  });
  const update = async (change: Change<T>) => {
    try {
      if (!ready) await restore();
      await writer.update(change);
    } catch (cause) {
      throw new PreferenceError("Could not save device preference: " + key, { cause });
    }
  };
  return Object.assign(() => current(), {
    restore,
    update,
    set: (value: T) => update(() => value),
  });
}
