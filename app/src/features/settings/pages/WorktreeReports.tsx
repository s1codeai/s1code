import { View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, storageSize, tn } from "../../../i18n/format";
import type {
  WorktreeCacheReportView,
  WorktreeCleanupCause,
  WorktreeCleanupReportView,
  WorktreeListView,
  WorktreeRemovalOutcome,
} from "../../../store/types";
import { SettingGroup, SettingRow } from "../../../ui/Setting";
import { Txt } from "../../../ui/Txt";
import { VirtualRows } from "../../../ui/VirtualRows";
import { shortRef } from "../../../shared/names";
import { protectionText } from "../worktreeProtection";

export const outcomes: Record<WorktreeRemovalOutcome, () => string> = {
  removed: () => t("worktree.cleanup.removed"),
  kept: () => t("worktree.cleanup.kept"),
  failed: () => t("worktree.cleanup.failed"),
};

const causes: Record<WorktreeCleanupCause, () => string> = {
  manual: () => t("worktree.cleanup.manual"),
  threadDeleted: () => t("worktree.cleanup.threadDeleted"),
  inactive: () => t("worktree.cleanup.inactive"),
  budget: () => t("worktree.budget.cause"),
  settled: () => t("worktree.cleanup.settled"),
  merged: () => t("worktree.cleanup.merged"),
  unchanged: () => t("worktree.cleanup.unchanged"),
};

function causeText(cause: WorktreeCleanupCause | null | undefined): string {
  return cause ? causes[cause]() : "";
}

export function StorageOverview(props: { storage: WorktreeListView["storage"] }) {
  const storage = () => props.storage;
  return (
    <SettingGroup label={t("worktree.storage.title")} testID="worktree-storage-overview">
      <SettingRow title={t("worktree.storage.total", { size: storageSize(storage().totalBytes) })}
        description={storage().unknownEntries > 0
          ? tn("worktree.storage.incomplete", storage().unknownEntries) : undefined} />
      <Each of={storage().groups} key={(group) => group.reason ?? "available"}>
        {(group) => <SettingRow title={protectionText(group().reason) || t("worktree.status.available")}
          description={tn("worktree.storage.group", group().entries, { size: storageSize(group().bytes) })} />}
      </Each>
    </SettingGroup>
  );
}

export function CacheReport(props: { report: WorktreeCacheReportView }) {
  return <SettingGroup label={t("worktree.cache.result")}>
    <SettingRow title={t("worktree.cache.freed", { size: storageSize(props.report.recoveredBytes) })} />
    <VirtualRows each={props.report.entries.filter((entry) => entry.reason != null)} keyExtractor={entry => entry.path} estimatedItemSize={66}>
      {(entry) => <SettingRow title={entry().path} description={entry().detail || protectionText(entry().reason)} />}
    </VirtualRows>
  </SettingGroup>;
}

export function BudgetReport(props: { budget: NonNullable<WorktreeCleanupReportView["budget"]> }) {
  const budget = () => props.budget;
  return <SettingGroup label={t("worktree.budget.report")}>
    <SettingRow title={budget().met ? t("worktree.budget.met") : t("worktree.budget.unmet")}
      description={t("worktree.budget.remaining", { used: storageSize(budget().remainingBytes), limit: storageSize(budget().limitBytes) })} />
    <If when={budget().unknownEntries > 0}>
      <SettingRow title={tn("worktree.storage.incomplete", budget().unknownEntries)} />
    </If>
    <If when={!budget().met}>
      <Each of={budget().blocked} key={(reason) => reason}>
        {(reason) => <SettingRow title={protectionText(reason())} />}
      </Each>
    </If>
  </SettingGroup>;
}

export function CleanupReport(props: { report: WorktreeCleanupReportView }) {
  const report = () => props.report;
  return (
    <SettingGroup label={t("worktree.cleanup.lastRun")} testID="worktree-cleanup-last-run">
      <SettingRow title={t("worktree.cleanup.summary", { removed: report().removed, kept: report().kept, failed: report().failed })}
        description={formatAge(report().at, Date.now())}
        detail={<Txt size="small" tone="3">{t("worktree.cleanup.measurement", {
          bytes: storageSize(report().recoveredBytes), seconds: (report().durationMs / 1000).toFixed(1),
        })}</Txt>} />
      <VirtualRows each={report().entries} keyExtractor={entry => entry.path} estimatedItemSize={88}>
        {(entry) => (
          <SettingRow title={entry().path}
            description={t("worktree.cleanup.detail", {
              outcome: outcomes[entry().outcome](),
              reason: protectionText(entry().reason) || causeText(entry().cause),
            })}
            detail={<View class="gap-1">
              <If when={entry().checkedBaseRef}>{(ref) => <Txt size="small" tone="3">{t("worktree.checkedBase", { ref: shortRef(ref()) })}</Txt>}</If>
              <If when={entry().detail}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
              <If when={entry().threadTitles.length > 0}>
                <Txt size="small" tone="3">{entry().threadTitles.join(" · ")}</Txt>
              </If>
            </View>} />
        )}
      </VirtualRows>
      <If when={report().caches.entries.length > 0}>
        <SettingRow title={t("worktree.cache.freed", { size: storageSize(report().caches.recoveredBytes) })} />
      </If>
      <If when={report().omittedCount > 0}>
        <SettingRow title={tn("worktree.cleanup.omitted", report().omittedCount)} />
      </If>
    </SettingGroup>
  );
}
