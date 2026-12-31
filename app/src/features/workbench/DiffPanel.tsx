import { cleanup, computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { sustained, task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { windowFocused } from "../../lib/windowFocus";
import { currentThread, currentTurns } from "../../store/selection";
import type { FailureCode, GitDiffView, GitFileStatus, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { ChoiceItem, Menu, MenuIconTrigger, MenuList, MenuNote, MenuSeparator, MenuTrigger, SubMenu } from "../../ui/Menu";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { RefreshButton } from "../../ui/RefreshButton";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { clearSelectedFile, openFileInWorkbench, selectedFile } from "../../shared/panes";
import { shortcuts } from "../../shared/shortcuts";
import { DiffCounts } from "../../shared/DiffCounts";
import { failureText } from "../../shared/failures";
import { stageTexts, worktreeMessages } from "../thread/WorktreeSetup";
import {
  answered, baseFor, baseHint, commit, diffError, diffOffline, diffRequest, displayedDiffKey, displayedPlace,
  emptyText, firstLoadFinished, fromHunks, hasCheckpoints, history, largeFiles, load, loadLargeHere,
  loaded, loadedAt, loading, loadMenus, panelTurns, refs, requestDiffScope, retainDisplayedDiff, scope, scopeLabel, scopeLabels, selectDiffBase,
  selectionFallback, totals, turnId, validateDiffSelection,
} from "./diff";
import { availableCheckout, summaryOf } from "./git";
import { GitActions } from "./GitActions";
import { DiffFileList, DiffSkeleton, fileSelectionRecord, keepUnchanged, patchFiles, startsClosed, useDiffFiles, type FileSelection, type PaneFile } from "./DiffFiles";
import { diffPrefs } from "../../shared/diffPrefs";
import { bindDiffCommands, diffLayout, diffOptions, DiffOptionsMenu, widePane } from "./DiffOptions";
import { ChangedFileItems } from "./FileItems";
import { workspaceFile } from "./FileView";
import { patchesByPath } from "./patch";
import { SelectionMenu } from "./SelectionMenu";
import { trackSelection } from "./selectionState";

function ScopeMenu() {
  const again = task(() => loadMenus("commits"));
  const turns = computed(panelTurns);
  const turnNumbers = computed(() => new Map(currentTurns().map((turn, index) => [turn.turnId, index + 1])));
  const commits = () => history()?.commits ?? [];
  const commitsNote = () => {
    if (commits().length || history()?.error) return undefined;
    if (history()) return t("diff.scope.noCommits");
    return diffOffline() ? t("refresh.offline") : undefined;
  };
  return (
    <Menu label={t("diff.scope.label")} onOpenChange={(open) => { if (open) void loadMenus("commits"); }} trigger={<MenuTrigger variant="toolbar" label={scopeLabel()} labels={scopeLabels()} cut testID="diff-scope-trigger" />}>
      <ChoiceItem label={t("diff.scope.base")} checked={scope() === "base"} testID="diff-scope-base" onSelect={() => requestDiffScope("base")} />
      <ChoiceItem label={t("diff.scope.uncommitted")} checked={scope() === "uncommitted"} testID="diff-scope-uncommitted" onSelect={() => requestDiffScope("uncommitted")} />
      <ChoiceItem label={t("diff.scope.latestTurn")} checked={scope() === "turn" && turnId() === null} testID="diff-scope-turn" onSelect={() => requestDiffScope("turn")} />
      <If when={hasCheckpoints()}>
        <ChoiceItem label={t("diff.scope.thread")} checked={scope() === "thread"} testID="diff-scope-thread" onSelect={() => requestDiffScope("thread")} />
      </If>
      <If when={turns().some((id) => id !== currentTurns().at(-1)?.turnId)}>
        <SubMenu icon={null} label={t("diff.scope.turns")}>
          <Each of={[...turns()].reverse()}>
            {(id) => (
              <ChoiceItem
                label={t("diff.scope.turnNumber", { n: String(turnNumbers().get(id())) })}
                checked={scope() === "turn" && turnId() === id()}
                onSelect={() => requestDiffScope("turn", id())}
              />
            )}
          </Each>
        </SubMenu>
      </If>
      <SubMenu wide icon={null} label={t("diff.scope.commits")} testID="diff-scope-commits">
        <MenuList waiting={!history() && !diffOffline()} label={t("diff.loadingHistory")} testID="diff-commits">
          <Each of={commits()} key={(entry) => entry.sha}>
            {(entry) => (
              <ChoiceItem
                label={entry().subject}
                description={entry().short}
                checked={scope() === "commit" && commit()?.sha === entry().sha}
                onSelect={() => {
                  commit.set(entry());
                  requestDiffScope("commit");
                }}
              />
            )}
          </Each>
          <If when={history()?.error}>
            <ChoiceItem label={t("diff.retryHistory")} busy={again.busy()} closeOnSelect={false} onSelect={() => void again()} />
          </If>
          <If when={commitsNote()}>{(text) => <MenuNote text={text()} />}</If>
        </MenuList>
      </SubMenu>
    </Menu>
  );
}

function BaseMenu(props: { thread: ThreadView }) {
  const again = task(() => loadMenus("refs"));
  const current = () => {
    const last = selectionFallback() ? undefined : loaded()?.baseRef;
    return baseFor(props.thread) ?? baseHint(props.thread) ?? refs()?.defaultBase ?? last ?? "";
  };
  const choose = (name: string | null) => selectDiffBase(props.thread, name ?? undefined);
  return (
    <View class="min-w-0 shrink flex-row items-center">
      <Menu wide label={t("diff.base")} onOpenChange={(open) => { if (open) void loadMenus("refs"); }} trigger={<MenuTrigger variant="toolbar" leading={<Txt size="small" tone="4">{t("diff.against")}</Txt>} label={current() || t("diff.auto")} cut testID="diff-base-trigger" />}>
        <ChoiceItem label={t("diff.auto")} description={refs()?.defaultBase ?? baseHint(props.thread) ?? undefined} checked={baseFor(props.thread) === undefined} onSelect={() => choose(null)} />
        <MenuSeparator />
        <MenuList waiting={!refs() && !diffOffline()} label={t("diff.base")} testID="diff-bases">
          <Each of={(refs()?.branches ?? []).slice(0, 40)} key={(entry) => entry.name}>
            {(entry) => <ChoiceItem label={entry().name} checked={baseFor(props.thread) === entry().name} onSelect={() => choose(entry().name)} />}
          </Each>
          <If when={refs()?.error}>
            <ChoiceItem label={t("diff.retryRefs")} busy={again.busy()} closeOnSelect={false} onSelect={() => void again()} />
          </If>
          <If when={!refs() && diffOffline()}><MenuNote text={t("refresh.offline")} /></If>
        </MenuList>
      </Menu>
    </View>
  );
}


const statuses: Record<GitFileStatus, PaneFile["status"]> = {
  added: "added", deleted: "deleted", modified: "modified", renamed: "renamed", untracked: "added", conflicted: "modified",
};

const files = computed<PaneFile[]>((last: PaneFile[] | undefined) => {
  const result = loaded();
  return result ? keepUnchanged(paneFiles(result), last) : [];
});

function paneFiles(result: GitDiffView): PaneFile[] {
  if (!result.files.length) return patchFiles(result.patch);
  const patches = patchesByPath(result.patch);
  return result.files.flatMap((file) => {
    const extra = largeFiles().get(file.path);
    const patch = patches.get(file.path) ?? (extra?.kind === "loaded" ? extra.patch : "");
    const status = statuses[file.status];
    if (!patch && !file.tooLarge && !file.binary && !file.additions && !file.deletions) return [];
    return [{ path: file.path, patch, status, added: file.additions, deleted: file.deletions, tooLarge: file.tooLarge }];
  });
}

function LargeFileRow(props: { file: PaneFile }) {
  const state = () => largeFiles().get(props.file.path)?.kind;
  const busy = () => state() === "loading";
  return (
    <View class="h-7 flex-row items-center gap-2 pl-10 pr-2.5" testID={`diff-large-${props.file.path}`}>
      <View class="min-w-0 flex-1">
        <StatusLine status={state() === "error" ? errorStatus(t("diff.unavailable")) : null} hint={t("diff.tooLarge")} />
      </View>
      <Button label={state() === "error" ? t("files.retry") : t("diff.loadFile")} labels={[t("files.retry"), t("diff.loadFile")]} size="small"
        variant="outline" busy={busy()} disabled={busy() || diffOffline()} onPress={() => loadLargeHere(props.file.path)} />
    </View>
  );
}

const totalsPane = 420;

type Collapsed = { all?: boolean; paths: Map<string, boolean> };
const collapsed = signal(new Map<string, Collapsed>());

function snapshotStats(thread: ThreadView | undefined) {
  if (!thread || baseFor(thread)) return undefined;
  const overview = summaryOf(thread);
  const state = thread.gitStatus;
  if (scope() === "uncommitted" && state) return {
    count: state.dirtyFiles, added: state.workingTree?.insertions ?? 0, removed: state.workingTree?.deletions ?? 0,
  };
  if (scope() !== "base") return undefined;
  const lines = state?.branchChanges?.lines;
  return lines && { count: overview?.againstBase.files, added: lines.insertions, removed: lines.deletions };
}

function checkoutNote(thread: ThreadView) {
  if (thread.worktreeSetup) return stageTexts[thread.worktreeSetup]();
  if (thread.worktreeRecovery) return worktreeMessages[thread.worktreeRecovery]();
  if (thread.worktreeRemoved) return t("thread.worktreeUnavailable");
  return t("new.noWorkspace");
}

export function DiffPanel(props: { width: number }) {
  const minimumWidth = () => props.width < widePane;
  const stats = computed(() => loaded() ? { count: files().length, ...totals() } : snapshotStats(currentThread()));
  const viewSelection = signal<{ key: string | null; range: FileSelection } | null>(null);
  const range = () => viewSelection()?.key === displayedDiffKey() ? viewSelection()?.range ?? null : null;
  const select = (value: FileSelection) => viewSelection.set({ key: displayedDiffKey(), range: value });
  const selection = computed(() => fileSelectionRecord(files().find((entry) => entry.path === range()?.path), range()));
  trackSelection(() => "changes", selection);

  const queue = pending();
  let inFlightKey: string | undefined;
  let queuedKey: string | undefined;
  const refresh = () => queue.frame(() => {
    validateDiffSelection();
    const next = diffRequest()?.key;
    if (!next) return;
    if (loading()) {
      if (next !== inFlightKey) queuedKey = next;
      return;
    }
    queuedKey = undefined;
    inFlightKey = next;
    load();
  });
  watch(computed(loading), (busy) => {
    if (!busy && queuedKey === diffRequest()?.key && queuedKey !== undefined) refresh();
  });
  watch(computed(() => diffRequest()?.key), (key) => {
    retainDisplayedDiff();
    if (key) refresh();
    else {
      inFlightKey = undefined;
      queuedKey = undefined;
      queue.cancel();
    }
  });
  watch(windowFocused, (focused) => { if (focused) refresh(); });
  watch(computed(() => currentTurns().at(-1)?.turnId), refresh);
  watch(computed(() => currentThread()?.busy ?? false), (busy) => { if (!busy) refresh(); });
  const skeleton = sustained(() => !loaded() && !diffError() && !diffOffline() && Boolean(diffRequest()), 150);
  const now = signal(Date.now());
  const age = pending();
  watch(computed(() => currentThread()?.busy ? loadedAt() : undefined), (when) => {
    if (when === undefined) return;
    now.set(Date.now());
    age.after(Math.max(0, when + 60_000 - Date.now()), () => now.set(Date.now()));
    return age.cancel;
  });
  const staleSince = () => {
    const last = loadedAt();
    return last !== undefined && (diffError() || (currentThread()?.busy && now() - last >= 60_000)) ? last : undefined;
  };
  const isCollapsed = (file: PaneFile, index: number) => {
    const choices = collapsed().get(displayedDiffKey() ?? "");
    return choices?.paths.get(file.path) ?? choices?.all ?? startsClosed(file, index, files().length);
  };
  const changeCollapsed = (change: (current: Collapsed) => Collapsed) => {
    const key = displayedDiffKey();
    if (key) collapsed.update((map) => new Map(map).set(key, change(map.get(key) ?? { paths: new Map() })));
  };
  const view = useDiffFiles(files, {
    place: displayedPlace,
    closed: isCollapsed,
    set: (path, closed) => {
      changeCollapsed((current) => ({ ...current, paths: new Map(current.paths).set(path, closed) }));
      if (!closed && files().some((file) => file.path === path && file.tooLarge && !file.patch)) loadLargeHere(path);
    },
  });
  const target = computed(() => {
    if (!view.list()) return null;
    const file = selectedFile();
    const conflict = file && scope() === "uncommitted" ? loaded()?.files.find((entry) => entry.status === "conflicted")?.path : null;
    const path = typeof file === "string" ? file : conflict;
    return path && files().some((entry) => entry.path === path) ? path : null;
  });
  watch(computed(() => {
    const path = target();
    return path ? JSON.stringify([displayedDiffKey(), path]) : null;
  }), (key) => {
    const path = target();
    if (key && path) view.reveal(path);
  });
  cleanup(clearSelectedFile);

  const { mode: layoutMode, commands: layout } = diffLayout(minimumWidth);
  const { items: options, tree: treeCommand, panel: treePanel } = diffOptions({
    narrow: minimumWidth, empty: () => !files().length, allClosed: view.allClosed, whitespaceLocked: fromHunks,
    closeAll: (all) => changeCollapsed(() => ({ all, paths: new Map() })),
  });
  const refreshCommand = { shortcut: shortcuts.refreshDiff, disabled: () => diffOffline() || !diffRequest(), run: refresh };
  bindDiffCommands([...layout, ...options, refreshCommand]);

  return (
    <View testID="diff-panel" class="min-h-0 flex-1 flex-col">
      <If when={currentThread()}>
        {(thread) => <PanelBar testID="diff-toolbar">
          <ScopeMenu />
          <If when={scope() === "base"}><BaseMenu thread={thread()} /></If>
          <If when={selectionFallback()} else={
            <If when={props.width >= totalsPane ? stats() : undefined}>
              {(values) => <If when={values().count || values().added || values().removed}>
                <View testID="diff-totals" class="min-w-0 shrink flex-row items-center gap-2">
                  <If when={props.width >= 560 ? values().count : undefined}>
                    {(count) => <Txt size="small" tone="3" lines={1} shrink>{tn("diff.files", count())}</Txt>}
                  </If>
                  <If when={values().added || values().removed}>
                    <DiffCounts added={values().added} removed={values().removed} />
                  </If>
                </View>
              </If>}
            </If>
          }>
            <View testID="diff-scope-fallback" tooltip={<Tip label={t("diff.scopeFallback")} />} class="min-w-0 shrink-0">
              <Txt size="small" tone="warning" lines={1}>{t("diff.scopeFallback")}</Txt>
            </View>
          </If>
          <View class="flex-1" />
          <RefreshButton testID="diff-refresh" label={t("diff.refresh")} refreshing={loading()} offline={diffOffline()}
            staleSince={staleSince()} disabled={refreshCommand.disabled()} onPress={refresh} />
          <If when={selection()}>
            <Menu label={t("context.selectionActions")} trigger={<MenuIconTrigger icon="chat" size="small"
              label={t("context.selectionActions")} testID="diff-selection-actions" />}>
              <SelectionMenu record={selection} testID="diff" />
            </Menu>
          </If>
          <DiffOptionsMenu layout={layout} items={options} />
          <IconButton icon="file-tree" size="small" label={treeCommand.label()} disabled={treeCommand.disabled?.()}
            selected={treePanel().shown} onPress={treeCommand.run} testID={treeCommand.id} />
          <GitActions thread={thread()} disabled={!firstLoadFinished()} compact={props.width < 520} />
        </PanelBar>}
      </If>
      <If when={loaded()} else={
        <If when={currentThread()} else={<PanelNote centered text={t("workbench.launcher.noThread")} />}>
          {(thread) => <If when={diffError()} else={
            <If when={!availableCheckout(thread())} else={
              <If when={diffOffline()} else={<If when={skeleton()}><DiffSkeleton count={stats()?.count ?? 5} /></If>}>
                <PanelNote text={failureText("disconnected")} testID="diff-offline" />
              </If>
            }>
              <PanelNote text={checkoutNote(thread())} />
            </If>
          }>
            {(error) => <DiffError error={error()} retry={refresh} />}
          </If>}
        </If>
      }>
        <If when={files().length > 0} else={
          <If when={answered() || !loading()} else={<DiffSkeleton count={stats()?.count ?? 5} />}>
            <PanelNote centered text={emptyText()} testID="diff-empty">
              <If when={(scope() === "turn" || scope() === "thread") && !fromHunks()}>
                <Txt size="small" tone="4" testID="diff-checkpoint-note">{t("diff.checkpointNote")}</Txt>
              </If>
            </PanelNote>
          </If>
        }>
          <If when={loaded()?.truncated}><PanelNote text={t("diff.truncated")} /></If>
          <DiffFileList testID="workbench-diff" state={view} split={layoutMode() === "split"} wrap={diffPrefs().wrapLines} colorScheme={diffPrefs().colorScheme}
            tree={treePanel()} selection={range()} onSelection={select}
            fileItems={(file) => <ChangedFileItems path={file.path} deleted={file.status === "deleted"} subject={workspaceFile(file.path)} open={() => openFileInWorkbench(file.path)} />}
            lineItems={(record) => <SelectionMenu record={() => record} testID="diff-line" />}
            onOpen={(path) => openFileInWorkbench(path)} large={(file) => <LargeFileRow file={file} />} />
        </If>
      </If>
    </View>
  );
}

function DiffError(props: { error: FailureCode; retry: () => void }) {
  const text = () => {
    if (props.error === "notARepository") return t("diff.notRepo");
    if (props.error === "notFound" && (scope() === "turn" || scope() === "thread")) return t("diff.missingCheckpoint");
    return t("diff.unavailable");
  };
  return (
    <View class="flex-row items-center gap-2 py-1.5 pl-4 pr-2.5" testID="diff-error">
      <Txt size="small" tone="warning" grow>{text()}</Txt>
      <Button label={t("files.retry")} variant="outline" size="small" testID="diff-retry" disabled={diffOffline() || loading()} onPress={props.retry} />
    </View>
  );
}
