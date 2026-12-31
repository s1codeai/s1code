import { computed, resource, signal, type Resource, type ResourceInfo } from "nsh";

type Snapshot<T> = { value: T; fresh: boolean };
type Selected<T> = { key: string; identity: string; connection: number; saved: Snapshot<T> | null | undefined };
type Settled<T> = { identity: string; value: T };
type SnapshotOptions = { scope?: () => string; inTurn?: boolean; online?: () => boolean };

class ReadError extends Error {
  readonly identity: string;
  readonly reason: unknown;

  constructor(identity: string, reason: unknown) {
    super("Read failed");
    this.identity = identity;
    this.reason = reason;
  }
}

const always = () => true;

export const nothingSaved = () => null;

function connections(online: () => boolean) {
  let made = 0;
  return computed<number>((before: number | undefined) => online() ? before || ++made : 0);
}

export function snapshotResource<T>(
  source: () => string | null,
  peek: (key: string) => Snapshot<T> | null | undefined,
  load: (key: string) => Promise<T>,
  { scope, inTurn = false, online = always }: SnapshotOptions = {},
) {
  let running: Resource<Settled<T>> | undefined;
  const connection = connections(online);
  const selected = computed<Selected<T> | null>((held: Selected<T> | null | undefined) => {
    const key = source();
    if (key === null) return null;
    const identity = scope?.() ?? key;
    const now = connection();
    if (held?.identity === identity) {
      if (now === 0 && held.key === key) return held;
      if (inTurn && now === held.connection && (held.key === key || running?.loading())) return held;
    }
    return { key, identity, connection: now, saved: peek(key) };
  });
  const result = resource(() => connection() > 0 ? selected() : null, ({ key, identity, saved }, info) => {
    if (saved?.fresh && !info.refetching) return { identity, value: saved.value };
    return load(key).then((value) => ({ identity, value }), (reason: unknown) => { throw new ReadError(identity, reason); });
  });
  running = result;
  const current = () => {
    const active = selected();
    if (!active) return undefined;
    const settled = result();
    return settled?.identity === active.identity ? settled.value : active.saved?.value;
  };
  const error = () => {
    const failure = connection() > 0 ? result.error() : undefined;
    return failure instanceof ReadError && failure.identity === selected()?.identity ? failure.reason : undefined;
  };
  return Object.assign(current, { loading: result.loading, error, refetch: result.refetch });
}

export function progressiveResource<T>(
  source: () => string | null,
  load: (key: string, info: ResourceInfo, show: (value: T) => void) => Promise<T>,
  online: () => boolean = always,
): Resource<T> {
  const partial = signal<{ key: string; value: T } | null>(null);
  const result = resource(() => online() ? source() : null, (key, info) => {
    partial.set(null);
    return load(key, info, (value) => {
      if (!info.signal.aborted) partial.set({ key, value });
    });
  });
  const current = () => {
    const pending = result.loading() && partial();
    return pending && pending.key === source() ? pending.value : result();
  };
  return Object.assign(current, {
    loading: result.loading, state: result.state, error: result.error, refetch: result.refetch, mutate: result.mutate,
  });
}
