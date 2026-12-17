import { computed, signal, type Accessor } from "nsh";
import { t } from "nsh/i18n";
import { moment, sustained, task, watch } from "../../lib/reactive";
import { connectionDetail } from "../../shared/connection";
import { failureText } from "../../shared/failures";
import { environmentName } from "../../shared/names";
import { activeSideChat, openSideChat } from "../../shared/panes";
import { allThreads, approvalsFor, canSend, descendantsOf, environmentOf, hasApproval, isInterrupted, isOnline, LOCAL } from "../../store/session";
import { recovering } from "../../store/recovery";
import type { ThreadView, WorktreeRecovery } from "../../store/types";
import { restoreWorktree } from "../../store/worktrees";
import { DONE_MS, type NoticeChip } from "../../ui/NoticeChips";
import { retry } from "../environments/actions";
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

export function environmentChip(envId: () => string | undefined, identity: () => unknown, testID: string): Accessor<NoticeChip | undefined> {
  const back = moment<string>(DONE_MS);
  const env = () => {
    const id = envId();
    return id ? environmentOf(id) : undefined;
  };
  const down = computed(() => {
    const id = envId();
    return id !== undefined && isInterrupted(id);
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
    const name = environmentName(env(), id);
    const words = { name, state: clause(connectionDetail(env())) };
    const connection = env()?.connection;
    const trying = connection !== undefined && recovering[connection];
    return {
      id: "environment",
      state: trying ? "busy" : "warning",
      icon: "alert-circle",
      label: trying ? t("env.reconnecting", { name }) : t("env.offline", { name }),
      tip: canSend(id) ? t("env.noticeSending", words) : t("env.notice", words),
      testID,
      disabled: connection === "connecting",
      onPress: id === LOCAL || !connection ? undefined : () => {
        const current = env();
        if (current) retry(current);
      },
    };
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
