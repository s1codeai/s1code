import { Client } from "s1-native";
import type { ForgeListKind, ForgeListOptions, ForgeTargetView, PullRequestPanelTab } from "./types";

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
