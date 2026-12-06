import { effect, signal, untracked } from "nsh";
import { currentThread } from "../../store/selection";
import type { ThreadView, GitSummaryView } from "../../store/types";
import { gitSummary } from "../../store/workbench";

const summaries = signal<Map<string, GitSummaryView>>(new Map());
const revisions = signal(0);
let serial = 0;

const keyOf = (thread: ThreadView) => `${thread.envId}/${thread.threadId}`;

export const summaryOf = (thread: ThreadView | undefined) => (thread ? summaries().get(keyOf(thread)) : undefined);
export const gitRevision = () => revisions();

export function refreshGit(thread: ThreadView | undefined = currentThread()) {
  if (!thread) return;
  const token = ++serial;
  const key = keyOf(thread);
  gitSummary(thread.threadId, thread.envId)
    .then((view) => {
      if (token !== serial && summaries().has(key)) return;
      summaries.update((current) => new Map(current).set(key, view));
      revisions.update((value) => value + 1);
    })
    .catch(() => {});
}

export function trackGit() {
  let last: { key: string; busy: boolean } | null = null;
  effect(() => {
    const thread = currentThread();
    if (!thread) {
      last = null;
      return;
    }
    const key = keyOf(thread);
    const busy = thread.busy;
    untracked(() => {
      if (!last || last.key !== key || (last.busy && !busy)) refreshGit(thread);
      last = { key, busy };
    });
  });
}
