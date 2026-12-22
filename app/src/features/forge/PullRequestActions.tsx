import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { noteInput } from "../../lib/input";
import { persisted } from "../../lib/persisted";
import { task, watch } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { addToComposer, repairPullRequest } from "./handoff";
import { openPullRequest } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { canManageLinks, canWriteSourceControl, environmentOf, isOnline } from "../../store/session";
import { markPullRequestReady, mergePullRequest, preferredMergeMethod, watchPullRequest } from "../../store/threads";
import { unlinkPullWithUndo } from "../thread/unlink";
import type { ForgeTargetView, PullRequestActionOutcome, PullRequestMergeMethod, PullRequestPanelStackView, PullRequestPanelView, PullRequestView, StackPinView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { Tip } from "../../ui/Tip";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { openForgePage } from "../shell/navigation";
import { showPullRequests } from "../thread/PullRequests";
import { PullRequestStack, stackPin, usePullRequestStack } from "../workbench/PullRequestStack";
import { mergeReasons, pullRequestKey, pullRequestReasons } from "../workbench/pullRequestStatus";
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
export function MergeMethodMenu(props: {
  methods: PullRequestMergeMethod[]; value: PullRequestMergeMethod | null; disabled: boolean;
  choose: (method: PullRequestMergeMethod) => void;
}) {
  return <If when={props.methods.length > 1}>
    <View class="shrink-0 border-l border-line-1">
      <If when={!props.disabled} else={<IconButton icon="chevron-down" size={24} iconSize={14} disabled label={t("pr.mergeMethod")} />}>
        <Menu label={t("pr.mergeMethod")} align="end"
          trigger={<MenuIconTrigger icon="chevron-down" label={t("pr.mergeMethod")} size={24} iconSize={14} testID="pr-merge-method" />}>
          <Each of={props.methods} key={(method) => method}>
            {(method) => <MenuItem label={mergeLabel[method()]()} checked={props.value === method()} checkable onSelect={() => props.choose(method())} />}
          </Each>
        </Menu>
      </If>
    </View>
  </If>;
}

export function BlockedMerge(props: { panel?: PullRequestPanelView; method: PullRequestMergeMethod | null; readOnly?: boolean }) {
  const reasons = () => {
    if (props.readOnly) return [t("pr.readOnly")];
    return props.panel ? mergeReasons(props.panel) : [];
  };
  return <View class="shrink-0" testID="pr-merge-blocked" tooltip={<Tip label={t("pr.cannotMerge")} detail={joinParts(reasons())} placement="bottom" />}>
    <Button variant="outline" size="small" icon="merged" disabled label={props.method ? mergeLabel[props.method]() : t("pr.merge")} />
  </View>;
}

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
const writes = signal(new Map<string, { status: WriteState; target?: MergeTarget }>());
const outcomeLabel: Record<WriteState, () => string> = {
  busy: () => t("review.markingReady"),
  queued: () => t("pr.queued"),
  verify: () => t("pr.resultUnknown"),
  changed: () => t("pr.headChanged"),
  failed: () => t("pr.actionFailed"),
};

function setWriteState(key: string, outcome: PullRequestActionOutcome) {
  writes.update((saved) => {
    const next = new Map(saved);
    if (outcome === "completed") next.delete(key);
    else next.set(key, { status: outcome });
    return next;
  });
}

function usePullRequestAction(props: Target & { onChanged?: () => void }, refresh: () => void) {
  const key = () => pullRequestKey(props.thread, props.pr);
  const state = computed(() => writes().get(key())?.status);
  const target = () => writes().get(key())?.target;
  const writable = () => canWriteSourceControl(props.thread);
  const blocked = () => state() === "busy" || state() === "verify" || state() === "queued";
  const run = task(async (action: MergeTarget | { version: string }) => {
    if (!writable() || blocked()) return;
    const id = key();
    writes.update((saved) => new Map(saved).set(id, { status: "busy", target: "method" in action ? action : undefined }));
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
    if (!outcome || (outcome !== "verify" && outcome !== "queued" && outcome !== "changed")) return;
    if (panel.state === "open" && outcome === "queued" && panel.inMergeQueue == null) return;
    setWriteState(key(), "completed");
  }
  return { state, target, blocked, writable, run, verified };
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
      <MenuItem label={props.pr.watching ? t("pr.stopWatch") : t("pr.watch")}
        disabled={!enabled() || toggle.busy()} onSelect={() => void toggle()}
        testID={`pr-${props.pr.watching ? "unwatch" : "watch"}-${props.pr.repository}-${props.pr.number}`} />
    </If>
  );
}

type Confirmation = { control: "primary" | "menu"; target: MergeTarget };

export type PullRequestDecisions = ReturnType<typeof usePullRequestDecisions>;

export function usePullRequestDecisions(props: Target & { onChanged?: () => void }, detail: PullRequestDetailState) {
  const stackData = usePullRequestStack(props);
  const heldStack = computed<PullRequestPanelStackView | undefined>((previous) => stackData()?.stack ?? previous);
  const stack = () => {
    const saved = heldStack();
    return stackData()?.stack ?? (!isOnline(props.thread.envId) ? saved : undefined);
  };
  const rebasing = signal(false);
  const verifying = signal(false);
  const panel = detail.panel;
  const refresh = (verify = true) => {
    if (!isOnline(props.thread.envId)) return;
    verifying.set(verify);
    detail.refresh(verify);
    stackData.refetch();
  };
  const action = usePullRequestAction(props, () => refresh(false));
  const refreshing = () => detail.refreshing() || stackData.loading();
  watch(() => !refreshing() ? panel() : undefined, (value) => {
    if (value && !detail.readFailed?.() && !stackData.error() && (verifying() || value.state !== "open" || value.inMergeQueue === true)) action.verified(value);
    if (!refreshing()) verifying.set(false);
  });

  const pin = () => stackPin(stack(), props.pr.number, "merge");
  const methods = () => (panel()?.mergeMethods ?? []).filter((method) => !pin() || method !== "fastForward");
  const methodTarget = () => ({ ...props.pr, envId: props.thread.envId, projectId: props.thread.projectId });
  const selected = () => reviewMergeMethod(methodTarget(), methods());
  const validStack = () => !stackData.error() && stackData() != null && !stackData()?.error && stack()?.fresh !== false
    && (stack()?.kind !== "native" || pin()?.heads.at(-1)?.headSha === panel()?.headSha);
  const enabled = () => !rebasing() && action.writable() && !action.blocked() && !detail.headChanged();
  const mergeTarget = computed(() => {
    const value = panel();
    const chosen = selected();
    if (!value?.canMerge || !value.version || !value.headSha || !chosen || !validStack() || !enabled()) return;
    return { version: value.version, method: chosen, head: value.headSha, pin: pin() };
  });
  const key = () => pullRequestKey(props.thread, props.pr);
  const confirm = reviewConfirmation<Confirmation>(computed(() => JSON.stringify([key(), selected()])));
  const armed = (control: Confirmation["control"]) => confirm.value()?.control === control;
  const canMerge = () => panel()?.canMerge === true && !!stackData() && methods().length > 0;
  const canReady = () => panel()?.state === "open" && panel()?.focus !== "conflicts"
    && panel()?.isDraft && panel()?.canMarkReady && Boolean(panel()?.version) && action.writable();
  const ready = () => {
    const version = panel()?.version;
    if (version && enabled() && canReady()) void action.run({ version });
  };
  const merge = (control: Confirmation["control"]) => {
    const target = mergeTarget();
    if (!target) return;
    const saved = confirm.value();
    if (armed(control)) {
      confirm.clear();
      void action.run(saved?.target ?? target);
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
    stackData, stack, rebasing, refresh, action, methods, selected, validStack, enabled,
    mergeTarget, confirm, armed, canMerge, canReady, ready, merge, mergeText, statusText, chooseMethod,
  } = usePullRequestDecisions(props, detail);
  const panel = detail.panel;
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
    if (linked() && canManageLinks(props.thread)) await unlinkPullWithUndo(props.thread, props.pr);
  });

  return {
    refresh,
    stackMerge: () => !!stack() && panel()?.canMerge === true,
    hasStack: () => !!stack() || !!stackData.error() || !!stackData()?.error,
    blockMerge: () => !validStack() || !!stack(),
    hasOutcome: () => Boolean(action.state() && !(action.state() === "queued" && panel()?.inMergeQueue)),
    status: () => {
      const target = confirm.value()?.target ?? (action.state() === "busy" ? action.target() : undefined);
      if (target) return t("pr.confirmTarget", {
        method: mergeLabel[target.method](), sha: target.head.slice(0, 8), base: target.pin?.base ?? panel()?.baseBranch ?? "",
      });
      return action.state() ? statusText() : undefined;
    },
    statusTone: () => {
      if (action.state() === "failed") return "destructive";
      if (action.state() === "verify" || action.state() === "changed") return "warning";
      return undefined;
    },
    onMenuClose: () => { if (armed("menu")) confirm.clear(); },
    get handoff() { return props.thread.archived ? undefined : useThread; },
    primary: () => <If when={props.thread.archived || environmentOf(props.thread.envId)?.sourceControlWrite === false} else={
      <If when={action.state() === "verify" || action.state() === "changed"} else={
      <If when={action.state() === "queued"} else={
        <If when={canMerge() || (action.state() === "busy" && action.target())} else={
          <If when={canReady() || action.state() === "busy"} else={
            <If when={panel()?.state === "open"}><BlockedMerge panel={panel()} method={selected()} /></If>
          }>
            <Button label={action.state() === "busy" ? t("review.markingReady") : t("pr.readyForReview")}
              labels={[t("review.markingReady"), t("pr.readyForReview")]} icon="check" busy={action.state() === "busy"} variant="solid"
              size="small" testID="pr-mark-ready" disabled={!enabled()} onPress={ready} />
          </If>
        }>
          <View class="shrink-0 flex-row items-center rounded-(--radius-compact) bg-surface-2">
            <View onTouchStart={(event) => {
              if (!armed("primary")) return;
              noteInput();
              event.stopPropagation();
            }}>
              <Button variant="solid" icon="merged" size="small" label={action.state() === "busy" ? t("review.merging") : mergeText()}
                labels={[t("pr.mergeStack"), t("pr.confirmMerge"), t("review.merging"), ...methods().map((method) => mergeLabel[method]())]}
                testID="pr-merge" busy={action.state() === "busy"} disabled={!mergeTarget() || action.state() === "busy"}
                onPress={() => merge("primary")} />
            </View>
            <MergeMethodMenu methods={methods()} value={selected()} disabled={!enabled()} choose={chooseMethod} />
          </View>
        </If>
      } />
    }>
      <Button size="small" variant="outline" label={action.state() === "changed" ? t("pr.loadNewCommits") : t("pr.refresh")}
        disabled={!isOnline(props.thread.envId) || detail.refreshing()} busy={detail.refreshing()} onPress={() => refresh()} />
      </If>
    }><If when={panel()?.state === "open"}><BlockedMerge panel={panel()} method={selected()} readOnly /></If></If>,
    linkMenu: () => (
      <If when={linked()}>
        <MenuItem label={t("pr.unlink")} disabled={!canManageLinks(props.thread) || unlink.busy()}
          onSelect={() => void unlink()} />
      </If>
    ),
    closingMenu: () => (
      <If when={props.context === "thread"}>
        <MenuSeparator />
        <If when={linked()}><PullRequestWatchItem thread={props.thread} pr={props.pr} closed={(panel()?.state ?? props.pr.state) !== "open"} /></If>
        <MenuItem label={t("forge.viewAllPullRequests")} testID="pr-view-all"
          onSelect={() => openForgePage("pullRequests")} />
        <MenuItem label={t("pr.manage")} testID="pr-panel-manage" onSelect={() => showPullRequests(props.thread)} />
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
