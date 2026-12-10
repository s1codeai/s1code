import { signal } from "nsh";
import { latest, task, watch } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { currentThread } from "../../store/selection";
import type { ThreadView, GitSummaryView } from "../../store/types";
import { gitSummary, refreshGitStatus, vcsInit } from "../../store/workbench";
import { isOnline, isScratchThread, rootOf, threadKey } from "../../store/session";
import { windowFocused } from "../../lib/windowFocus";

const summaries = signal<Map<string, GitSummaryView>>(new Map());
const revisions = signal(0);
const infoRevisions = signal(0);
const summaryTurn = latest();

export const summaryOf = (thread: ThreadView | undefined) => (thread ? summaries().get(threadKey(thread)) : undefined);
export const gitRevision = () => revisions();
export const gitInfoRevision = () => infoRevisions();

export type GitInitTarget = { envId: string; cwd: string; thread?: ThreadView };

export function threadGitInitTarget(thread: ThreadView): GitInitTarget | undefined {
  const cwd = rootOf(thread);
  if (!cwd || !isOnline(thread.envId) || isScratchThread(thread) || thread.worktreeRemoved || thread.worktreeSetup) return undefined;
  return { envId: thread.envId, cwd, thread };
}

export const initializeGit = task((target: GitInitTarget) => reportAsync(
  vcsInit(target.envId, target.cwd).then((result) => {
    if (result.ok) {
      if (target.thread) refreshGitState(target.thread);
      else infoRevisions.update((revision) => revision + 1);
    }
    return result;
  }),
));

export function refreshGit(thread: ThreadView | undefined = currentThread()) {
  if (!thread) return;
  const fresh = summaryTurn();
  const key = threadKey(thread);
  gitSummary(thread)
    .then((view) => {
      if (!fresh() && summaries().has(key)) return;
      summaries.update((current) => new Map(current).set(key, view));
      revisions.update((value) => value + 1);
    })
    .catch(() => {});
}

export function refreshGitState(thread: ThreadView | undefined = currentThread()) {
  if (!thread) return;
  void refreshGitStatus(thread);
  infoRevisions.update((value) => value + 1);
  refreshGit(thread);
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
  let away = false;
  watch(windowFocused, (focused) => {
    if (focused && away) refreshGitState();
    away = !focused;
  });
}
