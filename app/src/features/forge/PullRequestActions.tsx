import { computed, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { noteInput } from "../../lib/input";
import { json, persisted } from "../../lib/persisted";
import { task, watch } from "../../lib/reactive";
import { reportAsync } from "../../shared/feedback";
import { control, rowSlot } from "../../ui/control";
import { addToComposer, repairPullRequest } from "./handoff";
import { openPullRequest } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { canManageLinks, canWriteSourceControl, environmentOf, isOnline } from "../../store/session";
import { unlinkPullWithUndo } from "../thread/unlink";
import { pullRequestRunAction } from "../../store/forge";
import {
  cancelPullRequestMergeWait, markPullRequestReady, mergePullRequest, mergePullRequestWhenReady, preferredMergeMethod, rerunPullRequestChecks,
  updatePullRequestBranch, watchPullRequest,
} from "../../store/threads";
import type {
  ForgeTargetView, PullRequestActionOutcome, PullRequestMergeMethod, PullRequestMergeStop, PullRequestPanelStackView, PullRequestPanelView,
  PullRequestUpdateMethod, PullRequestView, RunActionView, StackPinView, ThreadView,
} from "../../store/types";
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
import { runReviewWrite, type ReviewOutcome } from "./writes";

type Target = { thread: ThreadView; pr: PullRequestView };
type MergeTarget = { version: string; method: PullRequestMergeMethod; head: string; pin?: StackPinView };

export const mergeLabel: Record<PullRequestMergeMethod, () => string> = {
  merge: () => t("pr.mergeCommit"),
  squash: () => t("pr.squash"),
  rebase: () => t("pr.rebase"),
  fastForward: () => t("pr.fastForward"),
};
const mergeLabels = () => [t("pr.merge"), ...Object.values(mergeLabel).map((text) => text())];
const BASE_LIMIT = 16;

export const confirmMergeText = (base?: string | null) => {
  if (!base) return t("pr.confirmMerge");
  return t("pr.confirmMergeInto", { base: base.length > BASE_LIMIT ? `${base.slice(0, BASE_LIMIT - 1)}…` : base });
};

export const mergeTargetText = (target: { method: PullRequestMergeMethod; head: string; base?: string | null }) =>
  t("pr.confirmTarget", { method: mergeLabel[target.method](), sha: target.head.slice(0, 8), base: target.base ?? "" });

export function MergeSplit(props: { split: boolean; tooltip?: JSX.Element; children: JSX.Element }) {
  const height = rowSlot().height();
  return <View class="shrink-0 flex-row items-center" classList={{ [`bg-surface-2 ${control[height].corner}`]: props.split }} tooltip={props.tooltip}>{props.children}</View>;
}

export function MergeMethodMenu(props: {
  methods: PullRequestMergeMethod[]; value: PullRequestMergeMethod | null; disabled: boolean;
  choose: (method: PullRequestMergeMethod) => void;
}) {
  return <If when={props.methods.length > 1}>
    <View class="shrink-0 flex-row items-center">
      <View class="h-4 w-px bg-line-1" />
      <If when={!props.disabled} else={<IconButton icon="chevron-down" disabled label={t("pr.mergeMethod")} />}>
        <Menu label={t("pr.mergeMethod")} align="end"
          trigger={<MenuIconTrigger icon="chevron-down" label={t("pr.mergeMethod")} testID="pr-merge-method" />}>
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
    <Button variant="outline" icon="merged" disabled label={props.method ? mergeLabel[props.method]() : t("pr.merge")} labels={mergeLabels()} />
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

export const likelyMergeMethod = (target: ForgeTargetView) => methodsByPullRequest().get(methodKey(target)) ?? lastSelectedMethod();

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

export const deleteMergedBranch = persisted("pull-request-delete-branch", false, json((value) => typeof value === "boolean" ? value : undefined));

export type WriteKind = "merge" | "ready" | "wait" | "stopWaiting" | "update" | "rerun";
type WriteState = Exclude<PullRequestActionOutcome, "completed"> | "busy";
type Write = { kind: WriteKind; target?: MergeTarget; send: () => Promise<PullRequestActionOutcome> };
const writes = signal(new Map<string, { status: WriteState; kind: WriteKind; target?: MergeTarget }>());
const landedMerges = signal<ReadonlySet<string>>(new Set());
export const writeLabel: Record<WriteKind, () => string> = {
  merge: () => t("review.merging"),
  ready: () => t("review.markingReady"),
  wait: () => t("review.enablingAuto"),
  stopWaiting: () => t("review.disablingAuto"),
  update: () => t("pr.updatingBranch"),
  rerun: () => t("pr.rerunning"),
};
const outcomeLabel: Record<Exclude<WriteState, "busy">, () => string> = {
  queued: () => t("pr.queued"),
  verify: () => t("pr.resultUnknown"),
  changed: () => t("pr.headChanged"),
  failed: () => t("pr.actionFailed"),
};
const hostOutcome: Record<ReviewOutcome["kind"], PullRequestActionOutcome> = {
  ok: "completed", changed: "changed", unknown: "verify", rejected: "failed",
};
export const mergeStopLabel: Record<PullRequestMergeStop, () => string> = {
  headChanged: () => t("pr.waitStopped.headChanged"),
  checksFailed: () => t("pr.waitStopped.checksFailed"),
  conflicts: () => t("pr.waitStopped.conflicts"),
  changesRequested: () => t("pr.waitStopped.changesRequested"),
  draft: () => t("pr.waitStopped.draft"),
  behind: () => t("pr.waitStopped.behind"),
  rejected: () => t("pr.waitStopped.rejected"),
};

function setWriteState(key: string, outcome: PullRequestActionOutcome) {
  writes.update((saved) => {
    const next = new Map(saved);
    const kind = saved.get(key)?.kind;
    if (outcome === "completed" || !kind) next.delete(key);
    else next.set(key, { status: outcome, kind });
    return next;
  });
}

function usePullRequestAction(props: Target & { onChanged?: () => void }, refresh: () => void) {
  const key = () => pullRequestKey(props.thread, props.pr);
  const state = computed(() => writes().get(key())?.status);
  const kind = () => writes().get(key())?.kind;
  const busyKind = () => state() === "busy" ? kind() : undefined;
  const target = () => writes().get(key())?.target;
  const writable = () => canWriteSourceControl(props.thread);
  const blocked = () => state() === "busy" || state() === "verify" || state() === "queued";
  const run = task(async ({ kind, target, send }: Write) => {
    if (!writable() || blocked()) return;
    const id = key();
    writes.update((saved) => new Map(saved).set(id, { status: "busy", kind, target }));
    try {
      const result = await send();
      if (kind === "merge" && result === "completed") landedMerges.update((saved) => new Set(saved).add(id));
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
  const forget = () => { if (state() === "failed") setWriteState(key(), "completed"); };
  const text = () => {
    const current = state();
    if (!current) return undefined;
    return current === "busy" ? writeLabel[kind() ?? "merge"]() : outcomeLabel[current]();
  };
  const landed = () => landedMerges().has(key());
  return { state, busyKind, target, landed, blocked, writable, run, verified, forget, text };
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
export type Automatic = { by: "daemon" | "host"; method: PullRequestMergeMethod | null; head: string | null };

const unmet = new Set(["pending", "reviewRequired"]);

export function usePullRequestDecisions(props: Target & { onChanged?: () => void; patient?: boolean }, detail: PullRequestDetailState) {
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
  const base = () => pin()?.base ?? panel()?.baseBranch;
  const confirmText = () => confirmMergeText(base());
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
  const confirm = reviewConfirmation<Confirmation>(computed(() => JSON.stringify([key(), selected()])), props.patient);
  const armed = (control: Confirmation["control"]) => confirm.value()?.control === control;
  const canMerge = () => panel()?.canMerge === true && !!stackData() && methods().length > 0;
  const canReady = () => panel()?.state === "open" && panel()?.focus !== "conflicts"
    && panel()?.isDraft && panel()?.canMarkReady && Boolean(panel()?.version) && action.writable();
  const ready = () => {
    const version = panel()?.version;
    if (version && enabled() && canReady()) void action.run({ kind: "ready", send: () => markPullRequestReady(props.thread, props.pr, version) });
  };
  const send = (target: MergeTarget) => action.run({
    kind: "merge", target,
    send: () => mergePullRequest(props.thread, props.pr,
      { method: target.method, headSha: target.head, deleteBranch: offersDelete() && deleteMergedBranch() }, target.version, target.pin),
  });
  const merge = (control: Confirmation["control"]) => {
    const target = mergeTarget();
    if (!target) return;
    const saved = confirm.value();
    if (armed(control)) {
      if (props.patient && !confirm.settled()) return;
      confirm.clear();
      void send(saved?.target ?? target);
    } else {
      confirm.arm({ control, target }, control === "primary");
    }
  };
  const mergeText = () => {
    if (armed("primary")) return confirmText();
    if (pin()) return t("pr.mergeStack");
    const chosen = selected();
    return chosen ? mergeLabel[chosen]() : t("pr.merge");
  };
  const statusText = () => {
    const pending = action.text();
    if (pending) return pending;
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
  const asked = () => {
    const permissions = panel()?.permissions;
    const viewer = permissions?.viewer?.toLowerCase();
    return permissions?.canApprove === true && viewer !== undefined && permissions.reviewers.some((name) => name.toLowerCase() === viewer);
  };
  const native = () => stack()?.kind === "native";
  const offersDelete = () => panel()?.canWaitToMerge === true && !native();
  const automatic = (): Automatic | undefined => {
    const wait = props.pr.mergeWait;
    if ((panel() ?? props.pr).state !== "open") return undefined;
    if (wait && !wait.stopped) return { by: "daemon", method: wait.method, head: wait.headSha };
    const permissions = panel()?.permissions;
    if (!permissions?.autoMergeEnabled && !panel()?.inMergeQueue) return undefined;
    return { by: "host", method: permissions?.autoMergeMethod ?? null, head: null };
  };
  const stopped = () => props.pr.mergeWait?.stopped ?? undefined;
  const canWait = () => {
    const value = panel();
    return value?.state === "open" && !value.isDraft && value.focus !== "conflicts" && !automatic() && !!stackData() && !native()
      && value.checksState !== "failing" && value.reviewDecision !== "changesRequested" && Boolean(value.headSha) && selected() !== null
      && (value.canWaitToMerge === true || value.permissions?.canEnableAutoMerge === true)
      && (value.checksState === "pending" || value.reasons.some((reason) => unmet.has(reason)));
  };
  const onHost = async (change: RunActionView): Promise<PullRequestActionOutcome> => {
    const head = panel()?.headSha;
    if (!head) return "failed";
    return hostOutcome[(await runReviewWrite(() => pullRequestRunAction(methodTarget(), head, change))).kind];
  };
  const wait = () => {
    const head = panel()?.headSha;
    const method = selected();
    if (!head || !method || !enabled() || !canWait()) return;
    const hosted = panel()?.permissions?.canEnableAutoMerge === true;
    void action.run({ kind: "wait", send: () => hosted
      ? onHost({ action: "enableAutoMerge", mergeMethod: method })
      : mergePullRequestWhenReady(props.thread, props.pr, { method, headSha: head, deleteBranch: offersDelete() && deleteMergedBranch() }) });
  };
  const stopWaiting = () => {
    const hosted = automatic()?.by === "host";
    if (enabled()) void action.run({ kind: "stopWaiting", send: () => hosted
      ? onHost({ action: "disableAutoMerge" }) : cancelPullRequestMergeWait(props.thread, props.pr) });
  };
  const canUpdate = () => panel()?.canUpdateBranch === true && Boolean(panel()?.headSha) && (panel()?.focus === "behind" || (panel()?.behindBy ?? 0) > 0);
  const update = (method: PullRequestUpdateMethod) => {
    const head = panel()?.headSha;
    if (head && enabled() && canUpdate()) void action.run({ kind: "update", send: () => updatePullRequestBranch(props.thread, props.pr, method, head) });
  };
  const rerun = () => {
    if (enabled()) void action.run({ kind: "rerun", send: () => rerunPullRequestChecks(props.thread, props.pr) });
  };
  return {
    stackData, stack, rebasing, refresh, action, refreshing, pin, base, confirmText, methods, methodTarget, selected, validStack, enabled,
    mergeTarget, confirm, armed, canMerge, canReady, ready, merge, mergeText, statusText, chooseMethod, resolve,
    asked, offersDelete, automatic, stopped, canWait, wait, stopWaiting, canUpdate, update, rerun,
  };
}

export const waitLabel = (panel?: Pick<PullRequestPanelView, "reviewDecision" | "checksState">) =>
  panel?.reviewDecision === "reviewRequired" && panel.checksState !== "pending" ? t("pr.waitForApproval") : t("pr.waitForChecks");

const mergeVerb: Record<PullRequestMergeMethod, () => string> = {
  merge: () => t("pull.verb.merge"), squash: () => t("pull.verb.squash"), rebase: () => t("pull.verb.rebase"), fastForward: () => t("pull.verb.fastForward"),
};

export const automaticText = (automatic: Automatic, waitsForReview: boolean) => {
  const method = mergeVerb[automatic.method ?? "merge"]();
  return waitsForReview ? t("pr.mergesOnApproval", { method }) : t("pr.mergesOnChecks", { method });
};

export function useThreadPullRequestActions(props: Target & { context: "thread" | "page"; onChanged?: () => void }, detail: PullRequestDetailState): PullRequestDetailSlots {
  const {
    stackData, stack, rebasing, refresh, action, base, confirmText, methods, selected, validStack, enabled,
    mergeTarget, confirm, armed, canMerge, canReady, ready, merge, mergeText, statusText, chooseMethod,
    asked, automatic, stopped, canWait, wait, stopWaiting, canUpdate, update,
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
  const daemonWaits = () => canWait() && panel()?.permissions?.canEnableAutoMerge !== true;
  type Held = { kind: WriteKind; label: string; testID: string; press: () => void };
  const held = (): Held | undefined => {
    const running = action.busyKind();
    if (automatic()?.by === "daemon" || running === "stopWaiting") {
      return { kind: "stopWaiting", label: t("pr.stopWaiting"), testID: "pr-stop-waiting", press: stopWaiting };
    }
    if (running === "update" || (panel()?.focus === "behind" && canUpdate())) {
      return { kind: "update", label: t("pr.updateBranch"), testID: "pr-update-branch", press: () => update("merge") };
    }
    if (running === "wait" || (daemonWaits() && !canMerge() && !asked())) {
      return { kind: "wait", label: waitLabel(panel()), testID: "pr-merge-when-ready", press: wait };
    }
    return undefined;
  };
  const targetTip = () => {
    const target = confirm.value()?.target ?? mergeTarget();
    return target ? <Tip label={mergeTargetText({ ...target, base: base() })} placement="bottom" /> : undefined;
  };
  const waitStatus = () => {
    const current = automatic();
    if (current?.by === "daemon") {
      return t("pr.waitStatus", { plan: automaticText(current, panel()?.reviewDecision === "reviewRequired"), sha: current.head?.slice(0, 8) ?? "" });
    }
    const reason = stopped();
    return reason ? mergeStopLabel[reason]() : undefined;
  };

  return {
    refresh,
    stackMerge: () => !!stack() && panel()?.canMerge === true,
    hasStack: () => !!stack() || !!stackData.error() || !!stackData()?.error,
    blockMerge: () => !validStack() || !!stack(),
    hasOutcome: () => Boolean(action.state() && !(action.state() === "queued" && panel()?.inMergeQueue)) || held() !== undefined,
    status: () => action.state() && action.state() !== "busy" ? statusText() : waitStatus(),
    statusTone: () => {
      if (action.state() === "failed") return "destructive";
      if (action.state() === "verify" || action.state() === "changed" || (!action.state() && !automatic() && stopped())) return "warning";
      return undefined;
    },
    onMenuClose: () => { if (armed("menu")) confirm.clear(); },
    get handoff() { return props.thread.archived ? undefined : useThread; },
    primary: () => <If when={props.thread.archived || environmentOf(props.thread.envId)?.sourceControlWrite === false} else={
      <If when={action.state() === "verify" || action.state() === "changed"} else={
      <If when={action.state() === "queued"} else={
        <If when={(canMerge() && !held()) || action.busyKind() === "merge"} else={
          <If when={canReady() || action.busyKind() === "ready"} else={
            <If when={held()} else={<If when={panel()?.state === "open"}><BlockedMerge panel={panel()} method={selected()} /></If>}>
              {(choice) => (
                <Button variant="outline" label={action.busyKind() === choice().kind ? writeLabel[choice().kind]() : choice().label}
                  labels={[choice().label, writeLabel[choice().kind]()]} busy={action.busyKind() === choice().kind} disabled={!enabled()}
                  testID={choice().testID} onPress={choice().press} />
              )}
            </If>
          }>
            <Button label={action.busyKind() === "ready" ? t("review.markingReady") : t("pr.readyForReview")}
              labels={[t("review.markingReady"), t("pr.readyForReview")]} icon="check" busy={action.busyKind() === "ready"} variant="solid"
              testID="pr-mark-ready" disabled={!enabled()} onPress={ready} />
          </If>
        }>
          <MergeSplit split tooltip={targetTip()}>
            <View onTouchStart={(event) => {
              if (!armed("primary")) return;
              noteInput();
              event.stopPropagation();
            }}>
              <Button variant="solid" icon="merged" label={action.state() === "busy" ? t("review.merging") : mergeText()}
                labels={[t("pr.mergeStack"), confirmText(), t("review.merging"), ...methods().map((method) => mergeLabel[method]())]}
                testID="pr-merge" busy={action.state() === "busy"} disabled={!mergeTarget() || action.state() === "busy"}
                onPress={() => merge("primary")} />
            </View>
            <MergeMethodMenu methods={methods()} value={selected()} disabled={!enabled()} choose={chooseMethod} />
          </MergeSplit>
        </If>
      } />
    }>
      <Button variant="outline" label={action.state() === "changed" ? t("pr.loadNewCommits") : t("pr.refresh")} labels={[t("pr.loadNewCommits"), t("pr.refresh")]}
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
        <If when={daemonWaits() && canMerge()}>
          <MenuItem label={waitLabel(panel())} testID="pr-merge-when-ready" disabled={!enabled()} onSelect={wait} />
        </If>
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
