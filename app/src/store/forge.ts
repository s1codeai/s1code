import { Client } from "s1-native";
import type {
  ForgeListView, ForgeReactionView, PullRequestActivityView, ForgeFilterKind, ForgeRepositoryView, PanelCheckView, ForgeListKind, ForgeListOptions, ForgeTargetView, PullRequestPanelTab,
  IssueCommentInputView,
  IssueSetStateView,
  IssueUpdateView,
  PullRequestCommentView,
  PullRequestUpdateView,
  RequestReviewersView,
  RunActionView,
  SetFilesViewedView,
  SetLabelsView,
  SetReactionView,
  SubmitReviewView,
  ThreadReplyView,
  ThreadResolutionView,
} from "./types";

export const loadFilterCandidates = (repositories: ForgeRepositoryView[], kind: ForgeFilterKind, query: string) =>
  Client.forgeFilterCandidates(repositories, kind, query);
export const recentForgeList = (kind: ForgeListKind, key: string) => Client.recentForgeList(kind, key);
export const recentPullRequest = (key: string) => Client.recentPullRequest(key);
export const recentIssue = (key: string) => Client.recentIssue(key);
type ListProgress = (page: ForgeListView) => void;
export const browseForge = (options: ForgeListOptions, key: string, more = false, progress: ListProgress = () => {}) =>
  Client.forgeList(options, more, key, progress);
export const refreshForge = (options: ForgeListOptions, key: string) => {
  Client.invalidateForge(options.kind);
  return browseForge(options, key);
};
export const linkedForgeThreads = (kind: ForgeListKind, target: ForgeTargetView) => Client.forgeThreads(kind, target);
export const loadForgePullRequest = (target: ForgeTargetView, tab: PullRequestPanelTab, cursor?: string, cacheKey?: string) =>
  Client.forgePullRequest(target, tab, cursor, cacheKey);
export const loadForgeStack = (target: ForgeTargetView, base: string, head: string) =>
  Client.forgePullRequestStack(target, base, head);
export const loadPullRequestCheckLogs = (target: ForgeTargetView, head: string, job?: PanelCheckView) =>
  Client.forgePullRequestCheckLogs(target, head, job?.name, job?.url ?? undefined);
export const loadForgeIssueComments = (target: ForgeTargetView, cursor: string) => Client.forgeIssueComments(target, cursor);
export const loadForgeIssue = (target: ForgeTargetView, cacheKey?: string) => Client.forgeIssue(target, cacheKey);

export const pullRequestRunAction = (target: ForgeTargetView, expectedHeadSha: string, change: RunActionView) =>
  Client.forgePullRequestRunAction(target, expectedHeadSha, change);
export const pullRequestUpdate = (target: ForgeTargetView, expectedHeadSha: string, change: PullRequestUpdateView) =>
  Client.forgePullRequestUpdate(target, expectedHeadSha, change);
export const pullRequestComment = (target: ForgeTargetView, expectedHeadSha: string, change: PullRequestCommentView) =>
  Client.forgePullRequestComment(target, expectedHeadSha, change);
export const pullRequestSubmitReview = (target: ForgeTargetView, expectedHeadSha: string, change: SubmitReviewView) =>
  Client.forgePullRequestSubmitReview(target, expectedHeadSha, change);
export const pullRequestReplyToThread = (target: ForgeTargetView, expectedHeadSha: string, change: ThreadReplyView) =>
  Client.forgePullRequestReplyToThread(target, expectedHeadSha, change);
export const pullRequestSetThreadResolution = (target: ForgeTargetView, expectedHeadSha: string, change: ThreadResolutionView) =>
  Client.forgePullRequestSetThreadResolution(target, expectedHeadSha, change);
export const previewPullRequestReactions = (reactions: ForgeReactionView[], change: SetReactionView, viewer?: string) =>
  Client.previewPullRequestReactions(reactions, change, viewer);
export const pullRequestSetReaction = (target: ForgeTargetView, expectedHeadSha: string, change: SetReactionView) =>
  Client.forgePullRequestSetReaction(target, expectedHeadSha, change);
export const pullRequestRequestReviewers = (target: ForgeTargetView, expectedHeadSha: string, change: RequestReviewersView) =>
  Client.forgePullRequestRequestReviewers(target, expectedHeadSha, change);
export const pullRequestSetLabels = (target: ForgeTargetView, expectedHeadSha: string, change: SetLabelsView) =>
  Client.forgePullRequestSetLabels(target, expectedHeadSha, change);
export const pullRequestSetFilesViewed = (target: ForgeTargetView, expectedHeadSha: string, change: SetFilesViewedView) =>
  Client.forgePullRequestSetFilesViewed(target, expectedHeadSha, change);
export const issueComment = (target: ForgeTargetView, change: IssueCommentInputView) =>
  Client.forgeIssueComment(target, change);
export const issueUpdate = (target: ForgeTargetView, change: IssueUpdateView) =>
  Client.forgeIssueUpdate(target, change);
export const issueSetState = (target: ForgeTargetView, change: IssueSetStateView) =>
  Client.forgeIssueSetState(target, change);
export const issueSetReaction = (target: ForgeTargetView, change: SetReactionView) =>
  Client.forgeIssueSetReaction(target, change);
export const loadPullRequestReviewerCandidates = (target: ForgeTargetView, query?: string) =>
  Client.forgePullRequestReviewerCandidates(target, query);
export const loadPullRequestLabelCandidates = (target: ForgeTargetView, query?: string) =>
  Client.forgePullRequestLabelCandidates(target, query);
export const loadPullRequestFilesViewed = (target: ForgeTargetView) =>
  Client.forgePullRequestFilesViewed(target);
export async function loadPullRequestActivity(
  target: ForgeTargetView, signal?: { aborted: boolean }, key?: string, progress?: (value: PullRequestActivityView) => void, revalidate = false,
) {
  const saved = key ? Client.recentActivity(key) : null;
  const result = !revalidate && saved?.fresh && !saved.value.value?.nextCursor ? saved.value : await Client.forgePullRequestActivity(target, undefined, key);
  const value = result.value;
  if (!value) return;
  const threads = new Map(value.threads.map((item) => [item.id, item]));
  const comments = new Map(value.comments.map((item) => [item.id, item]));
  let cursor = value.nextCursor;
  const seen = new Set<string>();
  const pageSoFar = () => ({ ...value, threads: [...threads.values()], comments: [...comments.values()], nextCursor: cursor });
  while (cursor) {
    if (signal?.aborted) return;
    if (seen.has(cursor)) throw new Error("Repeated review activity cursor");
    seen.add(cursor);
    progress?.(pageSoFar());
    const pageKey = key ? JSON.stringify([key, cursor]) : undefined;
    const page = (await Client.forgePullRequestActivity(target, cursor, pageKey)).value;
    if (!page) return;
    for (const thread of page.threads) threads.set(thread.id, thread);
    for (const comment of page.comments) comments.set(comment.id, comment);
    cursor = page.nextCursor;
  }
  return pageSoFar();
}
export const loadPullRequestDiff = (target: ForgeTargetView, commit?: string, cursor?: string, path?: string) =>
  Client.forgePullRequestDiff(target, commit, cursor, path);
export const loadPullRequestLinkedThreads = (target: ForgeTargetView) =>
  Client.forgePullRequestLinkedThreads(target);
export const loadIssueCandidates = (target: ForgeTargetView, query?: string) =>
  Client.forgeIssueCandidates(target, query);
export const loadIssueLinkedThreads = (target: ForgeTargetView) =>
  Client.forgeIssueLinkedThreads(target);
export const recentTimeline = (key: string) => Client.recentTimeline(key);
export const loadIssueTimeline = (target: ForgeTargetView, key: string) =>
  Client.forgeIssueTimeline(target, key);
