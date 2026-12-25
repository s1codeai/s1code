import { computed, resource, signal } from "nsh";
import { toggled } from "../../../lib/collections";
import { watch } from "../../../lib/reactive";
import { pending } from "../../../lib/timers";
import { windowFocused } from "../../../lib/windowFocus";
import { peerLinks, unlinkPeer } from "../../../store/environments";
import { hasPermission, LOCAL } from "../../../store/session";
import type { EnvironmentView, PeerAccess, PeerLinkView, PeerListView, PeerProblem, PeerStatus } from "../../../store/types";

export type PeerDirection = { source: string; target: string; link: PeerLinkView };
export type PeerLine = { id: string; first: PeerDirection; reverse?: PeerDirection };
export type PeerGraph = { lines: PeerLine[]; unsaved: PeerDirection[] };

export const peerWidth: Record<PeerAccess, number> = {
  readOnly: 1.25, approvalRequired: 1.75, autoAcceptEdits: 2.25, auto: 2.75, fullAccess: 3.5,
};

export const peerDash: Record<PeerStatus, number[]> = {
  reachable: [], unreachable: [5, 4], expired: [1, 5],
};

type Health =
  | { kind: "expired" }
  | { kind: "unreachable"; detail: PeerProblem | null }
  | { kind: "failing"; detail: PeerProblem }
  | { kind: "reachable"; days: number | null };

export function peerHealth(link: PeerLinkView, now: number): Health {
  if (link.status === "expired" || link.expiresAt <= now) return { kind: "expired" };
  if (link.status === "unreachable") return { kind: "unreachable", detail: link.lastError ?? null };
  if (link.lastError) return { kind: "failing", detail: link.lastError };
  const days = Math.ceil((link.expiresAt - now) / 86_400_000);
  return { kind: "reachable", days: days <= 5 ? days : null };
}

function priority(link: PeerLinkView, now: number) {
  const health = peerHealth(link, now);
  switch (health.kind) {
    case "expired": return 0;
    case "failing": return 1;
    case "unreachable": return 2;
    case "reachable": return health.days === null ? 4 : 3;
  }
}

export const peerKey = (link: PeerLinkView) => link.local ? LOCAL : link.envId;

export function linesFor(saved: ReadonlySet<string>, outgoing: ReadonlyMap<string, PeerListView>): PeerGraph {
  const lines = new Map<string, PeerLine>();
  const missing = new Map<string, PeerDirection>();
  for (const [source, list] of outgoing) {
    if (!saved.has(source) || list.error) continue;
    for (const link of list.links) {
      const target = peerKey(link);
      if (source === target) continue;
      const direction = { source, target, link };
      const id = [source, target].sort().join(":");
      const pair = lines.get(id);
      if (pair) pair.reverse = direction;
      else lines.set(id, { id, first: direction });
      const current = missing.get(target);
      if (!saved.has(target) && (!current || (link.canPair && !current.link.canPair))) missing.set(target, direction);
    }
  }
  return { lines: [...lines.values()], unsaved: [...missing.values()] };
}

export async function forMachines<T>(items: T[], run: (item: T) => Promise<void>) {
  const queue = [...items];
  const worker = async () => {
    for (let item = queue.shift(); item !== undefined; item = queue.shift()) await run(item);
  };
  await Promise.all(Array.from({ length: Math.min(4, queue.length) }, worker));
}

export function usePeerLists(machines: () => EnvironmentView[], revision: () => number) {
  const shown = signal(0);
  const pendingRemovals = signal(new Set<string>());
  const now = signal(Date.now());
  const tick = pending();
  const recovery = pending();
  watch(windowFocused, (focused) => {
    if (!focused) return;
    now.set(Date.now());
    tick.every(60_000, () => now.set(Date.now()));
    return tick.cancel;
  });
  const warning = (link: PeerLinkView) => priority(link, now()) < 4;
  const connected = computed(() => machines().filter((env) => env.connection === "online" && hasPermission(env.envId, "accessRead"))
    .map((env) => env.envId).join("\n"));
  const data = resource(() => ({ hosts: connected(), revision: revision(), shown: shown() }), async ({ hosts }) => {
    const ids = hosts.split("\n").filter(Boolean);
    const result = new Map<string, PeerListView>();
    await forMachines(ids, async (id) => { result.set(id, await peerLinks(id)); });
    const lists = new Map(ids.flatMap((id) => {
      const list = result.get(id);
      return list ? [[id, list] as const] : [];
    }));
    return { lists, checkedAt: Date.now() };
  });
  const refresh = () => {
    if (!data.loading()) shown.update((n) => n + 1);
  };
  const inspect = () => {
    const checked = data()?.checkedAt;
    if (checked !== undefined && Date.now() - checked >= 10_000) refresh();
  };
  watch(windowFocused, (focused) => { if (focused && data()) refresh(); });
  const read = (id: string) => connected().split("\n").includes(id) ? data()?.lists.get(id) : undefined;
  const removing = (source: string, link: PeerLinkView) => pendingRemovals().has(source + ":" + link.envId);
  const remove = async (source: string, link: PeerLinkView) => {
    const key = source + ":" + link.envId;
    if (removing(source, link)) return;
    const current = read(source)?.links.find((other) => other.envId === link.envId);
    if (!hasPermission(source, "accessWrite") || !current || current.grantId !== link.grantId || current.linkedAt !== link.linkedAt || current.access !== link.access) {
      return { changed: true } as const;
    }
    pendingRemovals.update((all) => toggled(all, key, true));
    try {
      return await unlinkPeer(source, link.envId, link.grantId);
    } finally {
      pendingRemovals.update((all) => toggled(all, key, false));
    }
  };
  const graph = computed(() => {
    const saved = new Set(machines().map((item) => item.envId));
    const lists = new Map<string, PeerListView>();
    for (const id of saved) {
      const list = read(id);
      if (list) lists.set(id, list);
    }
    return linesFor(saved, lists);
  });
  const lost = computed(() => windowFocused() && graph().lines.some((line) =>
    line.first.link.status === "unreachable" || line.reverse?.link.status === "unreachable"));
  watch(lost, (unreachable) => {
    if (unreachable) recovery.after(10_000, refresh);
    return recovery.cancel;
  });
  const ordered = (links: PeerLinkView[]) => [...links].sort((a, b) => priority(a, now()) - priority(b, now()));
  return { read, graph, removing, remove, loading: data.loading, now, warning, ordered, refresh, inspect };
}

export type PeerLists = ReturnType<typeof usePeerLists>;

export function canLinkFrom(directory: PeerLists, id: string | null) {
  if (!id || !hasPermission(id, "accessWrite")) return false;
  const list = directory.read(id);
  return !!list?.supported && !list.error;
}
