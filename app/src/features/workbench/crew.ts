import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { ApprovalView, DelegationStatus, ThreadStatus, ThreadView } from "../../store/types";
import type { Tone } from "../../ui/styles";

export type CrewState = "waiting" | "blocked" | "queued" | "starting" | "running" | "failed" | "interrupted" | "done" | "stopped" | "idle";

const CREW_ORDER: CrewState[] = ["waiting", "failed", "interrupted", "blocked", "running", "starting", "queued", "done", "stopped", "idle"];

type CrewLook = { dot: string; tone: Tone; label: () => string; count: (count: number) => string };

const countLabel = (count: number, status: string) => t("delegation.statusCount", { count, status });

export const crewLooks: Record<CrewState, CrewLook> = {
  running: { dot: "bg-focus", tone: "focus", label: () => t("crew.state.running"), count: (count) => t("crew.count.running", { count }) },
  waiting: { dot: "bg-warning", tone: "warning", label: () => t("crew.state.waiting"), count: (count) => tn("crew.count.waiting", count) },
  blocked: { dot: "bg-fg-4", tone: "3", label: () => t("state.waiting"), count: (count) => countLabel(count, t("delegation.waiting")) },
  queued: { dot: "bg-fg-4", tone: "3", label: () => t("crew.state.queued"), count: (count) => countLabel(count, t("delegation.queued")) },
  starting: { dot: "bg-focus", tone: "focus", label: () => t("crew.state.starting"), count: (count) => countLabel(count, t("delegation.starting")) },
  failed: { dot: "bg-destructive", tone: "destructive", label: () => t("crew.state.failed"), count: (count) => t("crew.count.failed", { count }) },
  interrupted: { dot: "bg-destructive", tone: "destructive", label: () => t("crew.state.interrupted"), count: (count) => countLabel(count, t("delegation.interrupted")) },
  done: { dot: "bg-success", tone: "success", label: () => t("crew.state.done"), count: (count) => t("crew.count.done", { count }) },
  stopped: { dot: "bg-fg-4", tone: "3", label: () => t("crew.state.stopped"), count: (count) => t("crew.count.stopped", { count }) },
  idle: { dot: "bg-dot", tone: "3", label: () => t("crew.state.idle"), count: (count) => t("crew.count.idle", { count }) },
};

const delegationStates: Record<DelegationStatus, CrewState> = {
  completed: "done",
  failed: "failed",
  interrupted: "interrupted",
  cancelled: "stopped",
  waiting: "blocked",
  queued: "queued",
  starting: "starting",
  running: "running",
};

const threadStates: Record<ThreadStatus, CrewState> = {
  completed: "done",
  failed: "failed",
  interrupted: "interrupted",
  cancelled: "stopped",
  idle: "idle",
  running: "running",
  waitingApproval: "blocked",
};

export type CrewRow = { thread: ThreadView; depth: number; rails: boolean[]; last: boolean; progress?: string };
export type CrewMember = CrewRow & {
  state: CrewState;
  branches: boolean;
  requests: number;
  approval?: ApprovalView;
  online: boolean;
};

export function crewState(thread: ThreadView, waiting: boolean): CrewState {
  if (waiting) return "waiting";
  if (thread.status === "waitingApproval") return "blocked";
  if (thread.busy || thread.status === "running") return "running";
  const delegated = thread.delegationResult?.status;
  return delegated ? delegationStates[delegated] : threadStates[thread.status];
}

export function crewRows(root: ThreadView, all: ThreadView[]): CrewRow[] {
  const children = new Map<string, ThreadView[]>();
  const progress = new Map<string, string>();
  for (const child of all) {
    if (child.envId !== root.envId) continue;
    for (const work of child.background ?? []) {
      if (work.childThreadId && work.progress) progress.set(work.childThreadId, work.progress);
    }
    const parent = child.parentThreadId;
    if (!parent || child.creationSource === "sideChat") continue;
    const siblings = children.get(parent);
    if (siblings) siblings.push(child);
    else children.set(parent, [child]);
  }
  const rows: CrewRow[] = [];
  const seen = new Set<string>([root.threadId]);
  function visible(parent: ThreadView): ThreadView[] {
    const result: ThreadView[] = [];
    for (const child of children.get(parent.threadId) ?? []) {
      if (seen.has(child.threadId)) continue;
      seen.add(child.threadId);
      if (child.archived) result.push(...visible(child));
      else result.push(child);
    }
    return result;
  }
  const walk = (parent: ThreadView, rails: boolean[]) => {
    const direct = visible(parent).sort((a, b) => a.createdAt - b.createdAt);
    direct.forEach((child, index) => {
      const last = index === direct.length - 1;
      rows.push({ thread: child, depth: rails.length, rails, last, progress: progress.get(child.threadId) });
      walk(child, [...rails, !last]);
    });
  };
  walk(root, []);
  return rows;
}

export function crewMembers(root: ThreadView, all: ThreadView[], approvals: ApprovalView[], online: boolean): CrewMember[] {
  const rows = crewRows(root, all);
  const live = online && !root.archived;
  const pending = new Map<string, Map<string, ApprovalView>>();
  if (live) {
    for (const approval of approvals) {
      if (approval.envId !== root.envId) continue;
      const requests = pending.get(approval.threadId) ?? new Map<string, ApprovalView>();
      requests.set(approval.requestId, approval);
      pending.set(approval.threadId, requests);
    }
  }
  return rows.map((row, index) => {
    const permissions = pending.get(row.thread.threadId);
    const approval = permissions?.values().next().value;
    const request = live ? row.thread.pendingRequest : undefined;
    const requests = Math.max(permissions?.size ?? 0, Number(request === "approval")) + Number(request === "question");
    return {
      ...row, approval, requests, online: live, state: crewState(row.thread, requests > 0 || (live && row.thread.waitingOnUser)),
      branches: (rows[index + 1]?.depth ?? -1) > row.depth,
    };
  });
}

export function crewSummary(members: CrewMember[]) {
  return {
    count: members.length,
    waiting: members.reduce((total, member) => total + member.requests, 0),
    failed: members.some((member) => member.online && (member.state === "failed" || member.state === "interrupted")),
    running: members.some((member) => member.online && (member.state === "running" || member.state === "starting" || member.state === "queued")),
  };
}

export function featuredMember(members: CrewMember[]) {
  return members.reduce<CrewMember | undefined>((best, member) => {
    if (!best) return member;
    const priority = CREW_ORDER.indexOf(member.state) - CREW_ORDER.indexOf(best.state);
    if (priority === 0 && member.thread.updatedAt > best.thread.updatedAt) return member;
    return priority < 0 ? member : best;
  }, undefined);
}

export function byUrgency(members: CrewMember[]) {
  return [...members].sort((a, b) => CREW_ORDER.indexOf(a.state) - CREW_ORDER.indexOf(b.state) || b.thread.updatedAt - a.thread.updatedAt);
}

export function showCrewGraph(members: CrewMember[]) {
  return members.length >= 2 && members.length <= 3 && members.every((member) => member.depth === 0);
}

export function crewCounts(states: CrewState[]): { state: CrewState; count: number }[] {
  return CREW_ORDER.map((state) => ({ state, count: states.filter((value) => value === state).length })).filter((entry) => entry.count > 0);
}

export function crewDuration(thread: ThreadView): number | undefined {
  const result = thread.delegationResult;
  if (!result) return undefined;
  return Math.max(0, result.completedAt - thread.createdAt);
}
