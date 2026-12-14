import { signal } from "nsh";
import type { ForgeEntryView, RunActionView } from "../../store/types";

type RowState = Pick<ForgeEntryView, "pullRequestState" | "draft">;
type Override = Partial<RowState> & { until: number };
const optimistic: Partial<Record<RunActionView["action"], Partial<RowState>>> = {
  merge: { pullRequestState: "merged" },
  close: { pullRequestState: "closed" },
  reopen: { pullRequestState: "open" },
  ready: { draft: false },
  draft: { draft: true },
};
export const rowOverrides = signal(new Map<string, Override>());
export const forgeRowIdentity = (url: string) => url.toLowerCase();

export function setRowOverride(url: string, action: RunActionView["action"]) {
  const value = optimistic[action];
  if (value) rowOverrides.update((current) => new Map(current).set(forgeRowIdentity(url), { ...value, until: Date.now() + 60_000 }));
}

export function overlayRow(row: ForgeEntryView, now: number) {
  const patch = rowOverrides().get(forgeRowIdentity(row.url));
  if (!patch || patch.until <= now) return row;
  return { ...row, pullRequestState: patch.pullRequestState ?? row.pullRequestState, draft: patch.draft ?? row.draft };
}

export function dropRowOverride(key: string) {
  rowOverrides.update((current) => {
    const next = new Map(current);
    next.delete(key);
    return next;
  });
}
