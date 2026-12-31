import { computed, resource, signal, type Resource, type ResourceInfo } from "nsh";

type Snapshot<T> = { value: T; fresh: boolean };
type Selected<T> = { key: string; identity: string; saved: Snapshot<T> | null | undefined };
type Settled<T> = { identity: string; value: T };

export function snapshotResource<T>(
  source: () => string | null,
  peek: (key: string) => Snapshot<T> | null | undefined,
  load: (key: string) => Promise<T>,
  { scope, inTurn = false }: { scope?: () => string; inTurn?: boolean } = {},
) {
  let running: Resource<Settled<T>> | undefined;
  const selected = computed<Selected<T> | null>((held: Selected<T> | null | undefined) => {
    const key = source();
    if (key === null) return null;
    const identity = scope?.() ?? key;
    if (inTurn && held?.identity === identity && (held.key === key || running?.loading())) return held;
    return { key, identity, saved: peek(key) };
  });
  const result = resource(selected, ({ key, identity, saved }, info) => {
    if (saved?.fresh && !info.refetching) return { identity, value: saved.value };
    return load(key).then((value) => ({ identity, value }));
  });
  running = result;
  const current = () => {
    const active = selected();
    if (!active) return undefined;
    const settled = result();
    return settled?.identity === active.identity ? settled.value : active.saved?.value;
  };
  return Object.assign(current, { loading: result.loading, error: result.error, refetch: result.refetch });
}

export function progressiveResource<T>(
  source: () => string | null,
  load: (key: string, info: ResourceInfo, show: (value: T) => void) => Promise<T>,
): Resource<T> {
  const partial = signal<{ key: string; value: T } | null>(null);
  const result = resource(source, (key, info) => {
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
