import { computed, resource, signal } from "nsh";
import { watch } from "../../../lib/reactive";
import { windowFocused } from "../../../lib/windowFocus";
import { peerLinks } from "../../../store/environments";
import { hasPermission, LOCAL } from "../../../store/session";
import type { EnvironmentView, PeerAccess, PeerLinkView, PeerListView, PeerStatus } from "../../../store/types";

export type PeerDirection = { source: string; target: string; link: PeerLinkView };
export type PeerLine = { id: string; first: PeerDirection; reverse?: PeerDirection };
export type PeerGraph = { lines: PeerLine[]; unsaved: PeerDirection[] };

export const peerWidth: Record<PeerAccess, number> = {
  readOnly: 1.25, approvalRequired: 1.75, autoAcceptEdits: 2.25, auto: 2.75, fullAccess: 3.5,
};

export const peerDash: Record<PeerStatus, number[]> = {
  reachable: [], unreachable: [5, 4], expired: [1, 5],
};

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
  const connected = computed(() => machines().filter((env) => env.connection === "online" && hasPermission(env.envId, "accessRead"))
    .map((env) => env.envId).join("\n"));
  const data = resource(() => ({ hosts: connected(), revision: revision(), shown: shown() }), async ({ hosts }) => {
    const ids = hosts.split("\n").filter(Boolean);
    const result = new Map<string, PeerListView>();
    await forMachines(ids, async (id) => { result.set(id, await peerLinks(id)); });
    return new Map(ids.flatMap((id) => {
      const list = result.get(id);
      return list ? [[id, list] as const] : [];
    }));
  });
  watch(windowFocused, (focused) => { if (focused && data() && !data.loading()) shown.update((n) => n + 1); });
  const read = (id: string) => connected().split("\n").includes(id) ? data()?.get(id) : undefined;
  const graph = computed(() => {
    const saved = new Set(machines().map((item) => item.envId));
    const lists = new Map<string, PeerListView>();
    for (const id of saved) {
      const list = read(id);
      if (list) lists.set(id, list);
    }
    return linesFor(saved, lists);
  });
  return { read, graph, loading: data.loading };
}

export type PeerLists = ReturnType<typeof usePeerLists>;
