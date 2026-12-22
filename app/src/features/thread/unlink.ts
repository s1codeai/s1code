import { t } from "nsh/i18n";
import { linkIssue, linkPullRequest, unlinkIssue, unlinkPullRequest, watchPullRequest } from "../../store/threads";
import type { ActionResult, PullRequestView, ThreadIssueView, ThreadRef } from "../../store/types";
import { pressedSlot } from "../../ui/failure";
import { report, reportAsync } from "../../shared/feedback";
import { issueError } from "./Issues";
import { offerUndo } from "../../shared/notices";

function offerRelink(item: string, undo: () => void) {
  offerUndo({
    key: "unlink",
    icon: "trash",
    text: (count) => count > 1 ? t("notice.unlinked.many", { count }) : t("notice.unlinked.one", { item }),
    undo,
  });
}

async function relinkPull(thread: ThreadRef, pr: PullRequestView): Promise<ActionResult> {
  const linked = await linkPullRequest(thread, pr.url);
  return linked.ok && pr.watching ? watchPullRequest(thread, pr, true) : linked;
}

export function unlinkPullWithUndo(thread: ThreadRef, pr: PullRequestView): Promise<void> {
  return reportAsync(unlinkPullRequest(thread, pr).then((result) => {
    if (result.ok) offerRelink(t("pr.number", { number: pr.number }), () => void reportAsync(relinkPull(thread, pr)));
    return result;
  }));
}

export async function unlinkIssueWithUndo(thread: ThreadRef, issue: ThreadIssueView): Promise<void> {
  const attempt = async (run: () => ReturnType<typeof unlinkIssue>) => {
    const slot = pressedSlot();
    const { error } = await run().catch(() => ({ error: "failed" as const }));
    if (error) report({ ok: false }, () => issueError(error), slot);
    return !error;
  };
  if (await attempt(() => unlinkIssue(thread, issue))) {
    offerRelink(issue.displayKey, () => void attempt(() => linkIssue(thread, issue.url)));
  }
}
