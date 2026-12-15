import { signal, Storage, untracked, type Signal } from "nsh";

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
  console.error("Could not read storage key", key, error);
  return null;
});
export const writeStored = (key: string, value: string): Promise<void> => Storage.setItem(key, value);

export function writeStoredInBackground(key: string, value: string) {
  writeStored(key, value).catch((error: unknown) => console.error("Could not write storage key", key, error));
}

const restorers: { key: string; restore(raw: string): void }[] = [];

export function persisted<T>(key: string, initial: T, codec: Codec<T>): Persisted<T> {
  const state = signal(initial);
  let changed = false;
  const write = (value: T) => {
    changed = true;
    state.set(value);
    writeStoredInBackground(key, codec.format(value));
  };
  restorers.push({
    key,
    restore(raw) {
      if (changed) return;
      const saved = codec.parse(raw);
      if (saved !== undefined) state.set(saved);
      else console.error("Invalid value for storage key", key);
    },
  });
  return Object.assign(() => state(), {
    set: write,
    update: (change: (value: T) => T) => write(change(untracked(state))),
    reset() {
      changed = true;
      state.set(initial);
      Storage.removeItem(key).catch((error: unknown) => console.error("Could not remove storage key", key, error));
    },
  });
}

export async function restorePersisted(): Promise<void> {
  const saved = await Promise.all(restorers.map(({ key }) => readStored(key)));
  restorers.forEach(({ restore }, index) => {
    const raw = saved[index];
    if (raw != null) restore(raw);
  });
}
