import { signal } from "nsh";
import type { Connection } from "./types";

export const RECONNECT_GRACE_MS = 2_000;

export const recovering: Record<Connection, boolean> = {
  available: false,
  connecting: true,
  reconnecting: true,
  blocked: false,
  offline: false,
  online: false,
};

export function recoveryTracker(after: (ms: number, run: () => void) => () => void) {
  const overdue = signal<Record<string, true>>({});
  const met = signal<Record<string, true>>({});
  const graces = new Map<string, () => void>();
  return {
    track(envId: string, connection: Connection | undefined): void {
      if (connection === "online" && !met()[envId]) met.set({ ...met(), [envId]: true });
      if (connection !== undefined && recovering[connection]) {
        if (graces.has(envId) || overdue()[envId]) return;
        graces.set(envId, after(RECONNECT_GRACE_MS, () => {
          graces.delete(envId);
          overdue.set({ ...overdue(), [envId]: true });
        }));
        return;
      }
      graces.get(envId)?.();
      graces.delete(envId);
      if (overdue()[envId]) overdue.set(Object.fromEntries(Object.entries(overdue()).filter(([key]) => key !== envId)));
    },
    unanswered: (envId: string, connection: Connection | undefined, failed: boolean) =>
      connection !== undefined && recovering[connection] && !failed && !met()[envId],
    interrupted(envId: string, connection: Connection | undefined): boolean {
      if (connection === "online") return false;
      return connection === undefined || !recovering[connection] || overdue()[envId] === true;
    },
  };
}
