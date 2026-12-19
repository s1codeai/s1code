import { computed, signal, type Accessor } from "nsh";
import { t } from "nsh/i18n";
import { moment, sustained, task, watch } from "../../lib/reactive";
import { connectionDetail } from "../../shared/connection";
import { dismissDraftsProblem, draftsProblem, type DraftsProblem } from "../../shared/drafts";
import { failureText } from "../../shared/failures";
import { environmentName } from "../../shared/names";
import { activeSideChat, openSideChat } from "../../shared/panes";
import { allThreads, approvalsFor, descendantsOf, environmentOf, hasApproval, isInterrupted, isOnline } from "../../store/session";
import { recovering } from "../../store/recovery";
import type { ThreadView, UpdateProgress, WorktreeRecovery } from "../../store/types";
import { updateMachine, updates } from "../../store/updates";
import { restoreWorktree } from "../../store/worktrees";
import { DONE_MS, type NoticeChip } from "../../ui/NoticeChips";
import { canRetry, retry } from "../environments/actions";
import { updateAction } from "../updates/actions";
import { progressText, updateFailure, updateMachineName } from "../updates/presentation";
import { ROUTINE_DELAY_MS } from "../thread/DeliveryLine";
import { worktreeMessages } from "../thread/WorktreeSetup";
import { isSideChat } from "../workbench/actions";
import { canOpenBranchPicker, switchBranch } from "../workbench/BranchPicker";

type Problem = () => string;

function attempt(identity: () => unknown, run: () => Promise<Problem | null>) {
  const problem = signal<Problem | null>(null);
  const done = moment<true>(DONE_MS);
  watch(identity, () => {
    problem.set(null);
    done.clear();
  });
  const start = task(async () => {
    const owner = identity();
    problem.set(null);
    const found = await run();
    if (owner !== identity()) return;
    problem.set(found);
    if (!found) done.show(true);
  });
  return { start: () => void start(), busy: start.busy, problem: () => problem(), done: () => done.value() === true };
}

const clause = (text: string) => text.replace(/[.。…]+$/, "");

function environmentChip(envId: () => string | undefined, identity: () => unknown, testID: string): Accessor<NoticeChip | undefined> {
  const back = moment<string>(DONE_MS);
  const down = computed(() => {
    const id = envId();
    if (id === undefined || !isInterrupted(id)) return false;
    const connection = environmentOf(id)?.connection;
    return connection === undefined || !recovering[connection];
  });
  let last = { identity: identity(), down: down() };
  watch(() => ({ identity: identity(), down: down() }), (next) => {
    if (next.identity !== last.identity || next.down) back.clear();
    else if (last.down && isOnline(envId() ?? "")) back.show(t("env.back"));
    last = next;
  });
  return () => {
    const id = envId();
    const text = back.value();
    if (text) return { id: "environment", state: "done", label: text, testID };
    if (!id || !down()) return undefined;
    const env = environmentOf(id);
    const name = environmentName(env, id);
    return {
      id: "environment",
      state: "warning",
      icon: "alert-circle",
      label: t("env.offline", { name }),
      tip: t("env.notice", { name, state: clause(connectionDetail(env)) }),
      testID,
      onPress: env && canRetry(env) ? () => retry(env) : undefined,
    };
  };
}

const updating: Record<UpdateProgress, boolean> = {
  agents: false, waiting: false, ready: false, downloading: true, restarting: true, done: false, failed: false,
};

const dismissedFailures = signal<ReadonlySet<string>>(new Set());

export function machineChip(envId: () => string | undefined, identity: () => unknown, testID: string): Accessor<NoticeChip | undefined> {
  const connection = environmentChip(envId, identity, testID);
  const machine = () => {
    const id = envId();
    return id ? updateMachine(id) : undefined;
  };
  const name = () => {
    const current = machine();
    return current ? updateMachineName(current.envId, current.label) : "";
  };
  const updated = moment<string>(DONE_MS);
  let last = { identity: identity(), progress: machine()?.progress ?? undefined };
  watch(() => ({ identity: identity(), progress: machine()?.progress ?? undefined }), (next) => {
    if (next.identity !== last.identity) updated.clear();
    else if (last.progress && updating[last.progress] && (!next.progress || next.progress === "done")) {
      updated.show(t("updates.composerDone", { machine: name() }));
    }
    last = next;
  });
  const failureKey = () => `${updates().run?.id ?? 0}:${envId() ?? ""}`;
  const failure = () => {
    const current = machine();
    if (current?.progress !== "failed" || dismissedFailures().has(failureKey())) return undefined;
    return current.failure ? updateFailure(current.failure) : progressText("failed");
  };
  const failed = (reason: string): NoticeChip => {
    const key = failureKey();
    const retryRun = machine()?.failure && updates().run?.failed ? updateAction().press : undefined;
    return {
      id: "machine",
      state: "failed",
      label: t("updates.composer", { machine: name(), status: progressText("failed") }),
      tip: reason,
      testID,
      onPress: retryRun,
      dismiss: { label: t("updates.dismiss"), onPress: () => dismissedFailures.set(new Set([...dismissedFailures(), key])) },
    };
  };
  return () => {
    const current = machine();
    if (current?.progress && updating[current.progress]) {
      return {
        id: "machine",
        state: "busy",
        label: t("updates.composer", { machine: name(), status: progressText(current.progress) }),
        note: current.progress === "downloading" && current.percent != null ? `${Math.round(current.percent)}%` : undefined,
        testID,
      };
    }
    const link = connection();
    const reason = failure();
    if (link && link.state !== "done") {
      return { ...link, id: "machine", tip: reason ? `${link.tip ?? ""} ${t("updates.lastFailed", { reason: clause(reason) })}`.trim() : link.tip };
    }
    const done = updated.value();
    if (done) return { id: "machine", state: "done", label: done, testID };
    if (link) return { ...link, id: "machine" };
    return reason ? failed(reason) : undefined;
  };
}

const draftProblems: Record<DraftsProblem, { label: () => string; tip: () => string }> = {
  unavailable: { label: () => t("composer.draftsUnavailable"), tip: () => t("composer.draftsPaused") },
  partial: { label: () => t("composer.draftsPartial"), tip: () => t("composer.draftsKept") },
  saveFailed: { label: () => t("composer.draftSaveFailed"), tip: () => t("composer.draftSaveRetry") },
};

export function draftsChip(testID: string): NoticeChip | undefined {
  const problem = draftsProblem();
  if (!problem) return undefined;
  const text = draftProblems[problem];
  return {
    id: "drafts",
    state: "warning",
    icon: "alert-circle",
    label: text.label(),
    tip: text.tip(),
    testID,
    dismiss: problem === "partial" ? { label: t("common.close"), onPress: dismissDraftsProblem } : undefined,
  };
}

const repairable: Record<WorktreeRecovery, boolean> = {
  missing: false, restoring: false, restorable: false, branchInUse: true, failed: true,
};

export function worktreeChip(thread: () => ThreadView | undefined, identity: () => unknown, testID: string): Accessor<NoticeChip | undefined> {
  const status = () => thread()?.worktreeSetup ? undefined : thread()?.worktreeRecovery;
  const restoring = sustained(() => status() === "restoring", ROUTINE_DELAY_MS);
  const repair = attempt(identity, async () => {
    const current = thread();
    if (!current) return null;
    const outcome = await restoreWorktree(current).catch(() => ({ ok: false, code: null, detail: null }));
    return outcome.ok ? null : () => failureText(outcome.code, outcome.detail);
  });
  return () => {
    const base = { id: "worktree", icon: "worktree", testID } as const;
    const current = status();
    if (repair.busy() || restoring()) return { ...base, state: "busy", label: t("worktree.restoring") };
    if (!current || current === "restorable") {
      return repair.done() ? { ...base, state: "done", label: t("worktree.restored") } : undefined;
    }
    if (current === "restoring") return undefined;
    if (!repairable[current]) return { ...base, state: "warning", label: t("worktree.missing"), tip: worktreeMessages[current]() };
    const problem = repair.problem();
    return {
      ...base,
      state: problem ? "failed" : "warning",
      label: t("thread.restoreWorktree"),
      tip: current === "branchInUse" ? worktreeMessages[current]() : problem?.() ?? worktreeMessages[current](),
      disabled: thread()?.busy === true,
      onPress: repair.start,
    };
  };
}

export function branchChip(thread: () => ThreadView | undefined, identity: () => unknown, draft: () => string, testID: string): Accessor<NoticeChip | undefined> {
  const revealed = signal("");
  const target = signal("");
  const drift = () => thread()?.branchDrift;
  const key = () => {
    const value = drift();
    return value ? JSON.stringify([thread()?.threadId, value.previous, value.current]) : "";
  };
  watch(() => [key(), draft().trim()] as const, ([value, text]) => {
    if (value && text) revealed.set(value);
    else if (revealed() !== value) revealed.set("");
  });
  const restore = attempt(identity, async () => {
    const current = thread();
    const previous = drift()?.previous;
    if (!current || !previous) return null;
    target.set(previous);
    return switchBranch(current, previous);
  });
  return () => {
    const base = { id: "branch", icon: "branch", testID } as const;
    if (restore.busy()) return { ...base, state: "busy", label: t("branchPicker.restoring", { branch: target() }) };
    if (restore.done()) return { ...base, state: "done", label: t("branchPicker.restored", { branch: target() }) };
    const value = drift();
    const current = thread();
    if (!value || !current || key() !== revealed()) return undefined;
    const problem = restore.problem();
    return {
      ...base,
      state: problem ? "failed" : "action",
      label: t("branchPicker.restore", { branch: value.previous }),
      tip: problem ? problem() : t("branchPicker.changed", { branch: value.previous }),
      disabled: !canOpenBranchPicker(current),
      onPress: restore.start,
    };
  };
}

export function waitingChip(thread: () => ThreadView | undefined, docked: () => boolean): { chip: Accessor<NoticeChip | undefined>; threadId: Accessor<string | undefined> } {
  const idle = sustained(() => thread()?.busy === false, ROUTINE_DELAY_MS, () => thread()?.updatedAt ?? Date.now());
  let releasedAt = 0;
  const covered = computed(docked);
  watch(covered, (now) => { if (now) return () => { releasedAt = Date.now(); }; });
  const uncovered = sustained(() => !covered(), ROUTINE_DELAY_MS, () => releasedAt);
  const child = computed(() => {
    const parent = thread();
    if (!parent || !uncovered() || parent.archived || parent.pendingRequest || parent.waitingOnUser || !isOnline(parent.envId)) return undefined;
    const open = activeSideChat()?.threadId;
    const docked = approvalsFor(parent.threadId, parent.envId)[0]?.threadId;
    return descendantsOf(parent, allThreads()).find((entry) => {
      if (entry.archived || entry.threadId === open || entry.threadId === docked) return false;
      if (hasApproval(entry) || entry.waitingOnUser) return true;
      return entry.pendingRequest === "question" && (isSideChat(entry) || idle());
    });
  });
  const chip = (): NoticeChip | undefined => {
    const entry = child();
    if (!entry) return undefined;
    const title = entry.title || (isSideChat(entry) ? t("sideChat.untitled") : t("chip.subagent"));
    return {
      id: "waiting",
      state: "reply",
      label: !hasApproval(entry) && entry.pendingRequest === "question" ? t("waiting.answer", { title }) : t("waiting.review", { title }),
      testID: "child-waiting",
      onPress: () => openSideChat(entry.threadId, entry.envId),
    };
  };
  return { chip, threadId: () => child()?.threadId };
}
