import { t } from "nsh/i18n";
import { linkIssue, linkPullRequest, unlinkIssue, unlinkPullRequest, watchPullRequest } from "../../store/threads";
import type { ActionResult, PullRequestView, ThreadIssueView, ThreadRef } from "../../store/types";
import { pressedSlot } from "../../ui/failure";
import { report, reportAsync } from "../../shared/feedback";
import { issueError } from "./Issues";
import { offerUndo } from "../../shared/notices";

function offerRelink(item: string, undo: () => void) {
  return offerUndo({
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
  const shown = { ...pr };
  const withdraw = offerRelink(t("pr.number", { number: shown.number }), () => void reportAsync(relinkPull(thread, shown)));
  return reportAsync(unlinkPullRequest(thread, shown).then((result) => {
    if (!result.ok) withdraw();
    return result;
  }));
}

export async function unlinkIssueWithUndo(thread: ThreadRef, issue: ThreadIssueView): Promise<void> {
  const shown = { ...issue };
  const attempt = async (run: () => ReturnType<typeof unlinkIssue>) => {
    const slot = pressedSlot();
    const { error } = await run().catch(() => ({ error: "failed" as const }));
    if (error) report({ ok: false }, () => issueError(error), slot);
    return !error;
  };
  const withdraw = offerRelink(shown.displayKey, () => void attempt(() => linkIssue(thread, shown.url)));
  if (!await attempt(() => unlinkIssue(thread, shown))) withdraw();
}
