import { Notifications } from "nsh";
import { t } from "nsh/i18n";
import { prefs } from "../settings/prefs";
import { approvals, onApprovalsChanged, onThreadsChanged, threads } from "../../store/session";
import { openThread } from "../../store/selection";
import type { ApprovalView, ThreadStatus, ThreadView } from "../../store/types";
import { approvalSubject } from "../composer/approvalText";
import { agentName } from "../../shared/names";
import { windowFocused } from "../../lib/windowFocus";

const prefix = "approval:";
const donePrefix = "done:";
const finished: ReadonlySet<ThreadStatus> = new Set(["completed", "failed"]);
let allowed: boolean | null = null;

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
  const subject = approvalSubject(approval);
  return {
    title: t("notify.approval", { agent: thread ? agentName(thread.agentId, thread.envId) : "" }),
    body: thread?.title ? t("notify.approvalBody", { thread: thread.title, subject }) : subject,
  };
}

export function watchApprovals(reveal: () => void) {
  onApprovalsChanged((added, removed) => {
    for (const id of removed) Notifications.close(`${prefix}${id}`).catch(() => {});
    if (windowFocused() || added.length === 0 || !prefs().notifyApproval) return;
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

const unsettled = (thread: ThreadView) => thread.busy || thread.backgroundWaiting;

export function finishedThreads(previous: ThreadView[], next: ThreadView[]): ThreadView[] {
  const pending = new Set(previous.filter(unsettled).map((thread) => thread.threadId));
  return next.filter(
    (thread) =>
      pending.has(thread.threadId) &&
      finished.has(thread.status) &&
      (thread.status === "failed" || !thread.backgroundWaiting) &&
      !thread.parentThreadId,
  );
}

export function watchFinished(reveal: () => void) {
  onThreadsChanged((previous, next) => {
    if (windowFocused() || !prefs().notifyDone) return;
    const done = finishedThreads(previous, next);
    if (done.length === 0) return;
    void permitted().then((ok) => {
      if (!ok) return;
      for (const thread of done) {
        const agent = agentName(thread.agentId, thread.envId);
        const title = thread.status === "failed" ? t("notify.failed", { agent }) : t("notify.done", { agent });
        Notifications.show({ id: `${donePrefix}${thread.envId}/${thread.threadId}`, title, body: thread.title }).catch(() => {});
      }
    });
  });
  try {
    Notifications.on("press", (press) => {
      if (!press.id.startsWith(donePrefix)) return;
      const [envId, threadId] = press.id.slice(donePrefix.length).split("/", 2);
      if (!envId || !threadId) return;
      reveal();
      openThread(threadId, envId);
    });
  } catch {
    return;
  }
}
