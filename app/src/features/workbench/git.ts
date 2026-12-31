import { signal } from "nsh";
import { latest, shareInFlight, task, watch } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { currentThread } from "../../store/selection";
import type { ThreadView, GitSummaryView } from "../../store/types";
import { gitSummary, refreshGitStatus, vcsInit } from "../../store/workbench";
import { canWriteSourceControl, isOnline, isScratchThread, rootOf, threadKey } from "../../store/session";
import { windowFocused } from "../../lib/windowFocus";
import { logProblem } from "../../lib/problems";

const summaries = signal<Map<string, { checkout: string; view: GitSummaryView }>>(new Map());
const revisions = signal(0);
const infoRevisions = signal(0);
const summaryTurn = latest();

function checkoutState(thread: ThreadView) {
  const status = thread.gitStatus;
  return [thread.envId, availableCheckout(thread), status?.headSha, status?.branch,
    status?.dirtyFiles, status?.workingTree, status?.branchChanges];
}

const readSummary = shareInFlight(
  (thread: ThreadView) => JSON.stringify([...checkoutState(thread), thread.busy]),
  (thread) => gitSummary(thread),
);

export function availableCheckout(thread: ThreadView | undefined) {
  if (!thread || isScratchThread(thread) || thread.worktreeRemoved || thread.worktreeSetup || thread.worktreeRecovery) return undefined;
  return rootOf(thread);
}

const checkoutKey = (thread: ThreadView) => JSON.stringify([threadKey(thread), availableCheckout(thread)]);

function summaryKey(thread: ThreadView) {
  return JSON.stringify([threadKey(thread), ...checkoutState(thread)]);
}

export function summaryOf(thread: ThreadView | undefined) {
  if (!thread) return undefined;
  const current = summaries().get(threadKey(thread));
  return current?.checkout === checkoutKey(thread) ? current.view : undefined;
}
export const gitRevision = () => revisions();
export const gitInfoRevision = () => infoRevisions();

export type GitInitTarget = { envId: string; cwd: string; thread?: ThreadView };

export function threadGitInitTarget(thread: ThreadView): GitInitTarget | undefined {
  const cwd = availableCheckout(thread);
  if (!cwd || !canWriteSourceControl(thread)) return undefined;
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

export async function refreshGit(thread: ThreadView | undefined = currentThread()) {
  const active = currentThread();
  if (!thread || !active || threadKey(active) !== threadKey(thread) || rootOf(thread) !== rootOf(active)) return;
  if (!isOnline(active.envId) || !availableCheckout(active)) return;
  const fresh = summaryTurn();
  const checkout = checkoutKey(active);
  await readSummary(active)
    .then((view) => {
      if (!fresh()) return;
      summaries.update((current) => new Map(current).set(threadKey(thread), { checkout, view }));
      revisions.update((value) => value + 1);
    })
    .catch((error: unknown) => logProblem("Failed to refresh Git summary", threadKey(thread), error));
}

export async function refreshGitState(thread: ThreadView | undefined = currentThread()) {
  if (!thread) return;
  infoRevisions.update((value) => value + 1);
  await Promise.all([refreshGitStatus(thread), refreshGit(thread)]);
}

export function trackGit() {
  let last: { key: string; busy: boolean } | null = null;
  watch(() => {
    const thread = currentThread();
    return thread && isOnline(thread.envId) ? { thread, key: summaryKey(thread) } : null;
  }, (next) => {
    if (!next) {
      summaryTurn();
      last = null;
      return;
    }
    const { thread, key } = next;
    if (!last || last.key !== key || (last.busy && !thread.busy)) refreshGit(thread);
    last = { key, busy: thread.busy };
  });
  let away = false;
  watch(windowFocused, (focused) => {
    if (focused && away) refreshGitState();
    away = !focused;
  });
}
