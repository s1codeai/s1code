import { groupBy } from "../../lib/collections";
import type { EnvironmentView, RouteNetwork, RouteView } from "../../store/types";

export type WayKind = "connect" | RouteNetwork;
export type Way = { key: string; kind: WayKind; routes: RouteView[] };

const listedAlone: ReadonlySet<WayKind> = new Set(["ssh", "public"]);

const kindOf = (route: RouteView): WayKind => route.connect ? "connect" : route.network;
const keyOf = (route: RouteView): string => listedAlone.has(kindOf(route)) ? route.id : kindOf(route);

export const works = (route: RouteView) => !route.signInRefused && !route.lastOutcome?.cause;

export function waysOf(routes: RouteView[]): Way[] {
  return [...groupBy(routes, keyOf)].flatMap(([key, group]) => group[0] ? [{ key, kind: kindOf(group[0]), routes: group }] : []);
}

export const isStopped = (way: Way) => way.routes.length > 0 && way.routes.every((route) => route.stopped);

export const leadOf = (way: Way): RouteView | undefined => way.routes.find((route) => route.inUse) ?? way.routes.find(works) ?? way.routes[0];

export const switching = (way: Way) => !way.routes.some((route) => route.inUse) && way.routes.some((route) => route.switching);

export function withComing(ways: Way[], routes: RouteView[], coming: { kind: WayKind; place: number }[]): Way[] {
  const known = new Map(routes.map((route, index) => [route.id, index]));
  const placed = ways.map((way) => ({ way, place: Math.min(...way.routes.map((route) => known.get(route.id) ?? routes.length)) }));
  const added = coming.map(({ kind, place }) => ({ way: { key: kind, kind, routes: [] }, place: place - 0.5 }));
  return [...placed, ...added].sort((a, b) => a.place - b.place).map(({ way }) => way);
}

export const isOnly = (env: EnvironmentView, way: Way) => way.routes.length > 0 && env.routes.every((route) => way.routes.some((own) => own.id === route.id));

export const removable = (env: EnvironmentView, way: Way) => way.routes.length > 0 && !isOnly(env, way) && !way.routes.some((route) => route.learned);

export function routeOrder(routes: RouteView[], keys: readonly string[]): string[] {
  const groups = groupBy(routes, keyOf);
  const chosen = keys.flatMap((key) => groups.get(key) ?? []);
  return [...chosen, ...routes.filter((route) => !chosen.includes(route))].map((route) => route.id);
}
