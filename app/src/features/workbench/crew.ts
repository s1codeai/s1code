import { t } from "nsh/i18n";
import type { DelegationStatus, ThreadStatus, ThreadView } from "../../store/types";
import type { Tone } from "../../ui/styles";

export type CrewState = "running" | "waiting" | "failed" | "done" | "stopped" | "idle";

const CREW_ORDER: CrewState[] = ["waiting", "running", "failed", "done", "stopped", "idle"];

type CrewLook = { dot: string; tone: Tone; label: () => string; count: (count: number) => string };

export const crewLooks: Record<CrewState, CrewLook> = {
  running: { dot: "bg-focus", tone: "2", label: () => t("crew.state.running"), count: (count) => t("crew.count.running", { count }) },
  waiting: { dot: "bg-warning", tone: "warning", label: () => t("crew.state.waiting"), count: (count) => t("crew.count.waiting", { count }) },
  failed: { dot: "bg-destructive", tone: "destructive", label: () => t("crew.state.failed"), count: (count) => t("crew.count.failed", { count }) },
  done: { dot: "bg-success", tone: "4", label: () => t("crew.state.done"), count: (count) => t("crew.count.done", { count }) },
  stopped: { dot: "bg-fg-4", tone: "4", label: () => t("crew.state.stopped"), count: (count) => t("crew.count.stopped", { count }) },
  idle: { dot: "bg-dot", tone: "4", label: () => t("crew.state.idle"), count: (count) => t("crew.count.idle", { count }) },
};

const delegationStates: Record<DelegationStatus, CrewState> = {
  completed: "done",
  failed: "failed",
  interrupted: "failed",
  cancelled: "stopped",
  waiting: "waiting",
  queued: "running",
  starting: "running",
  running: "running",
};

const threadStates: Record<ThreadStatus, CrewState> = {
  completed: "done",
  failed: "failed",
  interrupted: "failed",
  cancelled: "stopped",
  idle: "idle",
  running: "idle",
  waitingApproval: "idle",
};

export type CrewRow = { thread: ThreadView; depth: number; rails: boolean[]; last: boolean };

export function crewState(thread: ThreadView, waiting: boolean): CrewState {
  if (waiting || thread.status === "waitingApproval") return "waiting";
  if (thread.busy || thread.status === "running") return "running";
  const delegated = thread.delegationResult?.status;
  return delegated ? delegationStates[delegated] : threadStates[thread.status];
}

function isCrewMember(thread: ThreadView, parent: ThreadView): boolean {
  return thread.parentThreadId === parent.threadId && thread.envId === parent.envId && !thread.archived && thread.creationSource !== "sideChat";
}

export function crewRows(root: ThreadView, all: ThreadView[]): CrewRow[] {
  const rows: CrewRow[] = [];
  const seen = new Set<string>([root.threadId]);
  const walk = (parent: ThreadView, depth: number, rails: boolean[]) => {
    const children = all
      .filter((candidate) => isCrewMember(candidate, parent) && !seen.has(candidate.threadId))
      .sort((a, b) => a.createdAt - b.createdAt);
    children.forEach((child, index) => {
      seen.add(child.threadId);
      const last = index === children.length - 1;
      rows.push({ thread: child, depth, rails, last });
      walk(child, depth + 1, [...rails, !last]);
    });
  };
  walk(root, 0, []);
  return rows;
}

export function crewCounts(states: CrewState[]): { state: CrewState; count: number }[] {
  return CREW_ORDER.map((state) => ({ state, count: states.filter((value) => value === state).length })).filter((entry) => entry.count > 0);
}

export function crewDuration(thread: ThreadView): number | undefined {
  const result = thread.delegationResult;
  if (!result) return undefined;
  return Math.max(0, result.completedAt - thread.createdAt);
}
