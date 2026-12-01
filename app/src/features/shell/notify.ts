import { Notifications } from "nsh";
import { t } from "nsh/i18n";
import { prefs } from "../settings/prefs";
import {
  agents,
  approvals,
  onApprovalsChanged,
  onThreadsChanged,
  openThread,
  threads,
  type ApprovalView,
  type ThreadView,
} from "../../store/client";

const prefix = "approval:";
const donePrefix = "done:";
const finished = new Set(["completed", "failed"]);
const working = new Set(["running", "waiting_approval"]);
let focused = true;
let allowed: boolean | null = null;

export function setWindowFocused(value: boolean) {
  focused = value;
}

async function permitted(): Promise<boolean> {
  if (allowed !== null) return allowed;
  try {
    let state = await Notifications.permission();
    if (state === "default") state = await Notifications.requestPermission();
    allowed = state === "granted";
  } catch {
    allowed = false;
  }
  return allowed;
}

function describe(approval: ApprovalView): { title: string; body: string } {
  const thread = threads().find((candidate) => candidate.threadId === approval.threadId);
  const subject = approval.command ?? approval.path ?? approval.title ?? approval.action;
  return {
    title: t("notify.approval", { agent: thread?.agentId ?? "" }),
    body: thread?.title ? `${thread.title} · ${subject}` : subject,
  };
}

export function watchApprovals(reveal: () => void) {
  onApprovalsChanged((added, removed) => {
    for (const id of removed) Notifications.close(`${prefix}${id}`).catch(() => {});
    if (focused || added.length === 0 || !prefs().notifyApproval) return;
    void permitted().then((ok) => {
      if (!ok) return;
      for (const approval of added) {
        const { title, body } = describe(approval);
        Notifications.show({ id: `${prefix}${approval.requestId}`, title, body }).catch(() => {});
      }
    });
  });
  try {
    Notifications.on("press", (press) => {
      if (!press.id.startsWith(prefix)) return;
      reveal();
      const approval = approvals().find((candidate) => `${prefix}${candidate.requestId}` === press.id);
      if (approval) openThread(approval.threadId, approval.envId);
    });
  } catch {
    return;
  }
}

function agentName(thread: ThreadView): string {
  return agents().find((agent) => agent.agentId === thread.agentId)?.name ?? thread.agentId;
}

export function finishedThreads(previous: ThreadView[], next: ThreadView[]): ThreadView[] {
  const before = new Map(previous.map((thread) => [thread.threadId, thread.status]));
  return next.filter((thread) => {
    const was = before.get(thread.threadId);
    return was !== undefined && working.has(was) && finished.has(thread.status) && !thread.parentThreadId;
  });
}

export function watchFinished(reveal: () => void) {
  onThreadsChanged((previous, next) => {
    if (focused || !prefs().notifyDone) return;
    const done = finishedThreads(previous, next);
    if (done.length === 0) return;
    void permitted().then((ok) => {
      if (!ok) return;
      for (const thread of done) {
        const agent = agentName(thread);
        const title = thread.status === "failed" ? t("notify.failed", { agent }) : t("notify.done", { agent });
        Notifications.show({ id: `${donePrefix}${thread.threadId}`, title, body: thread.title }).catch(() => {});
      }
    });
  });
  try {
    Notifications.on("press", (press) => {
      if (!press.id.startsWith(donePrefix)) return;
      reveal();
      openThread(press.id.slice(donePrefix.length));
    });
  } catch {
    return;
  }
}
