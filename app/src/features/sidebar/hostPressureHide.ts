import { json, persisted } from "../../lib/persisted";
import type { HostPressureKind, HostPressureView } from "../../store/types";

export type HideChoice = "untilClear" | "hour" | "tomorrow";

export type Dismissal = { envId: string; kind: HostPressureKind; since: number | null; until: number | null };

export type Strained = { envId: string; pressure: HostPressureView; kinds: HostPressureKind[] };

const HOUR = 60 * 60 * 1000;

const knownKinds: Record<HostPressureKind, true> = { memory: true, disk: true, cpu: true, io: true };

const isKind = (value: unknown): value is HostPressureKind => typeof value === "string" && Object.hasOwn(knownKinds, value);

const stamp = (value: unknown): value is number | null => value === null || typeof value === "number";

function readDismissals(data: unknown): Dismissal[] | undefined {
  if (!Array.isArray(data)) return undefined;
  const valid = data.every((item: unknown) => {
    if (typeof item !== "object" || item === null) return false;
    const { envId, kind, since, until } = item as Record<string, unknown>;
    return typeof envId === "string" && isKind(kind) && stamp(since) && stamp(until);
  });
  return valid ? (data as Dismissal[]) : undefined;
}

export const dismissals = persisted<Dismissal[]>("host-pressure-dismissals", [], json(readDismissals));

export function shownKinds(hidden: Dismissal[], envId: string, pressure: HostPressureView, now: number): HostPressureKind[] {
  return pressure.warnings
    .filter((warning) => !hidden.some((dismissal) =>
      dismissal.envId === envId
      && dismissal.kind === warning.kind
      && (dismissal.until === null ? dismissal.since === (warning.since ?? null) : now < dismissal.until)))
    .map((warning) => warning.kind);
}

function tomorrowMorning(now: number): number {
  const date = new Date(now);
  date.setDate(date.getDate() + 1);
  date.setHours(9, 0, 0, 0);
  return date.getTime();
}

export function hide(hidden: Dismissal[], shown: Strained[], choice: HideChoice, now: number): Dismissal[] {
  const added = shown.flatMap((entry) => entry.kinds.map((kind): Dismissal => {
    const since = entry.pressure.warnings.find((warning) => warning.kind === kind)?.since ?? null;
    const until: Record<HideChoice, number | null> = {
      untilClear: since === null ? now + HOUR : null,
      hour: now + HOUR,
      tomorrow: tomorrowMorning(now),
    };
    return { envId: entry.envId, kind, since, until: until[choice] };
  }));
  const replaced = (dismissal: Dismissal) => added.some((next) => next.envId === dismissal.envId && next.kind === dismissal.kind);
  return [
    ...hidden.filter((dismissal) => !replaced(dismissal) && (dismissal.until === null || now < dismissal.until)),
    ...added,
  ];
}

const groups: Record<HostPressureKind, "memory" | "disk" | "overload"> = { memory: "memory", disk: "disk", cpu: "overload", io: "overload" };

export const titleGroup = (kind: HostPressureKind) => groups[kind];

export function titleGroups(kinds: HostPressureKind[]): HostPressureKind[] {
  return kinds.filter((kind, index) => kinds.findIndex((other) => titleGroup(other) === titleGroup(kind)) === index);
}
