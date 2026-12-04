import { effect, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, tn } from "../../../i18n/format";
import { environmentOf, LOCAL, openThread, settings, source } from "../../../store/client";
import {
  managedWorktrees, removeWorktree, runWorktreeCleanup, saveWorktreeCleanup, worktreeCleanupReport,
  type ManagedWorktreeView, type WorktreeCleanupCause, type WorktreeCleanupReportView,
  type WorktreeKeepWhen, type WorktreeListView, type WorktreeProtection, type WorktreeRemovalOutcome,
} from "../../../store/worktrees";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { Select } from "../../../ui/Select";
import { SettingGroup, SettingRow } from "../../../ui/Setting";
import { Switch } from "../../../ui/Switch";
import { TextField } from "../../../ui/TextField";
import { Txt } from "../../../ui/Txt";
import { showToast } from "../../../ui/Toast";
import { askConfirm } from "../../shell/confirm";
import { persist, reveal } from "../../shell/feedback";
import { setSettingsOpen } from "../../shell/state";

const protections: Record<WorktreeProtection, () => string> = {
  symlink: () => t("worktree.protection.symlink"),
  outsideManaged: () => t("worktree.protection.outsideManaged"),
  notLinked: () => t("worktree.protection.notLinked"),
  external: () => t("worktree.protection.external"),
  nestedRepository: () => t("worktree.protection.nestedRepository"),
  dirty: () => t("worktree.protection.dirty"),
  ignoredFiles: () => t("worktree.protection.ignoredFiles"),
  running: () => t("worktree.protection.running"),
  sessionOpen: () => t("worktree.protection.sessionOpen"),
  terminalOpen: () => t("worktree.protection.terminalOpen"),
  shared: () => t("worktree.protection.shared"),
  unmerged: () => t("worktree.protection.unmerged"),
  defaultBranchUnknown: () => t("git.action.error.defaultBranchUnknown"),
  operationInProgress: () => t("worktree.protection.operationInProgress"),
  locked: () => t("worktree.protection.locked"),
  orphan: () => t("worktree.protection.orphan"),
  containsProject: () => t("worktree.protection.containsProject"),
  inspectionFailed: () => t("worktree.protection.inspectionFailed"),
  noRule: () => t("worktree.protection.noRule"),
  changedSinceCheck: () => t("worktree.protection.changedSinceCheck"),
  creationInterrupted: () => t("worktree.protection.creationInterrupted"),
};

const outcomes: Record<WorktreeRemovalOutcome, () => string> = {
  removed: () => t("worktree.cleanup.removed"),
  kept: () => t("worktree.cleanup.kept"),
  failed: () => t("worktree.cleanup.failed"),
};

const causes: Record<WorktreeCleanupCause, () => string> = {
  manual: () => t("worktree.cleanup.manual"),
  threadDeleted: () => t("worktree.cleanup.threadDeleted"),
  inactive: () => t("worktree.cleanup.inactive"),
  settled: () => t("worktree.cleanup.settled"),
  merged: () => t("worktree.cleanup.merged"),
  unchanged: () => t("worktree.cleanup.unchanged"),
};

function protectionText(reason: WorktreeProtection | null | undefined): string {
  return reason ? protections[reason]() : "";
}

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
  value?: number | null;
  disabled: boolean;
  save: (value: number | null) => void;
}) {
  const draft = signal(false);
  const enabled = () => props.value != null || draft();
  effect(() => { if (props.value != null) draft.set(false); });
  const save = (value: string) => {
    const days = Number(value.trim());
    if (!value.trim() || !Number.isInteger(days) || days < props.minimum || days > 3650) {
      showToast(() => t("worktree.cleanup.invalidDays"));
      return;
    }
    props.save(days);
  };
  return (
    <SettingRow title={props.label} description={enabled() ? t("worktree.cleanup.daysHint") : undefined}>
      <If when={enabled()} else={<Txt size="small" tone="3">{t("worktree.cleanup.off")}</Txt>}>
        <TextField testID={props.minimum === 1 ? "worktree-cleanup-after-days" : "worktree-cleanup-settled-days"}
          width="small" label={props.label} value={String(props.value ?? 8)} placeholder=""
          disabled={props.disabled} autoFocus={draft()} submitOnly onCommit={save} />
      </If>
      <Switch testID={props.minimum === 1 ? "worktree-cleanup-enable-inactive" : undefined} label={props.label} checked={enabled()} disabled={props.disabled} onChange={(on) => {
        draft.set(on);
        if (!on && props.value != null) props.save(null);
      }} />
    </SettingRow>
  );
}

function CleanupRules(props: { busy: boolean; run: () => void }) {
  const rules = () => settings().worktreeCleanup;
  const disabled = () => source() !== "live" || props.busy;
  const advanced = signal(false);
  return (
    <SettingGroup label={t("worktree.cleanup.label")}>
      <SettingRow title={t("worktree.cleanup.onDelete")}>
        <Switch testID="worktree-cleanup-on-delete" label={t("worktree.cleanup.onDelete")} disabled={disabled()}
          checked={rules().onDelete} onChange={(onDelete) => persist(saveWorktreeCleanup({ onDelete }))} />
      </SettingRow>
      <SettingRow title={t("worktree.cleanup.onMerge")}>
        <Switch label={t("worktree.cleanup.onMerge")} disabled={disabled()}
          checked={rules().onMerge} onChange={(onMerge) => persist(saveWorktreeCleanup({ onMerge }))} />
      </SettingRow>
      <RetentionRule label={t("worktree.cleanup.afterDays")} minimum={1} value={rules().afterDays}
        disabled={disabled()} save={(afterDays) => persist(saveWorktreeCleanup({ afterDays }))} />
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
  );
}

function storageSize(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${unit === 0 ? value : value.toFixed(1)} ${units[unit]}`;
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
              <If when={entry().checkedBaseRef}>{(ref) => <Txt size="small" tone="3">{t("worktree.checkedBase", { ref: ref() })}</Txt>}</If>
              <If when={entry().detail}>{(text) => <Txt size="code" tone="3">{text()}</Txt>}</If>
              <If when={entry().threadTitles.length > 0}>
                <Txt size="small" tone="3">{entry().threadTitles.join(" · ")}</Txt>
              </If>
            </View>} />
        )}
      </Each>
      <If when={report().omittedCount > 0}>
        <SettingRow title={tn("worktree.cleanup.omitted", report().omittedCount)} />
      </If>
    </SettingGroup>
  );
}

function WorktreeRow(props: { entry: ManagedWorktreeView; busy: boolean; remove: () => void }) {
  const entry = () => props.entry;
  const badge = () => entry().protection;
  const status = () => protectionText(badge()) || t("worktree.status.available");
  return (
    <SettingRow testID={`managed-worktree-${entry().path}`} title={entry().branch ?? (entry().branchVerified ? t("envbar.detached") : t("worktree.branchUnknown"))} description={entry().path}
      detail={
        <View class="items-start gap-1">
          <Txt size="small" tone={badge() ? "warning" : "3"}>{status()}</Txt>
          <If when={entry().orphan && badge() !== "orphan"}><Txt size="small" tone="3">{t("worktree.protection.orphan")}</Txt></If>
          <Txt size="small" tone="3">{entry().allocatedBytes == null
            ? t("worktree.sizeUnknown") : storageSize(entry().allocatedBytes ?? 0)}</Txt>
          <If when={entry().checkedBaseRef}>{(ref) => <Txt size="small" tone="3">{t("worktree.checkedBase", { ref: ref() })}</Txt>}</If>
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
      <Button variant="outline" testID={`remove-worktree-${entry().path}`} label={t("worktree.remove")}
        disabled={props.busy || badge() != null || source() !== "live"} onPress={props.remove} />
    </SettingRow>
  );
}

export function WorktreeManagement() {
  const listed = signal<WorktreeListView | null>(null);
  const listStatus = signal<"loading" | "ready" | "error">("loading");
  const busy = signal(false);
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

  const remove = async (entry: ManagedWorktreeView) => {
    if (busy()) return;
    busy.set(true);
    try {
      const confirmed = await askConfirm({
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
      else if (result.reason) showToast(protections[result.reason]);
      await refresh();
    } finally {
      busy.set(false);
    }
  };

  return (
    <>
      <View testID="settings-managed-worktrees">
        <SettingGroup label={t("settings.worktree.manage")} trailing={<Button label={t("worktree.refresh")} onPress={() => void refresh(true)} />}>
          <If when={listStatus() === "loading"}><SettingRow title={t("worktree.loading")} /></If>
          <If when={listStatus() === "error"}>
            <SettingRow title={t("worktree.listFailed")} description={listed() ? t("worktree.listStale") : undefined} />
          </If>
          <If when={listStatus() === "ready" && !listed()?.groups.length}><SettingRow title={t("worktree.empty")} /></If>
        </SettingGroup>
        <Each of={listed()?.groups ?? []} key={(group) => group.projectId ?? ""}>
          {(group) => (
            <SettingGroup label={group().projectName ?? t("worktree.unknownProject")}>
              <Each of={group().worktrees} key={(entry) => entry.path}>
                {(entry) => <WorktreeRow entry={entry()} busy={busy()} remove={() => void remove(entry())} />}
              </Each>
            </SettingGroup>
          )}
        </Each>
      </View>
      <CleanupRules busy={busy()} run={() => void run()} />
      <If when={worktreeCleanupReport() ?? listed()?.lastRun}>{(report) => <CleanupReport report={report()} />}</If>
    </>
  );
}
