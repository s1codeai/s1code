import { Client } from "s1-native";
import { LOCAL } from "./session";
import type { ForgeListKind, ForgeListOptions, ForgeTargetView, PullRequestPanelTab } from "./types";

export const browseForge = (options: ForgeListOptions, more = false) => Client.forgeList(LOCAL, options, more);
export const linkedForgeThreads = (kind: ForgeListKind, target: ForgeTargetView) => Client.forgeThreads(LOCAL, kind, target);
export const loadForgePullRequest = (target: ForgeTargetView, tab: PullRequestPanelTab, cursor?: string) =>
  Client.forgePullRequest(LOCAL, target, tab, cursor);
export const loadForgeIssue = (target: ForgeTargetView) => Client.forgeIssue(LOCAL, target);
