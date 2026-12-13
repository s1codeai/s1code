import { Client } from "s1-native";
import type {
  ForgeListKind, ForgeListOptions, ForgeTargetView, PullRequestPanelTab,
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

export const browseForge = (options: ForgeListOptions, more = false) => Client.forgeList(options, more);
export const refreshForge = (options: ForgeListOptions) => {
  Client.invalidateForge(options.kind);
  return browseForge(options);
};
export const linkedForgeThreads = (kind: ForgeListKind, target: ForgeTargetView) => Client.forgeThreads(kind, target);
export const loadForgePullRequest = (target: ForgeTargetView, tab: PullRequestPanelTab, cursor?: string) =>
  Client.forgePullRequest(target, tab, cursor);
export const loadForgeIssueComments = (target: ForgeTargetView, cursor: string) => Client.forgeIssueComments(target, cursor);
export const loadForgeIssue = (target: ForgeTargetView) => Client.forgeIssue(target);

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
export const loadPullRequestActivity = (target: ForgeTargetView, cursor?: string) =>
  Client.forgePullRequestActivity(target, cursor);
export const loadPullRequestDiff = (target: ForgeTargetView, commit?: string, cursor?: string, path?: string) =>
  Client.forgePullRequestDiff(target, commit, cursor, path);
export const loadPullRequestLinkedThreads = (target: ForgeTargetView) =>
  Client.forgePullRequestLinkedThreads(target);
export const loadIssueCandidates = (target: ForgeTargetView, query?: string) =>
  Client.forgeIssueCandidates(target, query);
export const loadIssueLinkedThreads = (target: ForgeTargetView) =>
  Client.forgeIssueLinkedThreads(target);
export const loadIssueTimeline = (target: ForgeTargetView) =>
  Client.forgeIssueTimeline(target);
