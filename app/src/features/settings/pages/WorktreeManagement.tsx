import { effect, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, storageSize, tn } from "../../../i18n/format";
import { environmentOf, LOCAL, settings, source } from "../../../store/session";
import { openThread } from "../../../store/selection";
import {
  clearWorktreeCaches,
  managedWorktrees,
  previewBulkWorktrees,
  removeBulkWorktrees,
  removeWorktree,
  runWorktreeCleanup,
  saveWorktreeCleanup,
  worktreeCleanupReport,
} from "../../../store/worktrees";
import type {
  ManagedWorktreeView,
  WorktreeBulkEntryView,
  WorktreeRemovalView,
  WorktreeCacheReportView,
  WorktreeCleanupCause,
  WorktreeCleanupReportView,
  WorktreeKeepWhen,
  WorktreeListView,
  WorktreeRemovalOutcome,
} from "../../../store/types";
import { Dialog } from "../../../ui/Dialog";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow } from "../../../ui/Setting";
import { settingText, Target } from "../rows";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { showToast } from "../../../ui/Toast";
import { askConfirm } from "../../../shared/confirm";
import { persist, reveal } from "../../../shared/feedback";
import { focusedWorktree, setSettingsOpen } from "../../../shared/dialogs";
import { shortRef } from "../../../shared/names";

import { protectionText } from "../worktreeProtection";

const outcomes: Record<WorktreeRemovalOutcome, () => string> = {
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

function counts(entry: ManagedWorktreeView): string {
  const parts: string[] = [];
  if (entry.dirtyFiles != null) {
    parts.push(entry.dirtyFiles === 0 ? t("envbar.gitClean") : tn("envbar.gitDirty", entry.dirtyFiles));
  }
  if (entry.ahead) parts.push(t("envbar.gitAhead", { count: entry.ahead }));
  if (entry.behind) parts.push(t("envbar.gitBehind", { count: entry.behind }));
  if (entry.unmerged === false) parts.push(t("worktree.status.merged"));
  return parts.join(" · ");
}

function RetentionRule(props: {
  label: string;
  minimum: number;
  testPrefix?: string;
  storageBudget?: boolean;
  value?: number | null;
  disabled: boolean;
  save: (value: number | null) => void;
}) {
  const draft = signal(false);
  const enabled = () => props.value != null || draft();
  effect(() => { if (props.value != null) draft.set(false); });
  const save = (value: string) => {
    const days = Number(value.trim());
    const max = props.storageBudget ? 1_000_000 : 3650;
    if (!value.trim() || !Number.isInteger(days) || days < props.minimum || days > max) {
      showToast(() => props.storageBudget ? t("worktree.budget.invalid") : t("worktree.cleanup.invalidDays"));
      return;
    }
    props.save(days);
  };
  return (
    <SettingRow title={props.label} description={enabled() ? props.storageBudget ? t("worktree.budget.hint") : t("worktree.cleanup.daysHint") : undefined}>
      <If when={enabled()} else={<Txt size="small" tone="3">{t("worktree.cleanup.off")}</Txt>}>
        <TextField testID={props.testPrefix ? `${props.testPrefix}-days` : "worktree-cleanup-settled-days"}
          width="small" label={props.label} value={String(props.value ?? (props.storageBudget ? 20 : 8))} placeholder=""
          disabled={props.disabled} autoFocus={draft()} submitOnly onCommit={save} />
      </If>
      <Switch testID={props.testPrefix === "worktree-cleanup-after" ? "worktree-cleanup-enable-inactive" : props.testPrefix} label={props.label} checked={enabled()} disabled={props.disabled} onChange={(on) => {
        draft.set(on);
        if (!on && props.value != null) props.save(null);
      }} />
    </SettingRow>
  );
}

const manage = settingText("settings.worktree.manage", { aliases: ["worktree.refresh"] });
const cleanup = settingText("worktree.cleanup.label", {
  aliases: ["worktree.cleanup.onDelete", "worktree.cleanup.onMerge", "worktree.cleanup.afterDays", "worktree.cache.idleRule", "worktree.budget.rule", "worktree.cleanup.deleteNow"],
});

export const worktreeRows = () => [manage, cleanup];

function CleanupRules(props: { busy: boolean; run: () => void }) {
  const rules = () => settings().worktreeCleanup;
  const disabled = () => source() !== "live" || props.busy;
  const advanced = signal(false);
  return (
    <Target entry={cleanup}>
    <SettingGroup label={t("worktree.cleanup.label")}>
      <SettingRow title={t("worktree.cleanup.onDelete")}>
        <Switch testID="worktree-cleanup-on-delete" label={t("worktree.cleanup.onDelete")} disabled={disabled()}
          checked={rules().onDelete} onChange={(onDelete) => persist(saveWorktreeCleanup({ onDelete }))} />
      </SettingRow>
      <SettingRow title={t("worktree.cleanup.onMerge")}>
        <Switch label={t("worktree.cleanup.onMerge")} disabled={disabled()}
          checked={rules().onMerge} onChange={(onMerge) => persist(saveWorktreeCleanup({ onMerge }))} />
      </SettingRow>
      <RetentionRule label={t("worktree.cleanup.afterDays")} testPrefix="worktree-cleanup-after" minimum={1} value={rules().afterDays}
        disabled={disabled()} save={(afterDays) => persist(saveWorktreeCleanup({ afterDays }))} />
      <RetentionRule label={t("worktree.cache.idleRule")} testPrefix="worktree-cache-idle" minimum={1}
        value={rules().cacheAfterDays} disabled={disabled()}
        save={(cacheAfterDays) => persist(saveWorktreeCleanup({ cacheAfterDays }))} />
      <RetentionRule label={t("worktree.budget.rule")} testPrefix="worktree-budget" minimum={1} storageBudget
        value={rules().storageBudgetGb} disabled={disabled()}
        save={(storageBudgetGb) => persist(saveWorktreeCleanup({ storageBudgetGb }))} />
      <SettingRow title={t("worktree.cleanup.advanced")}>
        <IconButton icon={advanced() ? "chevron-down" : "chevron-right"} testID="worktree-cleanup-advanced"
          label={t("worktree.cleanup.advanced")} selected={advanced()} onPress={() => advanced.update((open) => !open)} />
      </SettingRow>
      <If when={advanced()}>
        <RetentionRule label={t("worktree.cleanup.afterSettledDays")} minimum={0} value={rules().settledAfterDays}
          disabled={disabled()} save={(settledAfterDays) => persist(saveWorktreeCleanup({ settledAfterDays }))} />
      <SettingRow title={t("worktree.cleanup.onUnchanged")} description={t("worktree.cleanup.unchangedHint")}>
        <Switch label={t("worktree.cleanup.onUnchanged")} disabled={disabled()}
          checked={rules().unchanged} onChange={(unchanged) => persist(saveWorktreeCleanup({ unchanged }))} />
      </SettingRow>
      <SettingRow title={t("worktree.cleanup.keepWhen")}
        description={rules().keepWhen === "trackedChanges" ? t("worktree.cleanup.trackedHint") : undefined}>
        <Select<WorktreeKeepWhen> value={rules().keepWhen} label={t("worktree.cleanup.keepWhen")} disabled={disabled()}
          options={[
            { value: "anyLocalFiles", label: t("worktree.cleanup.anyFiles") },
            { value: "uncommittedChanges", label: t("worktree.cleanup.uncommitted") },
            { value: "trackedChanges", label: t("worktree.cleanup.tracked") },
          ]}
          onChange={(keepWhen) => persist(saveWorktreeCleanup({ keepWhen }))} />
      </SettingRow>
      </If>
      <SettingRow title={t("worktree.cleanup.deleteNow")}>
        <Button variant="outline" testID="worktree-cleanup-run" disabled={disabled() || !rules().enabled}
          label={props.busy ? t("worktree.cleanup.deleting") : t("worktree.cleanup.deleteNow")} onPress={props.run} />
      </SettingRow>
    </SettingGroup>
    </Target>
  );
}

function StorageOverview(props: { storage: WorktreeListView["storage"] }) {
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

function CacheReport(props: { report: WorktreeCacheReportView }) {
  return <SettingGroup label={t("worktree.cache.result")}>
    <SettingRow title={t("worktree.cache.freed", { size: storageSize(props.report.recoveredBytes) })} />
    <Each of={props.report.entries.filter((entry) => entry.reason != null)} key={(entry) => entry.path}>
      {(entry) => <SettingRow title={entry().path} description={entry().detail || protectionText(entry().reason)} />}
    </Each>
  </SettingGroup>;
}

function BudgetReport(props: { budget: NonNullable<WorktreeCleanupReportView["budget"]> }) {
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

function CleanupReport(props: { report: WorktreeCleanupReportView }) {
  const report = () => props.report;
  return (
    <SettingGroup label={t("worktree.cleanup.lastRun")} testID="worktree-cleanup-last-run">
      <SettingRow title={t("worktree.cleanup.summary", { removed: report().removed, kept: report().kept, failed: report().failed })}
        description={formatAge(report().at, Date.now())}
        detail={<Txt size="small" tone="3">{t("worktree.cleanup.measurement", {
          bytes: storageSize(report().recoveredBytes), seconds: (report().durationMs / 1000).toFixed(1),
        })}</Txt>} />
      <Each of={report().entries} key={(entry) => entry.path}>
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
      </Each>
      <If when={report().caches.entries.length > 0}>
        <SettingRow title={t("worktree.cache.freed", { size: storageSize(report().caches.recoveredBytes) })} />
      </If>
      <If when={report().omittedCount > 0}>
        <SettingRow title={tn("worktree.cleanup.omitted", report().omittedCount)} />
      </If>
    </SettingGroup>
  );
}

function WorktreeRow(props: { entry: ManagedWorktreeView; busy: boolean; remove: () => void; clearCache: () => void }) {
  const entry = () => props.entry;
  const badge = () => entry().protection;
  const status = () => protectionText(badge()) || t("worktree.status.available");
  const cacheBlocked = () => protectionText(entry().cacheProtection);
  const size = () => {
    const total = entry().allocatedBytes;
    const cache = entry().reclaimableBytes;
    if (total == null) return t("worktree.sizeUnknown");
    return !cache ? storageSize(total)
      : t("worktree.storage.rowWithCache", { total: storageSize(total), cache: storageSize(cache) });
  };
  return (
    <SettingRow testID={`managed-worktree-${entry().path}`} title={entry().branch ?? (entry().branchVerified ? t("envbar.detached") : t("worktree.branchUnknown"))} description={entry().path}
      detail={
        <View class="items-start gap-1">
          <If when={focusedWorktree() === entry().path}><Txt testID="managed-worktree-focused" size="small" tone="2">{t("worktree.focused")}</Txt></If>
          <Txt size="small" tone={badge() || entry().removalIncomplete ? "warning" : "3"}>{
            entry().removalIncomplete ? t("worktree.protection.removalIncomplete") : status()
          }</Txt>
          <If when={entry().removalIncomplete && badge() != null && badge() !== "removalIncomplete"}>
            <Txt size="small" tone="3">{status()}</Txt>
          </If>
          <If when={entry().orphan && badge() !== "orphan"}><Txt size="small" tone="3">{t("worktree.protection.orphan")}</Txt></If>
          <Txt size="small" tone="3" testID={`worktree-row-size-${entry().path}`}>{size()}</Txt>
          <If when={cacheBlocked() && entry().cacheProtection !== badge() && !entry().removalIncomplete}>
            <Txt size="small" tone="3">{t("worktree.cache.unavailable", { reason: cacheBlocked() ?? "" })}</Txt>
          </If>
          <If when={entry().checkedBaseRef}>{(ref) => <Txt size="small" tone="3">{t("worktree.checkedBase", { ref: shortRef(ref()) })}</Txt>}</If>
          <If when={counts(entry())}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
          <Each of={entry().threads} key={(thread) => thread.threadId}>
            {(thread) => <Button wrap label={thread().title || t("thread.untitled")} onPress={() => {
              openThread(thread().threadId);
              setSettingsOpen(false);
            }} />}
          </Each>
        </View>
      }>
      <IconButton icon="external" label={t("settings.workspace.reveal")} onPress={() => reveal(entry().path)} />
      <If when={(entry().reclaimableBytes ?? 0) > 0}>
        <Button variant="outline" label={t("worktree.cache.clear")}
          accessibilityLabel={cacheBlocked() ? t("worktree.cache.unavailable", { reason: cacheBlocked() ?? "" }) : undefined}
          disabled={props.busy || entry().cacheProtection != null || source() !== "live"}
          testID={`clear-worktree-cache-${entry().path}`} onPress={props.clearCache} />
      </If>
      <Button variant="outline"
        testID={`${entry().removalIncomplete ? "retry-worktree" : "remove-worktree"}-${entry().path}`}
        label={entry().removalIncomplete ? t("worktree.retryRemoval") : t("worktree.remove")}
        disabled={props.busy || (!entry().removalIncomplete && badge() != null) || source() !== "live"} onPress={props.remove} />
    </SettingRow>
  );
}

export function WorktreeManagement() {
  const listed = signal<WorktreeListView | null>(null);
  const bulk = signal<{ projectId: string; entries: WorktreeBulkEntryView[]; results?: WorktreeRemovalView[] } | null>(null);
  const cacheReport = signal<WorktreeCacheReportView | null>(null);
  const listStatus = signal<"loading" | "ready" | "error">("loading");
  const busy = signal(false);
  const groups = () => {
    const focused = focusedWorktree();
    const current = listed()?.groups ?? [];
    if (!focused) return current;
    const [target] = current.flatMap((group) => {
      const entry = group.worktrees.find((candidate) => candidate.path === focused);
      return entry ? [{ ...group, worktrees: [entry, ...group.worktrees.filter((candidate) => candidate.path !== focused)] }] : [];
    });
    return target ? [target, ...current.filter((group) => group.projectId !== target.projectId)] : current;
  };
  let request = 0;
  const refresh = async (refreshSizes = false) => {
    const id = ++request;
    listStatus.set("loading");
    try {
      const list = await managedWorktrees(refreshSizes);
      if (request !== id) return;
      if (list) {
        listed.set(list);
        listStatus.set("ready");
      } else listStatus.set("error");
    } catch {
      if (request === id) listStatus.set("error");
    }
  };
  effect(() => {
    worktreeCleanupReport();
    const directory = settings().worktreesDirectory;
    if (environmentOf(LOCAL)?.connection === "online" && typeof directory === "string") void refresh();
    else {
      request += 1;
      listStatus.set("error");
    }
  });

  const run = async () => {
    if (busy()) return;
    busy.set(true);
    try {
      if (!await runWorktreeCleanup()) showToast(() => t("worktree.operationFailed"));
      await refresh();
    } finally {
      busy.set(false);
    }
  };

  const clearCaches = async (path?: string, projectId?: string) => {
    if (busy()) return;
    busy.set(true);
    try {
      const report = await clearWorktreeCaches(path, projectId);
      if (report) cacheReport.set(report);
      else showToast(() => t("worktree.operationFailed"));
      await refresh();
    } finally {
      busy.set(false);
    }
  };

  const previewBulk = async (projectId: string) => {
    if (busy()) return;
    busy.set(true);
    try {
      const entries = await previewBulkWorktrees(projectId);
      if (entries) bulk.set({ projectId, entries });
      else showToast(() => t("worktree.operationFailed"));
    } finally {
      busy.set(false);
    }
  };

  const confirmBulk = async () => {
    const pending = bulk();
    if (!pending || busy() || pending.results) return;
    busy.set(true);
    try {
      const results = await removeBulkWorktrees(pending.projectId, pending.entries);
      if (results) bulk.set({ ...pending, results });
      else showToast(() => t("worktree.operationFailed"));
      await refresh();
    } finally {
      busy.set(false);
    }
  };

  const remove = async (entry: ManagedWorktreeView) => {
    if (busy()) return;
    busy.set(true);
    try {
      const confirmed = entry.removalIncomplete || await askConfirm({
        title: t("worktree.removeTitle"),
        target: { icon: "folder", name: entry.path },
        body: t("worktree.removeHint"),
        action: t("worktree.remove"),
        destructive: true,
      });
      if (!confirmed) return;
      const result = await removeWorktree(entry.path);
      if (!result) showToast(() => t("worktree.operationFailed"));
      else if (result.detail) showToast(() => result.detail ?? t("worktree.operationFailed"));
      else if (result.reason) showToast(() => protectionText(result.reason) ?? t("worktree.operationFailed"));
      await refresh();
    } finally {
      busy.set(false);
    }
  };

  return (
    <>
      <View testID="settings-managed-worktrees">
        <Target entry={manage}>
        <SettingGroup label={t("settings.worktree.manage")} trailing={<Button label={t("worktree.refresh")} onPress={() => void refresh(true)} />}>
          <If when={listStatus() === "loading"}><SettingRow title={t("worktree.loading")} /></If>
          <If when={listStatus() === "error"}>
            <SettingRow title={t("worktree.listFailed")} description={listed() ? t("worktree.listStale") : undefined} />
          </If>
          <If when={listStatus() === "ready" && !listed()?.groups.length}><SettingRow title={t("worktree.empty")} /></If>
        </SettingGroup>
        </Target>
        <If when={listStatus() === "ready" && focusedWorktree() && !groups().some((group) =>
          group.worktrees.some((entry) => entry.path === focusedWorktree()))}>
          <SettingGroup><SettingRow title={t("worktree.focusMissing")} description={focusedWorktree() ?? undefined} /></SettingGroup>
        </If>
        <If when={!focusedWorktree() ? listed()?.storage : null}>{(storage) => <StorageOverview storage={storage()} />}</If>
        <Each of={groups()} key={(group) => group.projectId ?? ""}>
          {(group) => (
            <SettingGroup label={group().projectName ?? t("worktree.unknownProject")}
              trailing={<If when={group().projectId}>
                {(projectId) => <View class="flex-row flex-wrap gap-2">
                  <Button label={t("worktree.cache.clearProject")} variant="outline" disabled={busy()
                    || !group().worktrees.some((entry) => (entry.reclaimableBytes ?? 0) > 0 && entry.cacheProtection == null)}
                    onPress={() => void clearCaches(undefined, projectId())} />
                  <Button label={t("worktree.bulk.open")} variant="outline" disabled={busy()}
                    testID={`worktree-bulk-${projectId()}`} onPress={() => void previewBulk(projectId())} />
                </View>}
              </If>}>
              <Each of={group().worktrees} key={(entry) => entry.path}>
                {(entry) => <WorktreeRow entry={entry()} busy={busy()} remove={() => void remove(entry())}
                  clearCache={() => void clearCaches(entry().path)} />}
              </Each>
            </SettingGroup>
          )}
        </Each>
      </View>
      <If when={focusedWorktree() ? listed()?.storage : null}>{(storage) => <StorageOverview storage={storage()} />}</If>
      <Dialog open={bulk() !== null} title={bulk()?.results ? t("worktree.bulk.report") : t("worktree.bulk.title")}
        closeLabel={t("common.close")} testID="worktree-bulk-dialog" onOpen={() => {}}
        onOpenChange={(open) => { if (!open && !busy()) bulk.set(null); }}
        actions={<>
          <Button label={bulk()?.results ? t("common.close") : t("common.cancel")}
            disabled={busy()} onPress={() => bulk.set(null)} />
          <If when={!bulk()?.results}>
            <Button variant="danger" testID="worktree-bulk-confirm" label={t("worktree.remove")}
              disabled={busy() || !bulk()?.entries.some((entry) => entry.ticket)}
              onPress={() => void confirmBulk()} />
          </If>
        </>}>
        <If when={bulk()?.results} else={<>
          <If when={!bulk()?.entries.length}><Txt>{t("worktree.empty")}</Txt></If>
          <Each of={bulk()?.entries ?? []} key={(entry) => entry.path}>
            {(entry) => <SettingRow title={entry().branch ?? t("worktree.branchUnknown")} description={entry().path}
              detail={<Txt size="small">{entry().ticket ? t("worktree.bulk.willRemove")
                : protectionText(entry().reason) || t("worktree.bulk.willKeep")}</Txt>} />}
          </Each>
        </>}>
          {(results) => <Each of={results()} key={(entry) => entry.path}>
            {(entry) => <SettingRow title={entry().path}
              description={entry().detail || protectionText(entry().reason) || outcomes[entry().outcome]()} />}
          </Each>}
        </If>
      </Dialog>
      <If when={cacheReport()}>{(report) => <CacheReport report={report()} />}</If>
      <If when={listed()?.buildCacheDirectories.length}>
        <SettingGroup><SettingRow title={t("worktree.cache.directoryTitle")} description={t("worktree.cache.directories", {
          directories: listed()?.buildCacheDirectories.join(", ") ?? "",
        })} /></SettingGroup>
      </If>
      <CleanupRules busy={busy()} run={() => void run()} />
      <If when={worktreeCleanupReport() ?? listed()?.lastRun}>{(report) => <CleanupReport report={report()} />}</If>
      <If when={settings().worktreeCleanup.storageBudgetGb != null
        ? (listed()?.lastAutomaticRun?.at ?? 0) > (listed()?.lastRun?.at ?? 0)
          ? listed()?.lastAutomaticRun?.budget : (worktreeCleanupReport() ?? listed()?.lastRun)?.budget
        : null}>
        {(budget) => <BudgetReport budget={budget()} />}
      </If>
    </>
  );
}
