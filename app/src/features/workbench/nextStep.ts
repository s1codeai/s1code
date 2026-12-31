import { computed, signal, untracked } from "nsh";
import { t } from "nsh/i18n";
import { inputAge } from "../../lib/input";
import { moment, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { reportAsync } from "../../shared/feedback";
import { detailsRowVisible } from "../../shared/layout";
import { isOnline, isResuming, threadKey } from "../../store/session";
import { resolveApproval } from "../../store/threads";
import type { ApprovalView, Decision, GitQuickAction, PullRequestView, ThreadView } from "../../store/types";
import type { DrawerFace } from "../../ui/ActionDrawer";
import type { IconName } from "../../ui/icons";
import { calmUntil } from "../../ui/motion";
import { writeLabel, type WriteKind } from "../forge/PullRequestActions";
import { markDoneWithUndo } from "../shell/done";
import { membersOf, openMember, titleOf } from "./AgentCrew";
import { featuredMember } from "./crew";
import { initializeGit } from "./git";
import { gitLook, gitStepReady, runGitPrimary, type GitControls } from "./GitActions";
import { quickActions, type FailedAction } from "./gitFlow";
import { linkAttention } from "./LinkedSummary";
import { pullStep, type PullAction, type PullStep } from "./pullStep";
import { createWrapUp, type WrapUp } from "./wrapUp";

export type NextItem = { id: string; icon: IconName; label: string; disabled?: boolean; run: () => void };
export type NextSource = "crew" | "pull" | "git";
type Action = { at: string; face: DrawerFace; own: NextItem[]; item: NextItem };
type Plan = Action & { source: NextSource; rest: NextItem[] };

const STABLE_MS = 400;
const SHIFT_MS = 500;
const CHEER_MS = 1_800;
const idle = () => {};

export const gitSlot = "git";
export const pullSlot = (pr: PullRequestView) => `pull ${pr.url}`;
export const crewSlot = (thread: ThreadView) => `crew ${threadKey(thread)}`;

const pullIcons: Record<PullAction, IconName> = {
  resolve: "alert-circle", fix: "reply", address: "reply", update: "refresh", review: "diff", ready: "pull-request", wait: "history", merge: "merged",
};
const pullItems: Record<PullAction, (number: number) => string> = {
  resolve: (number) => t("tools.next.resolve", { number }),
  fix: (number) => t("tools.next.fix", { number }),
  ready: (number) => t("tools.next.ready", { number }),
  merge: (number) => t("tools.next.merge", { number }),
  address: (number) => t("tools.next.address", { number }),
  update: (number) => t("tools.next.update", { number }),
  review: (number) => t("tools.next.review", { number }),
  wait: (number) => t("tools.next.wait", { number }),
};
const pullFaces: Record<PullAction, (step: PullStep) => string> = {
  resolve: () => t("tools.step.resolve"),
  fix: () => t("pull.fix"),
  ready: () => t("tools.step.ready"),
  merge: () => t("pr.merge"),
  address: () => t("tools.step.address"),
  update: () => t("pr.updateBranch"),
  review: () => t("pull.review"),
  wait: (step) => step.label("wait"),
};
const early = new Set<PullAction>(["resolve", "fix", "address", "review"]);
const cheers: Partial<Record<WriteKind, () => string>> = {
  merge: () => t("pr.merged"),
  ready: () => t("tools.step.readied"),
  update: () => t("tools.step.updated"),
};

const retries: Record<FailedAction, { actions: GitQuickAction[]; label: () => string }> = {
  commit: { actions: ["commit", "commitPush", "commitPushPr"], label: () => t("tools.step.retryCommit") },
  push: { actions: ["push"], label: () => t("git.action.retryPush") },
  createPr: { actions: ["createPr", "pushCreatePr"], label: () => t("git.action.retryPr") },
  pull: { actions: ["pull"], label: () => t("tools.step.retryPull") },
};

const deciding = signal<string | null>(null);

function decide(approval: ApprovalView, decision: Decision) {
  if (deciding()) return;
  deciding.set(approval.requestId);
  void reportAsync(resolveApproval(approval, decision)).finally(() => deciding.set(null));
}

export type PullLead = { url: string; number: number; step: PullStep; wrap: WrapUp; cheer: () => string | undefined };

export function createPullLead(props: { thread: ThreadView; pr: PullRequestView }): PullLead {
  const step = pullStep(props);
  const wrap = createWrapUp(props, step);
  const cheer = moment<() => string>(CHEER_MS);
  let writing: WriteKind | undefined;
  watch(() => step.decisions.action.busyKind(), (kind) => {
    const finished = writing;
    writing = kind;
    const label = finished && !kind && step.decisions.action.state() === undefined ? cheers[finished] : undefined;
    if (label) cheer.show(label);
  });
  return { get url() { return props.pr.url; }, get number() { return props.pr.number; }, step, wrap, cheer: () => cheer.value()?.() };
}

function wrapFace(wrap: WrapUp, thread: ThreadView): DrawerFace | null {
  const testID = "tools-next-wrap";
  const running = wrap.running();
  if (running || wrap.run.busy()) return { testID, label: running ?? t("tools.wrap.label"), look: "busy", run: idle };
  if (!wrap.offered()) return null;
  if (wrap.confirm.value()) {
    return {
      testID, label: t("tools.wrap.confirm"), look: "solid", tip: wrap.parts(), disabled: !wrap.confirm.settled(), steady: true, run: wrap.press,
      side: { label: t("common.cancel"), testID: "tools-next-cancel", onPress: wrap.confirm.clear },
    };
  }
  const failure = wrap.failure();
  if (failure) return { testID, label: t("tools.wrap.retry"), look: "plain", failed: true, tip: failure, run: wrap.press };
  if (!wrap.leftovers()) return { testID, label: t("thread.markDone"), look: "quiet", run: () => markDoneWithUndo(thread) };
  return { testID, label: t("tools.wrap.label"), look: "quiet", tip: wrap.parts(), run: wrap.press };
}

function pullFace({ step, wrap, cheer }: PullLead, thread: ThreadView): DrawerFace | null {
  const { decisions } = step;
  const writing = decisions.action.busyKind();
  if (writing) return { testID: `tools-next-pr-${writing}`, label: writeLabel[writing](), look: "busy", run: idle };
  if (step.armed()) {
    return {
      testID: "tools-next-pr-merge", label: t("pr.confirmMerge"), look: "solid", tip: step.tip(), disabled: !step.settled(), steady: true,
      side: { label: t("common.cancel"), testID: "tools-next-cancel", onPress: decisions.confirm.clear }, run: () => step.press("merge"),
    };
  }
  const finished = step.handed() ? t("pull.handed") : cheer();
  if (finished) return { testID: "tools-next-pr-finished", label: finished, look: "done", run: idle };
  if (step.current().state === "merged") return step.loaded() ? wrapFace(wrap, thread) : null;
  const state = decisions.action.state();
  if (state === "verify" || state === "changed" || state === "queued") {
    return {
      testID: "tools-next-pr-recheck", label: state === "changed" ? t("pr.loadNewCommits") : t("diff.refresh"),
      look: decisions.refreshing() ? "busy" : "quiet", run: () => decisions.refresh(),
    };
  }
  if (step.panel()?.inMergeQueue) return null;
  if (decisions.automatic()) {
    return {
      testID: "tools-next-pr-stop-waiting", label: t("pr.stopWaiting"), look: "quiet", disabled: !decisions.enabled(), steady: decisions.refreshing(),
      run: decisions.stopWaiting,
    };
  }
  const known = step.kind();
  const action = known ?? step.guess();
  if (!action) return null;
  const failed = state === "failed";
  return {
    testID: `tools-next-pr-${action}`, label: failed && action === "merge" ? t("tools.step.retryMerge") : pullFaces[action](step),
    look: action === "wait" ? "quiet" : "plain", failed, tip: failed ? decisions.action.text() : step.tip(),
    disabled: known === null || step.disabled(action), steady: known === null || decisions.refreshing(), run: () => step.press(action),
  };
}

function pullAction(lead: PullLead, thread: ThreadView): (Action & { asking: boolean; early: boolean }) | null {
  const face = pullFace(lead, thread);
  if (!face) return null;
  const { step, wrap } = lead;
  const kind = step.current().state === "open" ? step.kind() ?? step.guess() : null;
  const item: NextItem = kind
    ? { id: `pr-${kind}`, icon: pullIcons[kind], label: pullItems[kind](lead.number), disabled: face.disabled, run: face.run }
    : { id: "pr-other", icon: "pull-request", label: face.label, disabled: face.disabled, run: face.run };
  return {
    at: `pull ${lead.url}`, face, item, own: [],
    asking: face.look === "busy" || face.look === "solid" || face.look === "done" || Boolean(wrap.confirm.value()),
    early: kind !== null && early.has(kind),
  };
}

function crewAction(thread: ThreadView): Action | null {
  if (!detailsRowVisible("subagents") || !isOnline(thread.envId)) return null;
  const waiting = membersOf(thread).filter((entry) => entry.requests > 0);
  const member = featuredMember(waiting.filter((entry) => entry.approval)) ?? featuredMember(waiting);
  if (!member) return null;
  const at = crewSlot(member.thread);
  const task = titleOf(member.thread);
  const view = () => openMember(member);
  const approval = member.approval;
  if (!approval) {
    const review = member.thread.pendingRequest === "approval";
    return {
      at, own: [], face: { testID: "tools-next-crew-open", label: review ? t("tools.review") : t("tools.answer"), look: "plain", run: view },
      item: { id: "crew-open", icon: "reply", label: review ? t("tools.reviewTask", { task }) : t("tools.answerTask", { task }), run: view },
    };
  }
  const busy = deciding() === approval.requestId;
  const allow = () => decide(approval, "allowOnce");
  return {
    at,
    face: {
      testID: "tools-next-crew-allow", label: t("approval.allowOnce"), look: busy ? "busy" : "plain", tip: t("tools.allowTask", { task }), run: allow,
      side: busy ? undefined : { label: t("approval.deny"), testID: "tools-next-crew-deny", onPress: () => decide(approval, "deny") },
    },
    own: [{ id: "crew-view", icon: "chat", label: t("tools.viewRequest"), run: view }],
    item: { id: "crew-allow", icon: "check", label: t("tools.allowTask", { task }), disabled: busy, run: allow },
  };
}

type GitMemory = { state: string; face: DrawerFace | null };
const remembered = new Map<string, GitMemory>();

function gitStateOf(thread: ThreadView): string {
  const status = thread.gitStatus;
  return JSON.stringify([status?.headSha, status?.branch, status?.dirtyFiles, status?.ahead, status?.behind, status?.hasUpstream, status?.pr?.state]);
}

function gitFace(controls: GitControls, look: ReturnType<typeof gitLook>, showLoading: boolean, there: boolean): DrawerFace | null {
  const { git } = controls;
  if (!detailsRowVisible("git") || adopted(controls)) return null;
  const known = git.loading() ? remembered.get(threadKey(controls.thread())) : undefined;
  if (known?.state === gitStateOf(controls.thread())) return known.face && { ...known.face, disabled: true, steady: true };
  const status = controls.thread().gitStatus;
  const expected = showLoading && git.loading() && Boolean(status?.dirtyFiles || status?.ahead || status?.behind);
  if (!gitStepReady(controls) && !expected) return null;
  if (git.settling() && !there && !look.pending() && !git.success()) return null;
  if (look.initTarget()) {
    return { testID: "tools-git-action-initialize", label: look.quick().label(), look: initializeGit.busy() ? "busy" : "plain", run: look.initialize };
  }
  const base = { testID: "tools-git-action-primary", label: look.title(), run: () => runGitPrimary(controls) };
  if (look.pending()) return { ...base, look: "busy", note: look.step() && git.elapsed() > 0 ? t("git.action.elapsed", { seconds: git.elapsed() }) : undefined };
  if (git.success()) return { ...base, look: "done", tip: look.result() };
  if (git.loading()) return { ...base, look: "dim", blank: true };
  const failed = git.failedAction();
  const retry = failed && retries[failed].actions.includes(git.choice()) ? retries[failed].label() : base.label;
  return { ...base, label: retry, look: "plain", failed: failed !== undefined, tip: look.hint(), disabled: git.busy() || !git.canPrimary(), steady: git.settling() };
}

function adopted(controls: GitControls) {
  const created = controls.git.success()?.pullRequest;
  return created !== undefined && controls.thread().pullRequests.some((pr) => pr.url === created);
}

export function featuredPull(thread: ThreadView): PullRequestView | undefined {
  if (!detailsRowVisible("pr") || !isOnline(thread.envId)) return undefined;
  const open = linkAttention(thread).candidate ?? thread.pullRequests.find((entry) => entry.state === "open");
  return open ?? thread.pullRequests.find((entry) => entry.state === "merged" && entry.url === thread.gitStatus?.pr?.url);
}

export function createNextStep(thread: () => ThreadView, controls: GitControls) {
  const lead = signal<PullLead | null>(null);
  const look = gitLook(controls);
  const at = signal("");
  const plan = computed<Plan | null>(() => {
    const current = lead();
    const pull = current ? pullAction(current, thread()) : null;
    const crew = crewAction(thread());
    const face = gitFace(controls, look, !crew && !pull, at() === gitSlot);
    const quick = quickActions[controls.git.choice()];
    const git: Action | null = face && { at: gitSlot, face, own: [], item: { id: "git", icon: quick.icon, label: quick.label(), disabled: face.disabled, run: face.run } };
    const found: Record<NextSource, Action | null> = { crew, pull, git };
    const order: NextSource[] = pull?.asking ? ["pull", "crew", "git"] : ["crew", ...(pull?.early ? ["pull", "git"] as const : ["git", "pull"] as const)];
    const [first, ...after] = order.filter((source) => found[source] !== null);
    const main = first && found[first];
    if (!first || !main) return null;
    return { ...main, source: first, rest: [...main.own, ...after.flatMap((source) => found[source]?.item ?? [])] };
  });
  const latestGit = computed<GitMemory | null>(() => {
    const { git } = controls;
    if (!isOnline(thread().envId) || git.loading() || git.settling() || git.busy() || git.success() || git.failedAction()) return null;
    return { state: gitStateOf(thread()), face: gitFace(controls, look, false, true) };
  });
  watch(latestGit, (memory) => {
    if (memory) remembered.set(threadKey(thread()), memory);
  });
  const loaded = () => !controls.git.loading() && (lead()?.step.loaded() ?? featuredPull(thread()) === undefined);
  const settled = computed<{ key: string; ready: boolean }>((held) => {
    const key = threadKey(thread());
    return held?.key === key && held.ready ? held : { key, ready: loaded() };
  });
  const animate = calmUntil(settled);
  const target = computed(() => plan()?.at ?? "");
  at.set(untracked(target));
  const wait = pending();
  const shifting = moment<true>(SHIFT_MS);
  const move = (next: string) => {
    at.set(next);
    if (animate() && inputAge() > SHIFT_MS) shifting.show(true);
  };
  const resuming = () => isResuming(thread().envId) || (settled().ready && controls.git.loading());
  watch(computed(() => resuming() ? null : target()), (next) => {
    wait.cancel();
    if (next === null || next === at()) return;
    if (!animate()) return move(next);
    if (at() === gitSlot && adopted(controls)) move("");
    if (next !== at()) wait.after(STABLE_MS, () => move(next));
  });
  const shown = computed<{ owner: string; plan: Plan | null }>((before) => {
    const owner = threadKey(thread());
    const current = plan();
    const kept = before?.owner === owner && before.plan?.at === at() ? before.plan : null;
    if (kept && resuming()) return { owner, plan: kept };
    return { owner, plan: (current?.at ?? "") === at() ? current : kept };
  });
  const held = () => shown().plan;
  return {
    lead,
    animate,
    held,
    shifting: () => shifting.value() === true,
    faceAt: (slot: string): DrawerFace | undefined => {
      const current = held();
      if (current?.at !== slot) return undefined;
      return resuming() ? { ...current.face, disabled: true, steady: true } : current.face;
    },
  };
}

export type NextStep = ReturnType<typeof createNextStep>;
