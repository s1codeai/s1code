import { computed, resource } from "nsh";

type Snapshot<T> = { value: T; fresh: boolean };

export function snapshotResource<T>(
  source: () => string | null,
  peek: (key: string) => Snapshot<T> | null | undefined,
  load: (key: string) => Promise<T>,
  scope?: () => string,
) {
  const selected = computed(() => {
    const key = source();
    return key === null ? null : { key, identity: scope?.() ?? key, saved: peek(key) };
  });
  const result = resource(selected, ({ key, identity, saved }, info) => {
    if (saved?.fresh && !info.refetching) return { identity, value: saved.value };
    return load(key).then((value) => ({ identity, value }));
  });
  const current = () => {
    const active = selected();
    if (!active) return undefined;
    const settled = result();
    return settled?.identity === active.identity ? settled.value : active.saved?.value;
  };
  return Object.assign(current, { loading: result.loading, error: result.error, refetch: result.refetch });
}
