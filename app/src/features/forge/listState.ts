import { signal } from "nsh";
import type { ForgeEntryView, ForgeListOptions, RunActionView } from "../../store/types";

type RowState = Pick<ForgeEntryView, "pullRequestState" | "draft" | "issueState">;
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

function override(url: string, value: Partial<RowState>) {
  rowOverrides.update((current) => new Map(current).set(forgeRowIdentity(url), { ...value, until: Date.now() + 60_000 }));
}

export function setRowOverride(url: string, action: RunActionView["action"]) {
  const value = optimistic[action];
  if (value) override(url, value);
}

export const setIssueOverride = (url: string, issueState: NonNullable<ForgeEntryView["issueState"]>) => override(url, { issueState });

export function overlayRow(row: ForgeEntryView, now: number) {
  const patch = rowOverrides().get(forgeRowIdentity(row.url));
  if (!patch || patch.until <= now) return row;
  const next = {
    ...row, pullRequestState: patch.pullRequestState ?? row.pullRequestState, draft: patch.draft ?? row.draft,
    issueState: patch.issueState ?? row.issueState,
  };
  return { ...next, attention: rowOpen(next) && !next.draft ? next.attention : null };
}

export const rowOpen = (row: RowState) => row.pullRequestState ? row.pullRequestState === "open" : row.issueState?.category === "open";

export function matchesState(row: RowState, { state, draft }: Pick<ForgeListOptions, "state" | "draft">) {
  const current = row.pullRequestState ?? row.issueState?.category;
  return (state === "all" || state === current) && (typeof draft !== "boolean" || draft === row.draft);
}

export const overrideSettled = (row: RowState, patch: Partial<RowState>) =>
  (!patch.pullRequestState || row.pullRequestState === patch.pullRequestState)
  && (patch.draft === undefined || row.draft === patch.draft)
  && (!patch.issueState || row.issueState?.name === patch.issueState.name);

export function dropRowOverride(key: string) {
  rowOverrides.update((current) => {
    const next = new Map(current);
    next.delete(key);
    return next;
  });
}
