import { signal } from "nsh";
import { latest, watch } from "../../lib/reactive";
import { currentThread } from "../../store/selection";
import type { ThreadView, GitSummaryView } from "../../store/types";
import { gitSummary } from "../../store/workbench";
import { threadKey } from "../../store/session";

const summaries = signal<Map<string, GitSummaryView>>(new Map());
const revisions = signal(0);
const summaryTurn = latest();

export const summaryOf = (thread: ThreadView | undefined) => (thread ? summaries().get(threadKey(thread)) : undefined);
export const gitRevision = () => revisions();

export function refreshGit(thread: ThreadView | undefined = currentThread()) {
  if (!thread) return;
  const fresh = summaryTurn();
  const key = threadKey(thread);
  gitSummary(thread.threadId, thread.envId)
    .then((view) => {
      if (!fresh() && summaries().has(key)) return;
      summaries.update((current) => new Map(current).set(key, view));
      revisions.update((value) => value + 1);
    })
    .catch(() => {});
}

export function trackGit() {
  let last: { key: string; busy: boolean } | null = null;
  watch(currentThread, (thread) => {
    if (!thread) {
      last = null;
      return;
    }
    const key = threadKey(thread);
    if (!last || last.key !== key || (last.busy && !thread.busy)) refreshGit(thread);
    last = { key, busy: thread.busy };
  });
}
