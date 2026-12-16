import { Notifications } from "nsh";
import { t } from "nsh/i18n";
import { prefs } from "../settings/prefs";
import { approvals, onApprovalsChanged, onThreadsChanged, settingsIn, threadKey, threadOf, threads } from "../../store/session";
import { mainFeed, sideFeed } from "../../store/feed";
import { openThread } from "../../store/selection";
import { onDeliveryFailure } from "../../store/threads";
import type { ApprovalView, ThreadStatus, ThreadView } from "../../store/types";
import { approvalSubject } from "../composer/approvalText";
import { agentName } from "../../shared/names";
import { failureText } from "../../shared/failures";
import { watchReviewGuides } from "../../store/reviewGuides";
import { showToast } from "../../ui/Toast";
import { guideKey, shownGuide } from "../forge/guide/writer";
import { requestedPullRequest } from "../forge/targets";
import { selectSection } from "../workbench/pullRequestStatus";
import { openForgePage } from "./navigation";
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

export function watchDeliveryFailures(reveal: () => void) {
  onDeliveryFailure(({ envId, threadId, result }) => {
    if ([mainFeed, sideFeed].some((feed) => feed.envId() === envId && feed.threadId() === threadId)) return;
    showToast(() => failureText(result.code, result.detail), {
      tone: "error",
      key: `delivery:${envId}/${threadId}`,
      detail: () => threadOf(threadId, envId)?.title ?? "",
      action: {
        label: () => t("link.openChat"),
        onPress: () => {
          reveal();
          openThread(threadId, envId);
        },
      },
    });
  });
}

const unsettled = (thread: ThreadView) => thread.busy || thread.backgroundWaiting;

export function finishedThreads(previous: ThreadView[], next: ThreadView[]): ThreadView[] {
  const pending = new Set(previous.filter(unsettled).map(threadKey));
  return next.filter(
    (thread) =>
      pending.has(threadKey(thread)) &&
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

export function watchGuideNotifications(reveal: () => void, desktop: boolean) {
  const actions = new Map<string, () => void>();
  watchReviewGuides((run) => {
    const target = run.target;
    const key = guideKey(target);
    const enabled = () => settingsIn(target.envId).reviewGuidesEnabled;
    if (!enabled() || (windowFocused() && shownGuide() === key)) return;
    const success = run.status === "ready";
    const title = () => success ? t("guide.ready") : t("guide.failed");
    const body = () => t("forge.crumb", { repository: target.repository, key: t("pr.number", { number: target.number }) });
    const id = `guide:${key}`;
    const open = () => {
      reveal();
      if (enabled()) selectSection(key, "guide");
      requestedPullRequest.set({ url: `https://${target.host}/${target.repository}/pull/${target.number}`, guideTarget: target });
      openForgePage("pullRequests");
    };
    const toast = () => showToast(title, { key: id, tone: success ? "success" : "error", detail: body,
      action: { label: () => t("guide.open"), onPress: open } });
    if (!desktop || windowFocused() || !prefs().notifyDone) return toast();
    void permitted().then(async (ok) => {
      if (!ok) return toast();
      actions.set(id, open);
      try {
        await Notifications.show({ id, title: title(), body: body() });
      } catch {
        actions.delete(id);
        toast();
      }
    });
  });
  if (desktop) Notifications.on("press", ({ id }) => {
    actions.get(id)?.();
    actions.delete(id);
  });
}
