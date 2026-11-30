import { Notifications } from "nsh";
import { t } from "nsh/i18n";
import { approvals, onApprovalsChanged, openThread, threads, type ApprovalView } from "../../store/client";

const prefix = "approval:";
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
    if (focused || added.length === 0) return;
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
