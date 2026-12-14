import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { noteInput } from "../../lib/input";
import { persisted } from "../../lib/persisted";
import { task, watch } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { addToComposer, repairPullRequest } from "./handoff";
import { openPullRequest } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { canManageLinks, canWriteSourceControl, environmentOf, isOnline } from "../../store/session";
import { markPullRequestReady, mergePullRequest, preferredMergeMethod, unlinkPullRequest, watchPullRequest } from "../../store/threads";
import type { ForgeTargetView, PullRequestActionOutcome, PullRequestMergeMethod, PullRequestPanelView, PullRequestView, StackPinView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { openForgePage } from "../shell/navigation";
import { prState, pullRequestIcon, pullRequestTone, showPullRequests } from "../thread/PullRequests";
import { PullRequestStack, stackPin, usePullRequestStack } from "../workbench/PullRequestStack";
import { pullRequestFocus, pullRequestKey, pullRequestReasons } from "../workbench/pullRequestStatus";
import { reviewConfirmation } from "./confirmation";
import type { PullRequestDetailSlots, PullRequestDetailState } from "./PullRequestDetail";

type Target = { thread: ThreadView; pr: PullRequestView };
type MergeTarget = { version: string; method: PullRequestMergeMethod; head: string; pin?: StackPinView };

export const mergeLabel: Record<PullRequestMergeMethod, () => string> = {
  merge: () => t("pr.mergeCommit"),
  squash: () => t("pr.squash"),
  rebase: () => t("pr.rebase"),
  fastForward: () => t("pr.fastForward"),
};
const methodsByPullRequest = signal(new Map<string, PullRequestMergeMethod>());
const lastSelectedMethod = persisted<PullRequestMergeMethod | null>("pull-request-merge-method", null, {
  parse: (value) => {
    if (value === "merge" || value === "squash" || value === "rebase" || value === "fastForward") return value;
    return undefined;
  },
  format: (value) => value ?? "",
});

const methodKey = (target: ForgeTargetView) =>
  JSON.stringify([target.envId, target.host.toLowerCase(), target.repository.toLowerCase(), target.number]);

export function reviewMergeMethod(target: ForgeTargetView, allowed: PullRequestMergeMethod[]) {
  const last = lastSelectedMethod() ?? allowed[0];
  return last ? preferredMergeMethod(target, allowed, methodsByPullRequest().get(methodKey(target)) ?? null, last) : null;
}

export function chooseReviewMergeMethod(target: ForgeTargetView, value: PullRequestMergeMethod) {
  methodsByPullRequest.update((previous) => {
    const next = new Map(previous);
    const id = methodKey(target);
    next.delete(id);
    next.set(id, value);
    return new Map([...next].slice(-100));
  });
  lastSelectedMethod.set(value);
}

type WriteState = Exclude<PullRequestActionOutcome, "completed"> | "busy";
const writes = signal(new Map<string, WriteState>());
const outcomeLabel: Record<WriteState, () => string> = {
  busy: () => t("pr.loading"),
  queued: () => t("pr.queued"),
  verify: () => t("pr.verifyOutcome"),
  changed: () => t("pr.targetChanged"),
  failed: () => t("pr.actionFailed"),
};

function setWriteState(key: string, outcome: PullRequestActionOutcome) {
  writes.update((saved) => {
    const next = new Map(saved);
    if (outcome === "completed") next.delete(key);
    else next.set(key, outcome);
    return next;
  });
}

function usePullRequestAction(props: Target & { onChanged?: () => void }, refresh: () => void) {
  const key = () => pullRequestKey(props.thread, props.pr);
  const state = computed(() => writes().get(key()));
  const writable = () => canWriteSourceControl(props.thread);
  const blocked = () => state() === "busy" || state() === "verify" || state() === "queued";
  const run = task(async (action: MergeTarget | { version: string }) => {
    if (!writable() || blocked()) return;
    const id = key();
    writes.update((saved) => new Map(saved).set(id, "busy"));
    try {
      const result = "method" in action
        ? await mergePullRequest(props.thread, props.pr, action.method, action.head, action.version, action.pin)
        : await markPullRequestReady(props.thread, props.pr, action.version);
      setWriteState(id, result);
      if (result === "completed" || result === "queued") props.onChanged?.();
    } catch {
      setWriteState(id, "verify");
    } finally {
      if (key() === id) refresh();
    }
  });
  function verified(panel: PullRequestPanelView) {
    const outcome = state();
    if (!outcome || outcome === "busy") return;
    if (panel.state === "open" && outcome === "queued" && panel.inMergeQueue !== false) return;
    setWriteState(key(), "completed");
  }
  return { state, blocked, writable, run, verified };
}

export function PullRequestWatchItem(props: Target & { closed: boolean }) {
  const available = () => environmentOf(props.thread.envId)?.watchPullRequests === true
    && (props.pr.watching || (!props.closed && props.thread.canWatchPullRequests));
  const enabled = () => available() && canManageLinks(props.thread);
  const toggle = task(async () => {
    if (enabled()) await reportAsync(watchPullRequest(props.thread, props.pr, !props.pr.watching));
  });
  return (
    <If when={available()}>
      <MenuItem icon="bell" label={props.pr.watching ? t("pr.stopWatch") : t("pr.watch")}
        disabled={!enabled() || toggle.busy()} onSelect={() => void toggle()}
        testID={`pr-${props.pr.watching ? "unwatch" : "watch"}-${props.pr.repository}-${props.pr.number}`} />
    </If>
  );
}

type Confirmation = { control: "primary" | "menu"; target: MergeTarget };

export type PullRequestDecisions = ReturnType<typeof usePullRequestDecisions>;

export function usePullRequestDecisions(props: Target & { onChanged?: () => void }, detail: PullRequestDetailState) {
  const stackData = usePullRequestStack(props);
  const stack = () => isOnline(props.thread.envId) && !stackData.error() ? stackData()?.stack : undefined;
  const rebasing = signal(false);
  const verifying = signal(false);
  const panel = detail.panel;
  const refresh = () => {
    verifying.set(true);
    detail.refresh();
    stackData.refetch();
  };
  const action = usePullRequestAction(props, refresh);
  const refreshing = () => detail.refreshing() || stackData.loading();
  watch(() => !refreshing() ? panel() : undefined, (value) => {
    if (value && (verifying() || value.state !== "open")) action.verified(value);
    if (!refreshing()) verifying.set(false);
  });

  const pin = () => stackPin(stack(), props.pr.number, "merge");
  const methods = () => (panel()?.mergeMethods ?? []).filter((method) => !pin() || method !== "fastForward");
  const methodTarget = () => ({ ...props.pr, envId: props.thread.envId, projectId: props.thread.projectId });
  const selected = () => reviewMergeMethod(methodTarget(), methods());
  const validStack = () => !stackData.error() && stackData() != null && !stackData()?.error && stack()?.fresh !== false
    && (stack()?.kind !== "native" || pin()?.heads.at(-1)?.headSha === panel()?.headSha);
  const enabled = () => !refreshing() && !rebasing() && action.writable() && !action.blocked() && !detail.headChanged();
  const mergeTarget = computed(() => {
    const value = panel();
    const chosen = selected();
    if (value?.focus !== "ready" || !value.version || !value.headSha || !chosen || !validStack() || !enabled()) return;
    return { version: value.version, method: chosen, head: value.headSha, pin: pin() };
  });
  const confirm = reviewConfirmation<Confirmation>(computed(() => mergeTarget() ? JSON.stringify(mergeTarget()) : null));
  const armed = (control: Confirmation["control"]) => confirm.value()?.control === control;
  const canMerge = () => panel()?.focus === "ready" && validStack() && action.writable() && methods().length > 0;
  const canReady = () => panel()?.state === "open" && panel()?.focus !== "conflicts"
    && panel()?.isDraft && panel()?.canMarkReady && Boolean(panel()?.version) && action.writable();
  const ready = () => {
    const version = panel()?.version;
    if (version && enabled() && canReady()) void action.run({ version });
  };
  const merge = (control: Confirmation["control"]) => {
    const target = mergeTarget();
    if (!target) return;
    if (armed(control)) {
      confirm.clear();
      void action.run(target);
    } else {
      confirm.arm({ control, target }, control === "primary");
    }
  };
  const mergeText = () => {
    if (armed("primary")) return t("pr.confirmMerge");
    if (pin()) return t("pr.mergeStack");
    const chosen = selected();
    return chosen ? mergeLabel[chosen]() : t("pr.merge");
  };
  const statusText = () => {
    const pending = action.state();
    if (pending) return outcomeLabel[pending]();
    const current = panel();
    return current ? pullRequestReasons(current) : "";
  };
  const chooseMethod = (value: PullRequestMergeMethod) => {
    chooseReviewMergeMethod(methodTarget(), value);
    confirm.clear();
  };
  const resolve = () => {
    const value = panel();
    if (value && !detail.headChanged()) repairPullRequest(methodTarget(), props.pr.url, value, "resolve");
  };
  return {
    stackData, stack, rebasing, refresh, action, refreshing, pin, methods, methodTarget, selected, validStack, enabled,
    mergeTarget, confirm, armed, canMerge, canReady, ready, merge, mergeText, statusText, chooseMethod, resolve,
  };
}

export function useThreadPullRequestActions(props: Target & { context: "thread" | "page"; onChanged?: () => void }, detail: PullRequestDetailState): PullRequestDetailSlots {
  const {
    stackData, stack, rebasing, refresh, action, refreshing, methods, selected, validStack, enabled,
    mergeTarget, confirm, armed, canMerge, canReady, ready, merge, mergeText, statusText, chooseMethod, resolve,
  } = usePullRequestDecisions(props, detail);
  const panel = detail.panel;
  const methodsMenu = () => (
    <Each of={methods()} key={(value) => value}>
      {(value) => <MenuItem label={mergeLabel[value()]()} checked={selected() === value()} checkable
        onSelect={() => chooseMethod(value())} />}
    </Each>
  );
  const linked = () => props.thread.pullRequests.some((link) => link.url === props.pr.url);
  const useThread = (message: string) => {
    if (props.thread.archived) return;
    if (props.context === "page") {
      openThread(props.thread.threadId, props.thread.envId);
      openPullRequest(props.thread, props.pr);
    }
    addToComposer(props.thread, props.pr.url, props.pr.number, message);
  };
  const unlink = task(async () => {
    if (linked() && canManageLinks(props.thread)) await reportAsync(unlinkPullRequest(props.thread, props.pr));
  });

  return {
    refresh,
    stackMerge: () => !!stack() && validStack(),
    blockMerge: () => stackData.loading() || !validStack() || !!stack(),
    onMenuClose: () => { if (armed("menu")) confirm.clear(); },
    get handoff() { return props.thread.archived ? undefined : useThread; },
    primary: () => (
      <>
        <If when={panel()?.state === "merged" || panel()?.state === "closed"} else={
          <>
            <If when={panel()?.focus === "conflicts"}>
              <Button label={t("pr.resolveConflicts")} variant="outline" testID="pr-fix"
                disabled={props.thread.archived || refreshing() || detail.headChanged()}
                onPress={resolve} />
            </If>
            <If when={canReady()}>
              <Button label={action.run.busy() ? t("review.markingReady") : t("pr.readyForReview")} icon="check" busy={action.run.busy()} variant="solid" testID="pr-mark-ready" disabled={!enabled()} onPress={ready} />
            </If>
            <If when={canMerge()}>
              <View class="flex-row items-center gap-0.5">
                <View onTouchStart={(event) => {
                  if (!armed("primary")) return;
                  noteInput();
                  event.stopPropagation();
                }}>
                  <Button variant="solid" icon="branch" label={action.run.busy() ? t("review.merging") : mergeText()}
                    testID="pr-merge" busy={action.run.busy()} disabled={!mergeTarget() || action.run.busy()}
                    onPress={() => merge("primary")} />
                </View>
              </View>
            </If>
          </>
        }>
          <View class="flex-row items-center gap-1">
            <Icon name={pullRequestIcon(panel() ?? props.pr)} tone={pullRequestTone(panel() ?? props.pr)} size={14} />
            <Txt size="small" weight="medium" tone={pullRequestTone(panel() ?? props.pr)}>{prState(panel() ?? props.pr)}</Txt>
          </View>
        </If>
        <If when={armed("primary") ? confirm.value()?.target : null}>
          {(value) => <Txt size="small" tone="2" lines={2} shrink testID="pr-merge-target">
            {t("pr.confirmTarget", { method: mergeLabel[value().method](), sha: value().head.slice(0, 8), base: value().pin?.base ?? panel()?.baseBranch ?? "" })}
          </Txt>}
        </If>
        <If when={action.state() || (panel()?.state === "open" && !canReady() && !canMerge() && panel()?.focus !== "conflicts")}>
          <Txt size="small" shrink tone={action.state() ? "warning" : pullRequestFocus(panel() ?? props.pr).tone} testID="pr-action-status">
            {statusText()}
          </Txt>
        </If>
      </>
    ),
    linkMenu: () => (
      <If when={linked()}>
        <MenuItem label={t("pr.unlink")} icon="close" disabled={!canManageLinks(props.thread) || unlink.busy()}
          onSelect={() => void unlink()} />
      </If>
    ),
    writeMenu: () => (
      <>
        <If when={canReady() || canMerge()}>
          <MenuSeparator />
          <If when={canReady()}><MenuItem label={t("pr.readyForReview")} disabled={!enabled()} onSelect={ready} /></If>
          <If when={canMerge()}>
            <MenuItem label={armed("menu") ? t("pr.confirmMerge") : t("pr.mergeNow")} disabled={!mergeTarget()}
              closeOnSelect={armed("menu")} onSelect={() => merge("menu")} />
            <MenuSeparator />
            {methodsMenu()}
          </If>
        </If>
      </>
    ),
    closingMenu: () => (
      <If when={props.context === "thread"}>
        <MenuSeparator />
        <If when={linked()}><PullRequestWatchItem thread={props.thread} pr={props.pr} closed={(panel()?.state ?? props.pr.state) !== "open"} /></If>
        <MenuItem label={t("forge.viewAllPullRequests")} icon="arrow-right" testID="pr-view-all"
          onSelect={() => openForgePage("pullRequests")} />
        <MenuItem label={t("pr.manage")} testID="pr-panel-manage" icon="pull-request" onSelect={() => showPullRequests(props.thread)} />
      </If>
    ),
    stack: () => (
      <>
      <If when={!stackData.loading() && (stackData.error() || stackData()?.error || stack()?.fresh === false)}>
        <Button label={t("review.retryStack")} icon="refresh" size="small" onPress={() => stackData.refetch()} />
      </If>
      <If when={stack()}>
        {(value) => <PullRequestStack thread={props.thread} pr={props.pr} stack={value()}
          writable={enabled() && panel()?.state === "open" && !!panel()?.version && !panel()?.inMergeQueue}
          refresh={refresh} onBusy={rebasing.set} />}
      </If>
      </>
    ),
  };
}
