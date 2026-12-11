import { t } from "nsh/i18n";
import { formatClock, storageSize, tn } from "../../i18n/format";
import { setDrawerOpen, setSettingsOpen } from "../../shared/dialogs";
import { shortPath } from "../../shared/names";
import { forgePage, openThread } from "../../store/selection";
import { threadOf } from "../../store/session";
import { closeStewardDialog } from "../../store/steward";
import type {
  LocalHealthCodeView,
  ProposalActionKindView,
  ProposalPayloadKindView,
  ProposalPayloadView,
  ProposalStatusView,
  StalledReasonView,
  StewardBriefingModeView,
  StewardParserModeView,
  StewardReportScheduleView,
  StewardStatusView,
  StewardWatchCategoryView,
  TriagePriorityView,
} from "../../store/types";
import type { GlyphKind } from "../../ui/Glyph";
import type { IconName } from "../../ui/icons";
import { prefs } from "../settings/prefs";
import { revealThread } from "../shell/navigation";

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

export const WATCH_CATEGORIES: StewardWatchCategoryView[] = [
  "uncommittedThreads",
  "fileOverlaps",
  "unpushedBranches",
  "stalledThreads",
  "pullRequestAlerts",
  "repoCleanup",
  "pullRequestInbox",
  "issueTriage",
  "localHealth",
];

export const watchCategoryLabels: Record<StewardWatchCategoryView, () => string> = {
  uncommittedThreads: () => t("steward.watch.uncommittedThreads"),
  fileOverlaps: () => t("steward.watch.fileOverlaps"),
  unpushedBranches: () => t("steward.watch.unpushedBranches"),
  stalledThreads: () => t("steward.watch.stalledThreads"),
  pullRequestAlerts: () => t("steward.watch.pullRequestAlerts"),
  repoCleanup: () => t("steward.watch.repoCleanup"),
  pullRequestInbox: () => t("steward.watch.pullRequestInbox"),
  issueTriage: () => t("steward.watch.issueTriage"),
  localHealth: () => t("steward.watch.localHealth"),
};

export const stalledReasonLabels: Record<StalledReasonView, () => string> = {
  waitingApproval: () => t("steward.stalledReason.waitingApproval"),
  waitingQuestion: () => t("steward.stalledReason.waitingQuestion"),
  failedTurn: () => t("steward.stalledReason.failedTurn"),
};

export const BRIEFING_MODES: StewardBriefingModeView[] = ["deterministic", "synthesized"];

export const briefingModeLabels: Record<StewardBriefingModeView, () => string> = {
  deterministic: () => t("steward.config.briefingMode.deterministic"),
  synthesized: () => t("steward.config.briefingMode.synthesized"),
};

export const parserModeLabels: Record<StewardParserModeView, () => string> = {
  model: () => t("steward.setup.parserMode.model"),
  ruleFallback: () => t("steward.setup.parserMode.ruleFallback"),
};

export type ProposalActionMeta = {
  title: () => string;
  summary: () => string;
  badge: () => string;
  primaryAction: () => string;
  isActivity: boolean;
  isExecutable: boolean;
};

export const proposalActionMeta: Record<ProposalActionKindView, ProposalActionMeta> = {
  deleteMergedBranch: {
    title: () => t("steward.action.deleteMergedBranch"),
    summary: () => t("steward.actionSummary.deleteMergedBranch"),
    badge: () => t("steward.badge.cleanup"),
    primaryAction: () => t("steward.proposal.approve"),
    isActivity: false,
    isExecutable: true,
  },
  removeStaleWorktree: {
    title: () => t("steward.action.removeStaleWorktree"),
    summary: () => t("steward.actionSummary.removeStaleWorktree"),
    badge: () => t("steward.badge.cleanup"),
    primaryAction: () => t("steward.proposal.approve"),
    isActivity: false,
    isExecutable: true,
  },
  clearBuildCaches: {
    title: () => t("steward.action.clearBuildCaches"),
    summary: () => t("steward.actionSummary.clearBuildCaches"),
    badge: () => t("steward.badge.cleanup"),
    primaryAction: () => t("steward.proposal.approve"),
    isActivity: false,
    isExecutable: true,
  },
  closeStalePullRequest: {
    title: () => t("steward.action.closeStalePullRequest"),
    summary: () => t("steward.actionSummary.closeStalePullRequest"),
    badge: () => t("steward.badge.pullRequest"),
    primaryAction: () => t("steward.proposal.approve"),
    isActivity: false,
    isExecutable: true,
  },
  fixFailedCi: {
    title: () => t("steward.action.fixFailedCi"),
    summary: () => t("steward.actionSummary.fixFailedCi"),
    badge: () => t("steward.badge.pullRequest"),
    primaryAction: () => t("steward.proposal.fix"),
    isActivity: false,
    isExecutable: true,
  },
  rebaseConflictingPullRequest: {
    title: () => t("steward.action.rebaseConflictingPullRequest"),
    summary: () => t("steward.actionSummary.rebaseConflictingPullRequest"),
    badge: () => t("steward.badge.pullRequest"),
    primaryAction: () => t("steward.proposal.fix"),
    isActivity: false,
    isExecutable: true,
  },
  reviewRequestedPullRequest: {
    title: () => t("steward.action.reviewRequestedPullRequest"),
    summary: () => t("steward.actionSummary.reviewRequestedPullRequest"),
    badge: () => t("steward.badge.pullRequest"),
    primaryAction: () => t("steward.proposal.approve"),
    isActivity: false,
    isExecutable: false,
  },
  triageNewIssue: {
    title: () => t("steward.action.triageNewIssue"),
    summary: () => t("steward.actionSummary.triageNewIssue"),
    badge: () => t("steward.badge.issue"),
    primaryAction: () => t("steward.proposal.approve"),
    isActivity: false,
    isExecutable: false,
  },
  checkLocalHealth: {
    title: () => t("steward.action.checkLocalHealth"),
    summary: () => t("steward.actionSummary.checkLocalHealth"),
    badge: () => t("steward.badge.health"),
    primaryAction: () => t("steward.proposal.approve"),
    isActivity: false,
    isExecutable: false,
  },
  reviewUncommittedThread: {
    title: () => t("steward.action.reviewUncommittedThread"),
    summary: () => t("steward.actionSummary.reviewUncommittedThread"),
    badge: () => t("steward.badge.activity"),
    primaryAction: () => t("steward.proposal.openThread"),
    isActivity: true,
    isExecutable: false,
  },
  resolveFileOverlap: {
    title: () => t("steward.action.resolveFileOverlap"),
    summary: () => t("steward.actionSummary.resolveFileOverlap"),
    badge: () => t("steward.badge.activity"),
    primaryAction: () => t("steward.proposal.openThread"),
    isActivity: true,
    isExecutable: false,
  },
  publishUnpushedBranch: {
    title: () => t("steward.action.publishUnpushedBranch"),
    summary: () => t("steward.actionSummary.publishUnpushedBranch"),
    badge: () => t("steward.badge.activity"),
    primaryAction: () => t("steward.proposal.openThread"),
    isActivity: true,
    isExecutable: false,
  },
  resumeStalledThread: {
    title: () => t("steward.action.resumeStalledThread"),
    summary: () => t("steward.actionSummary.resumeStalledThread"),
    badge: () => t("steward.badge.activity"),
    primaryAction: () => t("steward.proposal.openThread"),
    isActivity: true,
    isExecutable: false,
  },
};

export type FormattedProposal = {
  title: string;
  detail: string;
  icon: IconName;
  badge: string;
  samplePaths: string[];
  totalOverlapFiles?: number;
};

const localHealthFormatters: Record<LocalHealthCodeView, (payload: ProposalPayloadView) => FormattedProposal> = {
  diskPressure: (payload) => ({
    title: t("steward.proposal.localHealth.diskPressure.title"),
    detail: t("steward.proposal.localHealth.diskPressure.detail", { free: storageSize(payload.freeBytes ?? 0) }),
    icon: "alert-circle",
    badge: t("steward.badge.health"),
    samplePaths: [],
  }),
  agentUpdateAvailable: (payload) => ({
    title: t("steward.proposal.localHealth.agentUpdate.title", { agent: payload.agentId ?? "" }),
    detail: t("steward.proposal.localHealth.agentUpdate.detail", {
      current: payload.currentVersion ?? "?",
      latest: payload.latestVersion ?? "?",
    }),
    icon: "refresh",
    badge: t("steward.badge.health"),
    samplePaths: [],
  }),
  activeTerminals: (payload) => ({
    title: t("steward.proposal.localHealth.activeTerminals.title"),
    detail: tn("steward.proposal.localHealth.activeTerminals.detail", payload.terminalCount ?? 0),
    icon: "info",
    badge: t("steward.badge.health"),
    samplePaths: [],
  }),
};

export const proposalFormatters: Record<ProposalPayloadKindView, (payload: ProposalPayloadView) => FormattedProposal> = {
  mergedBranch: (payload) => ({
    title: t("steward.proposal.mergedBranch.title", { branch: payload.branch ?? "" }),
    detail: payload.remoteDeleted
      ? t("steward.proposal.mergedBranch.detailDeleted", { base: payload.baseRef ?? "main" })
      : t("steward.proposal.mergedBranch.detail", { base: payload.baseRef ?? "main" }),
    icon: "branch",
    badge: t("steward.badge.cleanup"),
    samplePaths: [],
  }),
  staleWorktree: (payload) => ({
    title: t("steward.proposal.staleWorktree.title", { name: payload.branch ?? shortPath(payload.path ?? "") }),
    detail: t("steward.proposal.staleWorktree.detail", {
      path: shortPath(payload.path ?? ""),
      size: storageSize(payload.bytes ?? 0),
      reason: payload.reason ?? "",
    }),
    icon: "trash",
    badge: t("steward.badge.cleanup"),
    samplePaths: [],
  }),
  buildCaches: (payload) => ({
    title: t("steward.proposal.buildCaches.title", { size: storageSize(payload.bytes ?? 0) }),
    detail: t("steward.proposal.buildCaches.detail", { path: shortPath(payload.path ?? "") }),
    icon: "trash",
    badge: t("steward.badge.cleanup"),
    samplePaths: [],
  }),
  failedCi: (payload) => ({
    title: t("steward.proposal.failedCi.title", { number: payload.prNumber ?? 0, title: payload.title ?? "" }),
    detail: payload.failedChecks.length > 0
      ? t("steward.proposal.failedCi.detailChecks", { checks: payload.failedChecks.join(", ") })
      : t("steward.proposal.failedCi.detail", { sha: (payload.headSha ?? "").slice(0, 7) }),
    icon: "pull-request",
    badge: t("steward.badge.pullRequest"),
    samplePaths: [],
  }),
  stalePullRequest: (payload) => ({
    title: t("steward.proposal.stalePullRequest.title", { number: payload.prNumber ?? 0, title: payload.title ?? "" }),
    detail: tn("steward.proposal.stalePullRequest.detail", payload.inactiveDays ?? 0),
    icon: "pull-request",
    badge: t("steward.badge.pullRequest"),
    samplePaths: [],
  }),
  conflictingPullRequest: (payload) => ({
    title: t("steward.proposal.conflictingPullRequest.title", { number: payload.prNumber ?? 0, title: payload.title ?? "" }),
    detail: t("steward.proposal.conflictingPullRequest.detail", { branch: payload.headRef ?? "" }),
    icon: "pull-request",
    badge: t("steward.badge.pullRequest"),
    samplePaths: [],
  }),
  reviewRequested: (payload) => ({
    title: t("steward.proposal.reviewRequested.title", { number: payload.prNumber ?? 0, title: payload.title ?? "" }),
    detail: payload.author
      ? t("steward.proposal.reviewRequested.detailAuthor", { author: payload.author })
      : t("steward.proposal.reviewRequested.detail"),
    icon: "pull-request",
    badge: t("steward.badge.pullRequest"),
    samplePaths: [],
  }),
  newIssue: (payload) => ({
    title: t("steward.proposal.newIssue.title", { number: payload.issueNumber ?? 0, title: payload.title ?? "" }),
    detail: payload.labels.length > 0
      ? t("steward.proposal.newIssue.detailLabels", { labels: payload.labels.join(", ") })
      : t("steward.proposal.newIssue.detail"),
    icon: "info",
    badge: t("steward.badge.issue"),
    samplePaths: [],
  }),
  localHealth: (payload) => localHealthFormatters[payload.healthCode ?? "diskPressure"](payload),
  uncommittedThread: (payload) => {
    const files = tn("steward.fileCount", payload.dirtyFiles ?? 0);
    return {
      title: t("steward.proposal.uncommittedThread.title", { thread: payload.threadTitle ?? "" }),
      detail: payload.branch
        ? t("steward.proposal.uncommittedThread.detailBranch", {
            branch: payload.branch,
            files,
            added: payload.insertions ?? 0,
            removed: payload.deletions ?? 0,
            minutes: payload.idleMinutes ?? 0,
          })
        : t("steward.proposal.uncommittedThread.detail", {
            files,
            added: payload.insertions ?? 0,
            removed: payload.deletions ?? 0,
            minutes: payload.idleMinutes ?? 0,
          }),
      icon: "diff",
      badge: t("steward.badge.activity"),
      samplePaths: payload.samplePaths,
    };
  },
  fileOverlap: (payload) => ({
    title: tn("steward.proposal.fileOverlap.title", payload.totalOverlapFiles ?? payload.paths.length),
    detail: t("steward.proposal.fileOverlap.detail", {
      threads: payload.threads.map((item) => item.threadTitle).join(", "),
    }),
    icon: "alert-circle",
    badge: t("steward.badge.activity"),
    samplePaths: payload.paths,
    totalOverlapFiles: payload.totalOverlapFiles ?? payload.paths.length,
  }),
  unpushedBranch: (payload) => ({
    title: t("steward.proposal.unpushedBranch.title", { branch: payload.branch ?? "" }),
    detail: payload.hasUpstream
      ? tn("steward.proposal.unpushedBranch.detail", payload.aheadCommits ?? 0, {
          thread: payload.threadTitle ?? "",
          minutes: payload.idleMinutes ?? 0,
        })
      : tn("steward.proposal.unpushedBranch.detailNoUpstream", payload.aheadCommits ?? 0, {
          thread: payload.threadTitle ?? "",
          minutes: payload.idleMinutes ?? 0,
        }),
    icon: "push",
    badge: t("steward.badge.activity"),
    samplePaths: [],
  }),
  stalledThread: (payload) => ({
    title: t("steward.proposal.stalledThread.title", { thread: payload.threadTitle ?? "" }),
    detail: t("steward.proposal.stalledThread.detail", {
      reason: stalledReasonLabels[payload.stalledReason ?? "waitingApproval"](),
      minutes: payload.stalledMinutes ?? 0,
    }),
    icon: "pending",
    badge: t("steward.badge.activity"),
    samplePaths: [],
  }),
};

const weekdayLabels: Record<number, () => string> = {
  0: () => t("automations.weekday.sun"),
  1: () => t("automations.weekday.mon"),
  2: () => t("automations.weekday.tue"),
  3: () => t("automations.weekday.wed"),
  4: () => t("automations.weekday.thu"),
  5: () => t("automations.weekday.fri"),
  6: () => t("automations.weekday.sat"),
};

export function reportScheduleSummary(schedule: StewardReportScheduleView | null | undefined): string {
  if (!schedule) return t("steward.schedule.silentOnly");
  switch (schedule.kind) {
    case "once":
      return schedule.runAt != null
        ? t("automations.schedule.once", { when: formatClock(schedule.runAt, prefs().timeFormat === "12h" ? "12h" : "24h") })
        : t("automations.schedule.onceSimple");
    case "interval": {
      const ms = schedule.everyMs ?? 0;
      const hours = ms >= 3_600_000 && ms % 3_600_000 === 0 ? ms / 3_600_000 : null;
      if (hours != null) return tn("steward.schedule.everyHours", hours);
      const mins = Math.max(1, Math.round(ms / 60_000));
      return tn("steward.schedule.everyMinutes", mins);
    }
    case "fixedTime": {
      const time = schedule.timeOfDay ?? "18:00";
      const days = [...schedule.weekdays].sort((a, b) => a - b);
      if (days.length === 0 || days.length === 7) return t("steward.schedule.daily", { time });
      if (days.length === 5 && days.join(",") === "1,2,3,4,5") return t("steward.schedule.weekdays", { time });
      const labels = days
        .map((day) => weekdayLabels[day]?.())
        .filter((label): label is string => Boolean(label))
        .join(t("automations.weekdaySeparator"));
      return labels ? t("steward.schedule.customDays", { days: labels, time }) : t("steward.schedule.daily", { time });
    }
  }
}

export type StewardPreset = {
  id: "dailyWrapUp" | "conflictGuard" | "silentCleanup";
  label: () => string;
  instruction: () => string;
  watchCategories: StewardWatchCategoryView[];
  reportSchedule: StewardReportScheduleView | null;
  idleThresholdMinutes: number;
  autoApprove: ProposalActionKindView[];
  briefingMode: StewardBriefingModeView;
  soulDirectives: string[];
};

export const DAILY_WRAP_UP: StewardPreset = {
  id: "dailyWrapUp",
  label: () => t("steward.preset.dailyWrapUp"),
  instruction: () => t("steward.preset.dailyWrapUpInstruction"),
  watchCategories: [
    "uncommittedThreads",
    "fileOverlaps",
    "unpushedBranches",
    "stalledThreads",
    "pullRequestAlerts",
    "repoCleanup",
  ],
  reportSchedule: { kind: "fixedTime", timeOfDay: "18:00", weekdays: [] },
  idleThresholdMinutes: 30,
  autoApprove: [],
  briefingMode: "deterministic",
  soulDirectives: [],
};

export const CONFLICT_GUARD: StewardPreset = {
  id: "conflictGuard",
  label: () => t("steward.preset.conflictGuard"),
  instruction: () => t("steward.preset.conflictGuardInstruction"),
  watchCategories: ["fileOverlaps", "uncommittedThreads", "stalledThreads"],
  reportSchedule: { kind: "interval", everyMs: 60 * 60_000, weekdays: [] },
  idleThresholdMinutes: 15,
  autoApprove: [],
  briefingMode: "deterministic",
  soulDirectives: [],
};

export const SILENT_CLEANUP: StewardPreset = {
  id: "silentCleanup",
  label: () => t("steward.preset.silentCleanup"),
  instruction: () => t("steward.preset.silentCleanupInstruction"),
  watchCategories: ["repoCleanup"],
  reportSchedule: null,
  idleThresholdMinutes: 30,
  autoApprove: ["deleteMergedBranch", "removeStaleWorktree", "clearBuildCaches"],
  briefingMode: "deterministic",
  soulDirectives: [],
};

export const STEWARD_PRESETS: StewardPreset[] = [DAILY_WRAP_UP, CONFLICT_GUARD, SILENT_CLEANUP];

export type TargetThreadRef = { threadId: string; title?: string };

export function proposalTargetThreads(
  source: Pick<ProposalPayloadView, "payloadKind" | "threadId" | "threadTitle" | "threads"> & { childThreadId?: string | null },
): TargetThreadRef[] {
  switch (source.payloadKind) {
    case "fileOverlap":
      return source.threads.map((item) => ({ threadId: item.threadId, title: item.threadTitle }));
    case "uncommittedThread":
    case "unpushedBranch":
    case "stalledThread":
      return source.threadId ? [{ threadId: source.threadId, title: source.threadTitle ?? undefined }] : [];
    case "mergedBranch":
    case "staleWorktree":
    case "buildCaches":
    case "failedCi":
    case "stalePullRequest":
    case "conflictingPullRequest":
    case "reviewRequested":
    case "newIssue":
    case "localHealth":
      return source.childThreadId ? [{ threadId: source.childThreadId }] : [];
  }
}

export function jumpToThread(envId: string, threadId: string) {
  setSettingsOpen(false);
  setDrawerOpen(false);
  forgePage.set(null);
  closeStewardDialog();
  const found = threadOf(threadId, envId);
  if (found) revealThread(found);
  else openThread(threadId, envId);
}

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

export type IdleThresholdValue = "15" | "30" | "60" | "120";

export const IDLE_THRESHOLD_VALUES: IdleThresholdValue[] = ["15", "30", "60", "120"];

export const idleThresholdLabels: Record<IdleThresholdValue, () => string> = {
  "15": () => t("steward.config.idle.15m"),
  "30": () => t("steward.config.idle.30m"),
  "60": () => t("steward.config.idle.60m"),
  "120": () => t("steward.config.idle.120m"),
};

export const ACTIVE_PROPOSAL_STATUSES = new Set<ProposalStatusView>(["open", "executing", "failed"]);

export function isActiveProposal(status: ProposalStatusView): boolean {
  return ACTIVE_PROPOSAL_STATUSES.has(status);
}

export function isActionableProposal(status: ProposalStatusView): boolean {
  return status === "open" || status === "failed" || status === "snoozed";
}
