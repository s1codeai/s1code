import { batch, computed, resource, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../../i18n/locale";
import { toggled } from "../../../lib/collections";
import { inTurn, latest, watch } from "../../../lib/reactive";
import { storageSize, tn } from "../../../i18n/format";
import { canWriteSourceControlIn, hasPermission, isOnline, LOCAL, settingsIn } from "../../../store/session";
import { openThread } from "../../../store/selection";
import {
  clearWorktreeCaches,
  managedWorktrees,
  previewBulkWorktrees,
  removeBulkWorktrees,
  runWorktreeCleanup,
  onWorktreeCleanupIn,
} from "../../../store/worktrees";
import type {
  ActionResult,
  ManagedWorktreeView,
  WorktreeRemovalView,
  WorktreeCacheReportView,
  WorktreeCleanupReportView,
  WorktreeListView,
} from "../../../store/types";
import { corner } from "../../../ui/control";
import { Dialog } from "../../../ui/Dialog";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { ContextMenu, MenuItem, MenuSeparator } from "../../../ui/Menu";
import { RefreshButton } from "../../../ui/RefreshButton";
import { SkeletonRows } from "../../../ui/Skeleton";
import { SettingGroup, SettingRow, SettingRows } from "../../../ui/Setting";
import { settingsTarget } from "../../environments/target";
import { SettingsScope } from "../SettingsScope";
import { SubpageHeader } from "../SubpageHeader";
import { Txt } from "../../../ui/Txt";
import { VirtualRows } from "../../../ui/VirtualRows";
import { confirmAndRun } from "../../../shared/confirm";
import { copyText, reportAsync, reveal, type FailureWording } from "../../../shared/feedback";
import { setSettingsOpen } from "../../../shared/dialogs";
import { shortRef, threadTitle } from "../../../shared/names";
import { protectionText, removeCheckout } from "../worktreeProtection";
import { BudgetReport, CacheReport, CleanupReport, outcomes, StorageOverview } from "./WorktreeReports";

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

function WorktreeRow(props: { envId: string; entry: ManagedWorktreeView; focused: boolean; removing: boolean; clearing: boolean; remove: () => void; clearCache: () => void }) {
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
  const removes = () => entry().removalIncomplete || badge() == null;
  const cleans = () => (entry().reclaimableBytes ?? 0) > 0 && entry().cacheProtection == null;
  const row = () => (
    <SettingRow testID={`managed-worktree-${entry().path}`} title={entry().branch ?? (entry().branchVerified ? t("envbar.detached") : t("worktree.branchUnknown"))} description={entry().path}
      detail={
        <View class="items-start gap-1">
          <If when={props.focused}><Txt testID="managed-worktree-focused" size="small" tone="2">{t("worktree.focused")}</Txt></If>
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
            {(thread) => <Button wrap label={threadTitle(thread())} onPress={() => {
              openThread(thread().threadId, props.envId);
              setSettingsOpen(false);
            }} />}
          </Each>
        </View>
      }>
      <If when={props.envId === LOCAL}>
        <IconButton icon="folder-open" label={desktopText("files.revealInFinder")} onPress={() => reveal(entry().path)} />
      </If>
      <If when={(entry().reclaimableBytes ?? 0) > 0}>
        <Button variant="outline" label={t("worktree.cache.clear")}
          accessibilityLabel={cacheBlocked() ? t("worktree.cache.unavailable", { reason: cacheBlocked() ?? "" }) : undefined}
          busy={props.clearing} disabled={entry().cacheProtection != null || !hasPermission(props.envId, "maintain")}
          testID={`clear-worktree-cache-${entry().path}`} onPress={props.clearCache} />
      </If>
      <Button variant="outline"
        testID={`${entry().removalIncomplete ? "retry-worktree" : "remove-worktree"}-${entry().path}`}
        label={entry().removalIncomplete ? t("worktree.retryRemoval") : t("worktree.remove")} labels={[t("worktree.retryRemoval"), t("worktree.remove")]}
        busy={props.removing} disabled={!removes() || !canWriteSourceControlIn(props.envId)} onPress={props.remove} />
    </SettingRow>
  );
  return (
    <ContextMenu trigger={row()}>
      <If when={props.envId === LOCAL}>
        <MenuItem icon="folder-open" label={desktopText("files.revealInFinder")} testID="worktree-reveal" onSelect={() => reveal(entry().path)} />
      </If>
      <MenuItem icon="copy" label={t("files.copyPath")} testID="worktree-copy-path" onSelect={() => copyText(entry().path, "path")} />
      <MenuSeparator />
      <If when={untracked(cleans)}>
        <MenuItem icon="clear" label={t("worktree.cache.clear")} testID="worktree-clear-cache" busy={props.clearing} disabled={!hasPermission(props.envId, "maintain")} onSelect={props.clearCache} />
      </If>
      <If when={untracked(removes)}>
        <MenuItem icon="trash" label={entry().removalIncomplete ? t("worktree.retryRemoval") : t("worktree.remove")} asks={!entry().removalIncomplete} destructive testID="worktree-remove"
          busy={props.removing} disabled={!canWriteSourceControlIn(props.envId)} onSelect={props.remove} />
      </If>
    </ContextMenu>
  );
}

type ListProps = { parent: string; title: string; path?: string };

export function WorktreeManagement(props: ListProps) {
  return (
    <Each of={[settingsTarget()]} key={(envId) => envId}>
      {(envId) => <MachineWorktrees envId={envId()} parent={props.parent} title={props.title} path={props.path} />}
    </Each>
  );
}

function MachineWorktrees(props: ListProps & { envId: string }) {
  const focusedWorktree = () => props.path ?? null;
  const envId = props.envId;
  const online = () => isOnline(envId);
  const worktreeCleanupReport = signal<WorktreeCleanupReportView | null>(null);
  watch(online, (connected) => {
    worktreeCleanupReport.set(null);
    if (connected) return onWorktreeCleanupIn(envId, (report) => worktreeCleanupReport.set(report ?? null));
  });
  const listed = signal<WorktreeListView | null>(null);
  const bulk = signal<{ projectId: string; results?: WorktreeRemovalView[] } | null>(null);
  const cacheReport = signal<WorktreeCacheReportView | null>(null);
  const reading = signal(true);
  const broken = signal(false);
  const readAt = signal<number | null>(null);
  const jobs = signal<ReadonlySet<string>>(new Set());
  const doing = (job: string) => jobs().has(job);
  const failed: FailureWording = (_, detail) => detail || t("worktree.operationFailed");
  const groups = computed(() => {
    const focused = focusedWorktree();
    const current = listed()?.groups ?? [];
    if (!focused) return current;
    const [target] = current.flatMap((group) => {
      const entry = group.worktrees.find((candidate) => candidate.path === focused);
      return entry ? [{ ...group, worktrees: [entry, ...group.worktrees.filter((candidate) => candidate.path !== focused)] }] : [];
    });
    return target ? [target, ...current.filter((group) => group.projectId !== target.projectId)] : current;
  });
  const listRequest = latest();
  const refresh = async (refreshSizes = false) => {
    if (!online()) return;
    const fresh = listRequest();
    reading.set(true);
    const list = await managedWorktrees(envId, refreshSizes).catch(() => null);
    if (!fresh()) return;
    batch(() => {
      reading.set(false);
      broken.set(!list);
      if (!list) return;
      listed.set(list);
      readAt.set(Date.now());
    });
  };
  watch(() => [worktreeCleanupReport(), settingsIn(envId), online()] as const, ([, current, connected]) => {
    if (connected && typeof current.worktreesDirectory === "string") return void refresh();
    listRequest();
    batch(() => {
      reading.set(false);
      broken.set(true);
    });
  });

  const work = async (job: string, action: () => Promise<ActionResult>): Promise<ActionResult> => {
    if (untracked(() => doing(job))) return { ok: true };
    jobs.update((all) => toggled(all, job, true));
    try {
      return await inTurn(`worktrees ${envId}`, async () => {
        const result = await action();
        await refresh();
        return result;
      });
    } finally {
      jobs.update((all) => toggled(all, job, false));
    }
  };

  const run = () => reportAsync(work("clean", async () => ({ ok: !!await runWorktreeCleanup(envId) })), failed);

  const clearCaches = (path?: string, projectId?: string) => reportAsync(work(`cache ${path ?? projectId}`, async () => {
    const cleared = await clearWorktreeCaches(envId, path, projectId);
    if (cleared) cacheReport.set(cleared);
    return { ok: !!cleared };
  }), failed);

  const canReview = () => hasPermission(envId, "filesRead") && canWriteSourceControlIn(envId);
  const preview = resource(computed(() => canReview() && !bulk()?.results ? bulk() : null), async (request) => ({
    request, entries: await previewBulkWorktrees(envId, request.projectId),
  }));
  const entries = () => {
    const view = preview();
    return canReview() && !preview.loading() && !preview.error() && view?.request === bulk() ? view?.entries : undefined;
  };
  const canRemove = () => entries()?.some((entry) => entry.ticket) === true;

  const confirmBulk = async () => {
    const pending = bulk();
    const reviewed = entries();
    if (!pending || pending.results || !reviewed || !canRemove()) return;
    await reportAsync(work("bulk", async () => {
      const results = await removeBulkWorktrees(envId, pending.projectId, reviewed);
      if (results && bulk() === pending) bulk.set({ ...pending, results });
      return { ok: !!results };
    }), failed);
  };

  const remove = (entry: ManagedWorktreeView) => {
    const takeAway = () => work(`remove ${entry.path}`, () => removeCheckout(entry.path, envId));
    if (entry.removalIncomplete) return void reportAsync(takeAway(), failed);
    void confirmAndRun({
      title: t("worktree.removeTitle"),
      target: { icon: "folder", name: entry.path },
      body: t("worktree.removeHint"),
      action: t("worktree.remove"),
      destructive: true,
      atOnce: true,
    }, takeAway, failed);
  };

  const budgetReport = () => {
    if (settingsIn(envId).worktreeCleanup.storageBudgetGb == null) return null;
    const automatic = listed()?.lastAutomaticRun;
    if ((automatic?.at ?? 0) > (listed()?.lastRun?.at ?? 0)) return automatic?.budget;
    return (worktreeCleanupReport() ?? listed()?.lastRun)?.budget;
  };

  return (
    <>
      <SubpageHeader parent={props.parent} title={props.title} trailing={
        <>
          <SettingsScope />
          <RefreshButton label={t("worktree.refresh")} refreshing={reading()} offline={!online()}
            staleSince={broken() ? readAt() : null} onPress={() => void refresh(true)} testID="worktree-refresh" />
          <Button variant="outline" testID="worktree-cleanup-run" disabled={!hasPermission(envId, "maintain") || !settingsIn(envId).worktreeCleanup.enabled}
            label={t("settings.worktree.cleanNow")} busy={doing("clean")} onPress={() => void run()} />
        </>
      } />
      <View testID="settings-managed-worktrees">
        <If when={!listed()?.groups.length}>
          <SettingGroup>
            <If when={listed()} else={
              <If when={broken()} else={<SkeletonRows look="setting" count={4} label={t("worktree.loading")} testID="worktree-loading" />}>
                <SettingRow title={online() ? t("worktree.listFailed") : t("failure.disconnected")} testID="worktree-list-failed" />
              </If>
            }>
              <SettingRow title={t("worktree.empty")} />
            </If>
          </SettingGroup>
        </If>
        <If when={listed() && focusedWorktree() && !groups().some((group) =>
          group.worktrees.some((entry) => entry.path === focusedWorktree()))}>
          <SettingGroup><SettingRow title={t("worktree.focusMissing")} description={focusedWorktree() ?? undefined} /></SettingGroup>
        </If>
        <If when={!focusedWorktree() ? listed()?.storage : null}>{(storage) => <StorageOverview storage={storage()} />}</If>
        <Each of={groups()} key={(group) => group.projectId ?? ""}>
          {(group) => (
            <SettingGroup label={group().projectName ?? t("worktree.unknownProject")}
              trailing={<If when={group().projectId}>
                {(projectId) => <View class="flex-row flex-wrap gap-2">
                  <Button label={t("worktree.cache.clearProject")} variant="outline" busy={doing(`cache ${projectId()}`)} disabled={!hasPermission(envId, "maintain")
                    || !group().worktrees.some((entry) => (entry.reclaimableBytes ?? 0) > 0 && entry.cacheProtection == null)}
                    onPress={() => void clearCaches(undefined, projectId())} />
                  <Button label={t("worktree.bulk.open")} variant="outline" disabled={!canReview()}
                    testID={`worktree-bulk-${projectId()}`} onPress={() => bulk.set({ projectId: projectId() })} />
                </View>}
              </If>}>
              <VirtualRows each={group().worktrees} keyExtractor={entry => entry.path} estimatedItemSize={144}>
                {(entry) => <WorktreeRow envId={envId} entry={entry()} focused={focusedWorktree() === entry().path}
                  removing={doing(`remove ${entry().path}`)} clearing={doing(`cache ${entry().path}`)} remove={() => remove(entry())}
                  clearCache={() => void clearCaches(entry().path)} />}
              </VirtualRows>
            </SettingGroup>
          )}
        </Each>
      </View>
      <If when={focusedWorktree() ? listed()?.storage : null}>{(storage) => <StorageOverview storage={storage()} />}</If>
      <Dialog open={bulk() !== null} title={bulk()?.results ? t("worktree.bulk.report") : t("worktree.bulk.title")}
        size="wide" busy={doing("bulk")} dismissLabel={bulk()?.results ? t("common.close") : t("common.cancel")}
        testID="worktree-bulk-dialog"
        onOpenChange={(open) => { if (!open) bulk.set(null); }}
        onSubmit={() => { if (!bulk()?.results) void confirmBulk(); }}
        actions={
          <If when={!bulk()?.results}>
            <Button variant="danger" testID="worktree-bulk-confirm" label={t("worktree.remove")} keys="mod+enter"
              busy={doing("bulk")} disabled={!canRemove()}
              onPress={() => void confirmBulk()} />
          </If>
        }>
        <If when={bulk()?.results} else={<>
          <If when={preview.loading()}><SkeletonRows look="setting" count={3} label={t("worktree.loading")} /></If>
          <If when={!preview.loading() && !entries()}>
            <Txt tone="warning">{online() ? t("worktree.listFailed") : t("failure.disconnected")}</Txt>
          </If>
          <If when={entries()?.length === 0}><Txt tone="3">{t("worktree.empty")}</Txt></If>
          <If when={entries()?.length}>
            <Txt size="small" tone="3">{t("worktree.bulk.description")}</Txt>
            <View class={`overflow-hidden border border-line-1 ${corner.box}`}>
              <SettingRows>
                <VirtualRows each={entries() ?? []} keyExtractor={entry => entry.path} estimatedItemSize={88}>
                  {(entry) => <SettingRow title={entry().branch ?? t("worktree.branchUnknown")} description={entry().path}
                    detail={<Txt size="small" tone={entry().ticket ? "destructive" : "3"}>{entry().ticket ? t("worktree.bulk.willRemove")
                      : protectionText(entry().reason) || t("worktree.bulk.willKeep")}</Txt>} />}
                </VirtualRows>
              </SettingRows>
            </View>
          </If>
        </>}>
          {(results) => (
            <View class={`overflow-hidden border border-line-1 ${corner.box}`}>
              <SettingRows>
                <VirtualRows each={results()} keyExtractor={entry => entry.path} estimatedItemSize={66}>
                  {(entry) => <SettingRow title={entry().path}
                    description={entry().detail || protectionText(entry().reason) || outcomes[entry().outcome]()} />}
                </VirtualRows>
              </SettingRows>
            </View>
          )}
        </If>
      </Dialog>
      <If when={cacheReport()}>{(shown) => <CacheReport report={shown()} />}</If>
      <If when={listed()?.buildCacheDirectories.length}>
        <SettingGroup><SettingRow title={t("worktree.cache.directoryTitle")} description={t("worktree.cache.directories", {
          directories: listed()?.buildCacheDirectories.join(", ") ?? "",
        })} /></SettingGroup>
      </If>
      <If when={worktreeCleanupReport() ?? listed()?.lastRun}>{(shown) => <CleanupReport report={shown()} />}</If>
      <If when={budgetReport()}>
        {(budget) => <BudgetReport budget={budget()} />}
      </If>
    </>
  );
}
