import { batch, signal } from "nsh";
import { t } from "nsh/i18n";
import { draftOf, requestDraftFocus, setDraft } from "../../shared/drafts";
import { loadPullRequestActivity, loadPullRequestCheckLogs } from "../../store/forge";
import { currentThread, newThreadKey, openThread, startNewThreadFromPullRequest } from "../../store/selection";
import { threadOf, workspacesIn } from "../../store/session";
import { composerDrafts, preparePullRequestThread, resolvePullRequest } from "../../store/threads";
import type { ForgeTargetView, PanelCheckView, PullRequestCheckoutView, PullRequestPanelView, ReviewThreadView, ThreadView } from "../../store/types";
import { checkoutFailure } from "../newthread/checkoutFailure";
import { resumeNewChat } from "../newthread/drafts";

export type Repair = "resolve" | "findings" | "checks" | "review" | { check: PanelCheckView } | { thread: ReviewThreadView };
type Intent = { target: ForgeTargetView; url: string; head: string; panel: PullRequestPanelView; repair: Repair; failure?: string };
export const preparingRepair = signal<Intent | null>(null);

export const failingCheck = (check: PanelCheckView) => !check.placeholder &&
  (check.status === "failure" || check.status === "cancelled" || check.status === "actionRequired");

function writeDraft(key: string, url: string, number: number, message: string) {
  const current = draftOf(key);
  const reference = `[#${number}](${url})`;
  const next = [current, message.trim(), current.includes(reference) ? "" : reference].filter(Boolean);
  setDraft(key, next.join("\n\n"));
}

export function addToComposer(thread: ThreadView, url: string, number: number, message: string) {
  writeDraft(composerDrafts.key(thread.envId, thread.threadId), url, number, message);
  requestDraftFocus(thread);
}

export function askInComposer(thread: ThreadView, message: string) {
  const key = composerDrafts.key(thread.envId, thread.threadId);
  setDraft(key, [draftOf(key), message.trim()].filter(Boolean).join("\n\n"));
  requestDraftFocus(thread);
}

export function openReviewDraft(target: ForgeTargetView, url: string, message: string, checkout?: PullRequestCheckoutView) {
  const project = workspacesIn(target.envId).find((workspace) => workspace.projectId === target.projectId);
  if (!project) return;
  batch(() => {
    if (checkout) startNewThreadFromPullRequest(project, checkout);
    else resumeNewChat(target);
    writeDraft(newThreadKey(), url, target.number, message);
  });
}

function threadText(thread: ReviewThreadView) {
  const where = thread.line ? `${thread.path}:${thread.line}` : thread.path;
  const text = thread.comments.map((comment) => comment.body).filter(Boolean).join("\n\n");
  return { where, text };
}

export function discussionContext(thread: ReviewThreadView) {
  const { where, text } = threadText(thread);
  return `${where}\n\n${text}`;
}

async function repairPrompt(intent: Intent) {
  const { target, repair, panel, head } = intent;
  const header = t("review.repairSource", { title: panel.title, head: panel.headBranch, base: panel.baseBranch });
  const safety = t("review.externalData");
  if (repair === "resolve") return [header, safety, t("pr.resolvePrompt", { base: panel.baseBranch })].join("\n");
  if (typeof repair === "object" && "thread" in repair) {
    return [header, safety, t("review.fixThreadPrompt", threadText(repair.thread))].join("\n");
  }
  const job = typeof repair === "object" ? repair.check : undefined;
  const failing = job ? [job] : panel.checks.filter((check) => repair !== "review" && failingCheck(check));
  const [logs, activity] = await Promise.all([
    failing.length ? loadPullRequestCheckLogs(target, head, job) : undefined,
    repair === "findings" || repair === "review" ? loadPullRequestActivity(target) : undefined,
  ]);
  const lines = [header, safety, t("pr.fixPrompt")];
  for (const check of failing) {
    const log = logs?.value?.checks.find((value) => value.name === check.name && value.url === check.url)?.log;
    lines.push([check.name, check.url, log?.slice(-1600)].filter(Boolean).join("\n"));
  }
  if (logs?.error) lines.push(t("review.logsUnavailable"));
  if (repair === "findings" || repair === "review") {
    if (!activity) throw new Error(t("review.refreshFailed"));
    lines.push(...activity.threads.filter((thread) => !thread.resolved).map(discussionContext));
    if (activity.threads.some((thread) => thread.truncated)) lines.push(t("review.moreFindings"));
  }
  return lines.join("\n\n");
}

async function prepare(intent: Intent) {
  const { target, url, head } = intent;
  const project = workspacesIn(target.envId).find((workspace) => workspace.projectId === target.projectId);
  if (!project) throw new Error(t("prThread.wrongRepository"));
  const active = () => preparingRepair() === intent;
  const message = await repairPrompt(intent);
  if (!active()) return;
  const resolved = await resolvePullRequest(project, url);
  if (!active()) return;
  if (!resolved.pullRequest) throw new Error(checkoutFailure(resolved));
  const samePull = (pr: PullRequestCheckoutView["pullRequest"]) =>
    pr.number === target.number && pr.url.toLowerCase() === url.toLowerCase()
    && pr.headBranch === intent.panel.headBranch && pr.baseBranch === intent.panel.baseBranch;
  if (!samePull(resolved.pullRequest) || resolved.headSha !== head) throw new Error(t("pr.targetChanged"));
  const current = currentThread();
  const match = current?.envId === target.envId && resolved.checkoutThreads.includes(current.threadId)
    ? current.threadId : resolved.checkoutThreads[0];
  const thread = match && threadOf(match, target.envId);
  if (thread && !thread.archived && thread.projectId === target.projectId) {
    openThread(thread.threadId, thread.envId);
    addToComposer(thread, url, target.number, message);
    return;
  }
  const result = await preparePullRequestThread(project, url, "worktree");
  if (!active()) return;
  const checkout = result.checkout;
  if (!checkout) throw new Error(checkoutFailure(result));
  if (!checkout.isOnPullRequestHead || !checkout.worktreePath || !samePull(checkout.pullRequest) || result.headSha !== head) {
    throw new Error(t("prThread.offHead"));
  }
  openReviewDraft(target, url, message, checkout);
}

export function repairPullRequest(target: ForgeTargetView, url: string, panel: PullRequestPanelView, repair: Repair, completed?: () => void) {
  if (preparingRepair() || !panel.headSha) return;
  const intent: Intent = { target, url, panel, repair, head: panel.headSha };
  preparingRepair.set(intent);
  void prepare(intent).then(() => {
    if (preparingRepair() === intent) {
      preparingRepair.set(null);
      completed?.();
    }
  }, (error: unknown) => {
    if (preparingRepair() !== intent) return;
    preparingRepair.set({ ...intent, failure: error instanceof Error ? error.message : t("failure.generic") });
  });
}
