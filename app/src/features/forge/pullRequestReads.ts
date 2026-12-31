import { computed, lifecycle, signal, untracked } from "nsh";
import { inputAge } from "../../lib/input";
import { watch } from "../../lib/reactive";
import { snapshotResource } from "../../lib/snapshot";
import { pending } from "../../lib/timers";
import { windowFocused } from "../../lib/windowFocus";
import { recentPullRequest } from "../../store/forge";
import type { PullRequestPanelLoad, PullRequestPanelView } from "../../store/types";
import { idleAfter, quietDelay } from "./liveRefresh";

class PanelError extends Error {
  readonly failure: PullRequestPanelLoad;
  constructor(failure: PullRequestPanelLoad) { super("Pull request unavailable"); this.failure = failure; }
}

export const hidesPanel = (failure: PullRequestPanelLoad) => failure.reason === "forbidden" || failure.reason === "unauthenticated"
  || failure.reason === "notFound" || failure.error === "insufficientScope" || failure.error === "notFound";

export function usePullRequestRead(source: () => string | null, online: () => boolean, load: (key: string) => Promise<PullRequestPanelLoad>, scope?: () => string) {
  const data = snapshotResource(source, recentPullRequest, async (key) => {
    const result = await load(key);
    if (!result.panel) throw new PanelError(result);
    return result;
  }, { scope, online });
  const failure = () => {
    const error = data.error();
    return error instanceof PanelError ? error.failure : undefined;
  };
  const retained = computed<{ identity: string; result: PullRequestPanelLoad; at: number } | undefined>((held) => {
    const result = data();
    const identity = scope?.() ?? source();
    if (result?.panel && identity) return held?.result === result && held.identity === identity ? held : { identity, result, at: Date.now() };
    return held?.identity === identity ? held : undefined;
  });
  const current = () => {
    const rejected = failure();
    const saved = retained();
    if (rejected && hidesPanel(rejected)) return undefined;
    return data() ?? saved?.result;
  };
  return Object.assign(current, { loading: data.loading, refetch: data.refetch, failure, error: data.error,
    staleSince: () => data.error() ? retained()?.at : undefined });
}

const minute = 60_000;

export function checkDelay(waited: number) {
  if (waited < minute) return 15_000;
  return waited < 5 * minute ? 30_000 : minute;
}

const settleChecks = [1_500, 4_000, 9_000, 15_000];
export const settleLimit = 15_000;
export const settleDelay = (elapsed: number) => (settleChecks.find((at) => at > elapsed) ?? settleLimit) - elapsed;

export function awaitsChecks(panel: PullRequestPanelView | undefined) {
  if (panel?.state !== "open") return false;
  return panel.checksState === "pending" || panel.checks.some((check) => check.status === "pending")
    || panel.focus === "incomplete" || (panel.focus === "verifyMerge" && panel.mergeability === "unknown");
}

export function readDelay(state: { waiting: boolean; focused: boolean; waited: number }) {
  if (!state.waiting) return quietDelay;
  return state.focused ? checkDelay(state.waited) : minute;
}

export function usePanelPolling(options: { enabled: () => boolean; waiting: () => boolean; loading: () => boolean; read: () => void }) {
  const timer = pending();
  let since = Date.now();
  let readAt = Date.now();
  const read = () => {
    readAt = Date.now();
    if (!untracked(options.loading)) options.read();
  };
  const schedule = () => timer.after(readDelay({ waiting: untracked(waiting), focused: untracked(windowFocused), waited: Date.now() - since }), () => {
    if (untracked(waiting) || inputAge() < idleAfter) read();
    schedule();
  });
  watch(options.loading, (loading) => { if (!loading) readAt = Date.now(); });
  const enabled = computed(options.enabled);
  const waiting = computed(() => enabled() && options.waiting());
  watch(waiting, () => { since = Date.now(); });
  const visible = computed(() => enabled() && lifecycle() !== "background");
  watch(computed(() => visible() && windowFocused()), (shown) => {
    if (shown && Date.now() - readAt >= (untracked(waiting) ? checkDelay(0) : minute)) read();
  });
  watch(computed(() => visible() && [waiting(), windowFocused()].join(" ")), (active) => {
    if (!active) return;
    schedule();
    return timer.cancel;
  });
}

export function useChangeSignal(panel: () => PullRequestPanelView | undefined, identity: () => string, changed: () => void) {
  const seen = signal<{ identity: string; mark: string } | undefined>(undefined);
  watch(computed(() => {
    const value = panel();
    return value ? JSON.stringify([value.headSha, value.updatedAt, value.commentCount, value.checksState, value.state]) : undefined;
  }), (mark) => {
    if (!mark) return;
    const before = seen();
    seen.set({ identity: identity(), mark });
    if (before && before.identity === identity() && before.mark !== mark) changed();
  });
}
