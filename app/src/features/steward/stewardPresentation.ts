import { t } from "nsh/i18n";
import { storageSize, tn } from "../../i18n/format";
import { shortPath } from "../../shared/names";
import type {
  LocalHealthCodeView,
  ProposalActionKindView,
  ProposalPayloadKindView,
  ProposalStatusView,
  ProposalView,
  StewardStatusView,
  TriagePriorityView,
} from "../../store/types";
import type { GlyphKind } from "../../ui/Glyph";
import type { IconName } from "../../ui/icons";

export type StewardTone = "1" | "2" | "3" | "warning" | "focus" | "success";

export const stewardStatusMeta: Record<StewardStatusView, { label: () => string; glyph: GlyphKind; tone: StewardTone }> = {
  disabled: { label: () => t("steward.status.disabled"), glyph: "ring", tone: "3" },
  idle: { label: () => t("steward.status.idle"), glyph: "success", tone: "success" },
  patrolling: { label: () => t("steward.status.patrolling"), glyph: "spin", tone: "focus" },
  needsAttention: { label: () => t("steward.status.needsAttention"), glyph: "warning", tone: "warning" },
  mcpUnsupported: { label: () => t("steward.status.mcpUnsupported"), glyph: "warning", tone: "warning" },
};

export const proposalStatusMeta: Record<ProposalStatusView, { label: () => string; tone: "2" | "3" | "warning" | "focus" | "success" | "destructive" }> = {
  open: { label: () => t("steward.proposal.status.open"), tone: "warning" },
  executing: { label: () => t("steward.proposal.status.executing"), tone: "focus" },
  executed: { label: () => t("steward.proposal.status.executed"), tone: "success" },
  autoExecuted: { label: () => t("steward.proposal.status.autoExecuted"), tone: "success" },
  dismissed: { label: () => t("steward.proposal.status.dismissed"), tone: "3" },
  snoozed: { label: () => t("steward.proposal.status.snoozed"), tone: "3" },
  resolved: { label: () => t("steward.proposal.status.resolved"), tone: "success" },
  failed: { label: () => t("steward.proposal.status.failed"), tone: "destructive" },
};

export const triagePriorityMeta: Record<TriagePriorityView, { label: () => string; tone: "2" | "3" | "warning" | "destructive" }> = {
  low: { label: () => t("steward.triage.priority.low"), tone: "3" },
  medium: { label: () => t("steward.triage.priority.medium"), tone: "2" },
  high: { label: () => t("steward.triage.priority.high"), tone: "warning" },
  urgent: { label: () => t("steward.triage.priority.urgent"), tone: "destructive" },
};

const localHealthFormatters: Record<LocalHealthCodeView, (proposal: ProposalView) => { title: string; detail: string; icon: IconName }> = {
  diskPressure: (proposal) => ({
    title: t("steward.proposal.localHealth.diskPressure.title"),
    detail: t("steward.proposal.localHealth.diskPressure.detail", { free: storageSize(proposal.freeBytes ?? 0) }),
    icon: "alert-circle",
  }),
  agentUpdateAvailable: (proposal) => ({
    title: t("steward.proposal.localHealth.agentUpdate.title", { agent: proposal.agentId ?? "" }),
    detail: t("steward.proposal.localHealth.agentUpdate.detail", {
      current: proposal.currentVersion ?? "?",
      latest: proposal.latestVersion ?? "?",
    }),
    icon: "refresh",
  }),
  activeTerminals: (proposal) => ({
    title: t("steward.proposal.localHealth.activeTerminals.title"),
    detail: tn("steward.proposal.localHealth.activeTerminals.detail", proposal.terminalCount ?? 0),
    icon: "info",
  }),
};

export const proposalFormatters: Record<ProposalPayloadKindView, (proposal: ProposalView) => { title: string; detail: string; icon: IconName }> = {
  mergedBranch: (proposal) => ({
    title: t("steward.proposal.mergedBranch.title", { branch: proposal.branch ?? "" }),
    detail: proposal.remoteDeleted
      ? t("steward.proposal.mergedBranch.detailDeleted", { base: proposal.baseRef ?? "main" })
      : t("steward.proposal.mergedBranch.detail", { base: proposal.baseRef ?? "main" }),
    icon: "branch",
  }),
  staleWorktree: (proposal) => ({
    title: t("steward.proposal.staleWorktree.title", { name: proposal.branch ?? shortPath(proposal.path ?? "") }),
    detail: t("steward.proposal.staleWorktree.detail", {
      path: shortPath(proposal.path ?? ""),
      size: storageSize(proposal.bytes ?? 0),
      reason: proposal.reason ?? "",
    }),
    icon: "trash",
  }),
  buildCaches: (proposal) => ({
    title: t("steward.proposal.buildCaches.title", { size: storageSize(proposal.bytes ?? 0) }),
    detail: t("steward.proposal.buildCaches.detail", { path: shortPath(proposal.path ?? "") }),
    icon: "trash",
  }),
  failedCi: (proposal) => ({
    title: t("steward.proposal.failedCi.title", { number: proposal.prNumber ?? 0, title: proposal.title ?? "" }),
    detail: proposal.failedChecks.length > 0
      ? t("steward.proposal.failedCi.detailChecks", { checks: proposal.failedChecks.join(", ") })
      : t("steward.proposal.failedCi.detail", { sha: (proposal.headSha ?? "").slice(0, 7) }),
    icon: "pull-request",
  }),
  stalePullRequest: (proposal) => ({
    title: t("steward.proposal.stalePullRequest.title", { number: proposal.prNumber ?? 0, title: proposal.title ?? "" }),
    detail: tn("steward.proposal.stalePullRequest.detail", proposal.inactiveDays ?? 0),
    icon: "pull-request",
  }),
  conflictingPullRequest: (proposal) => ({
    title: t("steward.proposal.conflictingPullRequest.title", { number: proposal.prNumber ?? 0, title: proposal.title ?? "" }),
    detail: t("steward.proposal.conflictingPullRequest.detail", { branch: proposal.headRef ?? "" }),
    icon: "pull-request",
  }),
  reviewRequested: (proposal) => ({
    title: t("steward.proposal.reviewRequested.title", { number: proposal.prNumber ?? 0, title: proposal.title ?? "" }),
    detail: proposal.author
      ? t("steward.proposal.reviewRequested.detailAuthor", { author: proposal.author })
      : t("steward.proposal.reviewRequested.detail"),
    icon: "pull-request",
  }),
  newIssue: (proposal) => ({
    title: t("steward.proposal.newIssue.title", { number: proposal.issueNumber ?? 0, title: proposal.title ?? "" }),
    detail: proposal.labels.length > 0
      ? t("steward.proposal.newIssue.detailLabels", { labels: proposal.labels.join(", ") })
      : t("steward.proposal.newIssue.detail"),
    icon: "info",
  }),
  localHealth: (proposal) => localHealthFormatters[proposal.healthCode ?? "diskPressure"](proposal),
};

export type AutoApproveKind = Extract<ProposalActionKindView, "deleteMergedBranch" | "removeStaleWorktree" | "clearBuildCaches">;

export const AUTO_APPROVE_KINDS: AutoApproveKind[] = [
  "deleteMergedBranch",
  "removeStaleWorktree",
  "clearBuildCaches",
];

export const autoApproveLabels: Record<AutoApproveKind, () => string> = {
  deleteMergedBranch: () => t("steward.config.autoApprove.deleteMergedBranch"),
  removeStaleWorktree: () => t("steward.config.autoApprove.removeStaleWorktree"),
  clearBuildCaches: () => t("steward.config.autoApprove.clearBuildCaches"),
};

export type IntervalValue = "15" | "30" | "60" | "240" | "1440";

export const INTERVAL_VALUES: IntervalValue[] = ["15", "30", "60", "240", "1440"];

export const intervalLabels: Record<IntervalValue, () => string> = {
  "15": () => t("steward.config.interval.15m"),
  "30": () => t("steward.config.interval.30m"),
  "60": () => t("steward.config.interval.60m"),
  "240": () => t("steward.config.interval.4h"),
  "1440": () => t("steward.config.interval.24h"),
};

export const ACTIVE_PROPOSAL_STATUSES = new Set<ProposalStatusView>(["open", "executing", "failed"]);

export function isActiveProposal(status: ProposalStatusView): boolean {
  return ACTIVE_PROPOSAL_STATUSES.has(status);
}

export function isActionableProposal(status: ProposalStatusView): boolean {
  return status === "open" || status === "failed" || status === "snoozed";
}
