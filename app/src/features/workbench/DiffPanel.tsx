import { computed, keymap, List, signal, token, View, type ListRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { sustained, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { windowFocused } from "../../lib/windowFocus";
import { currentThread, currentTurns } from "../../store/selection";
import { saveDiffSettings } from "../../store/settings";
import type { DiffLayout, FailureCode, GitFileStatus, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Kbd } from "../../ui/Kbd";
import { Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator, MenuTrigger, SubMenu } from "../../ui/Menu";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { PatchView, type DiffFile, type DiffLineRange, type DiffViewRef } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import { RefreshButton } from "../../ui/RefreshButton";
import { errorStatus, StatusLine } from "../../ui/Status";
import { SkeletonBar } from "../../ui/Skeleton";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { scrollbarTheme } from "../../ui/scrollbar";
import { searchOpen } from "../../shared/dialogs";
import { persist } from "../../shared/feedback";
import { openFileInWorkbench, selectedFile } from "../../shared/panes";
import { shortcuts } from "../../shared/shortcuts";
import { DiffCounts } from "../../shared/DiffCounts";
import { CopyIconButton } from "../../shared/CopyButton";
import { diffLines } from "../forge/diffLines";
import { baseName } from "../thread/paths";
import { stageTexts, worktreeMessages } from "../thread/WorktreeSetup";
import { fileMarks, WorkbenchDiffFileTree } from "./DiffFileTree";
import {
  baseFor, baseHint, commit, diffEnvironment, diffError, diffOffline, diffRequest, diffSettings, displayedDiffKey,
  emptyText, firstLoadFinished, fromHunks, hasCheckpoints, history, ignoreWhitespace, largeFiles, load, loadLargeHere,
  loaded, loadedAt, loading, loadMenus, panelTurns, refs, requestDiffScope, retainDisplayedDiff, scope, scopeLabel, selectDiffBase,
  selectionFallback, totals, tree, turnId, validateDiffSelection, whitespaceOverride, wrapLines, wrapOverride,
} from "./diff";
import { availableCheckout, summaryOf } from "./git";
import { GitActions } from "./GitActions";
import { diffChunkPath, hunkGaps, patchChunks, patchLineTotals } from "./patch";
import { SelectionMenu } from "./SelectionMenu";
import { diffSelection } from "./selection";
import { trackSelection } from "./selectionState";

function ScopeMenu(props: { retry: () => void }) {
  const turns = computed(panelTurns);
  const turnNumbers = computed(() => new Map(currentTurns().map((turn, index) => [turn.turnId, index + 1])));
  const commits = () => history()?.commits ?? [];
  const commitsNote = () => {
    if (diffOffline()) return t("refresh.offline");
    return history() ? t("diff.scope.noCommits") : t("diff.loadingHistory");
  };
  return (
    <Menu label={t("diff.scope.label")} onOpenChange={(open) => { if (open) void loadMenus("commits"); }} trigger={<MenuTrigger variant="toolbar" label={scopeLabel()} testID="diff-scope-trigger" />}>
      <MenuItem label={t("diff.scope.base")} checkable checked={scope() === "base"} testID="diff-scope-base" onSelect={() => requestDiffScope("base")} />
      <MenuItem label={t("diff.scope.uncommitted")} checkable checked={scope() === "uncommitted"} testID="diff-scope-uncommitted" onSelect={() => requestDiffScope("uncommitted")} />
      <MenuItem label={t("diff.scope.latestTurn")} checkable checked={scope() === "turn" && turnId() === null} testID="diff-scope-turn" onSelect={() => requestDiffScope("turn")} />
      <If when={hasCheckpoints()}>
        <MenuItem label={t("diff.scope.thread")} checkable checked={scope() === "thread"} testID="diff-scope-thread" onSelect={() => requestDiffScope("thread")} />
      </If>
      <If when={turns().some((id) => id !== currentTurns().at(-1)?.turnId)}>
        <SubMenu label={t("diff.scope.turns")}>
          <Each of={[...turns()].reverse()}>
            {(id) => (
              <MenuItem
                label={t("diff.scope.turnNumber", { n: String(turnNumbers().get(id())) })}
                checkable
                checked={scope() === "turn" && turnId() === id()}
                onSelect={() => requestDiffScope("turn", id())}
              />
            )}
          </Each>
        </SubMenu>
      </If>
      <If when={commits().length > 0}>
        <SubMenu label={t("diff.scope.commits")}>
          <Each of={commits()} key={(entry) => entry.sha}>
            {(entry) => (
              <MenuItem
                label={entry().subject}
                description={entry().short}
                checkable
                checked={scope() === "commit" && commit()?.sha === entry().sha}
                onSelect={() => {
                  commit.set(entry());
                  requestDiffScope("commit");
                }}
              />
            )}
          </Each>
        </SubMenu>
      </If>
      <If when={!commits().length}>
        <If when={history()?.error} else={<MenuNote text={commitsNote()} />}>
          <MenuItem label={t("diff.retryHistory")} onSelect={props.retry} />
        </If>
      </If>
    </Menu>
  );
}

function BaseMenu(props: { thread: ThreadView; retry: () => void }) {
  const current = () => {
    const last = selectionFallback() ? undefined : loaded()?.baseRef;
    return baseFor(props.thread) ?? baseHint(props.thread) ?? refs()?.defaultBase ?? last ?? "";
  };
  const choose = (name: string | null) => selectDiffBase(props.thread, name ?? undefined);
  return (
    <View class="min-w-0 shrink flex-row items-center">
      <Menu label={t("diff.base")} onOpenChange={(open) => { if (open) void loadMenus("refs"); }} trigger={<MenuTrigger variant="toolbar" leading={<Txt size="small" tone="4">{t("diff.against")}</Txt>} label={current() || t("diff.auto")} testID="diff-base-trigger" />}>
        <MenuItem label={t("diff.auto")} description={refs()?.defaultBase ?? undefined} checkable checked={baseFor(props.thread) === undefined} onSelect={() => choose(null)} />
        <If when={refs()?.error}>
          <MenuItem label={t("diff.retryRefs")} onSelect={props.retry} />
        </If>
        <MenuSeparator />
        <Each of={(refs()?.branches ?? []).slice(0, 40)} key={(entry) => entry.name}>
          {(entry) => <MenuItem label={entry().name} checkable checked={baseFor(props.thread) === entry().name} onSelect={() => choose(entry().name)} />}
        </Each>
      </Menu>
    </View>
  );
}

type DiffCommand = {
  id: string;
  label: () => string;
  shortcut: string;
  run: () => void;
  menuLabel?: () => string;
  disabled?: () => boolean;
  selected?: () => boolean;
};

const layoutModes: DiffLayout[] = ["stacked", "split"];
const layoutLabels: Record<DiffLayout, () => string> = {
  stacked: () => t("diff.stacked"),
  split: () => t("diff.split"),
};
const layoutKeys: Record<DiffLayout, string> = {
  stacked: shortcuts.diffStacked,
  split: shortcuts.diffSplit,
};

const widePane = 720;
const fileHeader = "group h-7 w-full min-w-0 flex-row items-center gap-[5px] bg-background pl-[9px] pr-3 hover:bg-surface-2";

type PaneFile = Pick<DiffFile, "path" | "status" | "added" | "deleted"> & { patch: string; tooLarge: boolean };

const statuses: Record<GitFileStatus, DiffFile["status"]> = {
  added: "added", deleted: "deleted", modified: "modified", renamed: "renamed", untracked: "added", conflicted: "modified",
};

const files = computed((): PaneFile[] => {
  const result = loaded();
  if (!result) return [];
  const patches = new Map(patchChunks(result.patch).map((patch) => [diffChunkPath(patch), patch]));
  if (!result.files.length) return [...patches].map(([path, patch]) => {
    const { added, removed } = patchLineTotals(patch);
    return { path, patch, status: "modified", tooLarge: false, added, deleted: removed };
  });
  return result.files.flatMap((file) => {
    const extra = largeFiles().get(file.path);
    const patch = patches.get(file.path) ?? (extra?.kind === "loaded" ? extra.patch : "");
    const status = statuses[file.status];
    if (!patch && !file.tooLarge && !file.binary && !file.additions && !file.deletions) return [];
    return [{ path: file.path, patch, status, added: file.additions, deleted: file.deletions, tooLarge: file.tooLarge }];
  });
});

const countColumnWidth = computed(() => files().reduce((width, file) =>
  Math.max(width, 8 * (1 + String(Math.max(file.added, file.deleted)).length)), 32));

function DiffMenuItems(props: { items: DiffCommand[] }) {
  return (
    <Each of={props.items} key={(item) => item.id}>
      {(item) => <MenuItem label={item().menuLabel?.() ?? item().label()} checkable={item().selected !== undefined} checked={item().selected?.()}
        disabled={item().disabled?.()} trailing={<Kbd keys={item().shortcut} />} checkSlot closeOnSelect={item().selected === undefined}
        onSelect={item().run} testID={item().id} />}
    </Each>
  );
}

function FileHeader(props: { file: PaneFile; collapsed: boolean; onToggle: () => void }) {
  const label = () => props.collapsed ? t("diff.expandFile") : t("diff.collapseFile");
  const name = () => baseName(props.file.path);
  const folder = () => props.file.path.slice(0, -(name().length + 1));
  return (
    <View class={fileHeader} testID={`diff-file-${props.file.path}`}>
      <IconButton icon="chevron-right" turned={!props.collapsed} size={20} iconSize={14}
        label={label()} disabled={!props.file.patch && !props.file.tooLarge}
        onPress={props.onToggle} testID={`diff-file-toggle-${props.file.path}`} />
      <View class="relative min-w-0 flex-1 flex-row items-center gap-1.5">
        <Pressable shape="link" label={props.file.path} tooltip={<Tip label={props.file.path} />} onPress={() => openFileInWorkbench(props.file.path)}>
          <Txt weight="medium" lines={1} shrink strike={props.file.status === "deleted"}>{name()}</Txt>
        </Pressable>
        <Pressable shape="fill" label={label()} disabled={!props.file.patch && !props.file.tooLarge} onPress={props.onToggle}>
          <View class="min-w-0 flex-1">
            <Txt size="small" tone="4" lines={1} ellipsisStart shrink>{folder()}</Txt>
          </View>
        </Pressable>
        <View class="absolute inset-y-0 right-0 justify-center bg-surface-2" classList={{
          "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100": !isNarrow(),
        }}>
          <View class="absolute inset-y-0 -left-2 w-2" style={{
            backgroundImage: `linear-gradient(to right, transparent, ${token("surface-2")})`,
          }} />
          <CopyIconButton size={20} iconSize={14} label={t("files.copyPath")}
            testID={`diff-file-copy-${props.file.path}`} text={() => props.file.path} />
        </View>
      </View>
      <View class="w-4 shrink-0 items-center">
        <Txt size="small" weight="semibold" tone={props.file.status === "modified" ? "4" : fileMarks[props.file.status].tone}>{fileMarks[props.file.status].letter}</Txt>
      </View>
      <DiffCounts added={props.file.added} removed={props.file.deleted} columnWidth={countColumnWidth()} />
    </View>
  );
}

function DiffSkeleton(props: { count: number }) {
  return (
    <View testID="diff-loading" accessibilityLabel={t("diff.loading")}>
      <Each of={Array.from({ length: Math.max(1, Math.min(5, props.count)) }, (_, row) => row)}>
        {(index) => (
          <>
            <View class={fileHeader}>
              <View class="w-5 items-center"><SkeletonBar class="size-2" /></View>
              <SkeletonBar class="h-2 w-24" />
              <SkeletonBar class="h-2 w-20" />
              <View class="flex-1" />
              <SkeletonBar class="h-2 w-4" />
              <SkeletonBar class="h-2 w-8" />
              <SkeletonBar class="h-2 w-8" />
            </View>
            <If when={index() === 0}>
              <Each of={["w-28", "w-44", "w-32", "w-52", "w-40", "w-24", "w-36"]}>
                {(width) => <View class="h-5 flex-row items-center gap-3 pl-9"><SkeletonBar class="h-2 w-4" /><SkeletonBar class={`h-2 ${width()}`} /></View>}
              </Each>
            </If>
          </>
        )}
      </Each>
    </View>
  );
}

type FileSelection = { path: string; side: DiffLineRange["side"]; start: number; end: number };

function DiffCode(props: {
  file: PaneFile; split: boolean; viewportHeight: number; selection: FileSelection | null; onSelection: (value: FileSelection) => void;
}) {
  const height = signal(20);
  const ref = signal<DiffViewRef | null>(null);
  const relocate = pending();
  const lines = computed(() => diffLines([props.file.patch]));
  const gaps = computed(() => hunkGaps(props.file.patch));
  const singleSide = () => props.file.status === "added" || props.file.status === "deleted";
  watch(() => [ref(), lines()] as const, ([view, index]) => {
    if (!view) return;
    relocate.frame(() => {
      const selection = props.selection;
      if (selection?.path !== props.file.path) return;
      const { side } = selection;
      const start = index.index(0, side, selection.start);
      const end = index.index(0, side, selection.end);
      void view.setSelectedLines(start === undefined || end === undefined ? null : { side, start, end });
    });
  });
  watch(computed(() => props.selection?.path), (path) => {
    if (path !== props.file.path) ref()?.setSelectedLines(null);
  });
  return (
    <View class="relative shrink-0 overflow-hidden" style={{ height: Math.min(height(), props.viewportHeight) }}>
      <View class="absolute inset-y-0" classList={{
        "left-0 right-0": !singleSide(),
        "right-0 w-[200%]": props.file.status === "added",
        "left-0 w-[200%]": props.file.status === "deleted",
      }}>
      <PatchView workbench patch={props.file.patch} softWrap={wrapLines()} colorScheme={diffSettings().colorScheme}
        layout={props.split || singleSide() ? "split" : "unified"}
        viewRef={ref.set} onContentHeight={(next) => height.set(Math.max(20, next))}
        onSelectionChange={(range) => {
          if (!range) return;
          const position = lines().range(range);
          if (position) props.onSelection({
            path: props.file.path, side: range.side, start: position.startLine ?? position.line, end: position.line,
          });
        }}
        renderSeparator={(separator) => <View class="h-5 min-w-0 flex-row items-center gap-2 bg-background pl-14 pr-3">
          <If when={gaps()[separator.gap] || separator.header}>
            <Txt size="small" tone="4">{t("diff.hunkSeparator")}</Txt>
          </If>
          <If when={gaps()[separator.gap]}>
            {(count) => <Txt size="small" tone="4">{tn("diff.unchangedLines", count())}</Txt>}
          </If>
          <If when={separator.header}>
            {(context) => <Txt size="small" tone="4" lines={1} shrink>{context()}</Txt>}
          </If>
        </View>}
      />
      </View>
    </View>
  );
}

function LargeFileRow(props: { file: PaneFile }) {
  const state = () => largeFiles().get(props.file.path)?.kind;
  const busy = () => state() === "loading";
  return (
    <View class="h-7 flex-row items-center gap-2 pl-[34px] pr-3" testID={`diff-large-${props.file.path}`}>
      <View class="min-w-0 flex-1">
        <StatusLine status={state() === "error" ? errorStatus(t("diff.unavailable")) : null} hint={t("diff.tooLarge")} />
      </View>
      <Button label={state() === "error" ? t("files.retry") : t("diff.loadFile")} labels={[t("files.retry"), t("diff.loadFile")]} size="small"
        variant="outline" busy={busy()} disabled={busy() || diffOffline()} onPress={() => loadLargeHere(props.file.path)} />
    </View>
  );
}

type FileRow = { file: PaneFile; kind: "header" | "body" };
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
  const selection = computed(() => {
    const current = range();
    if (!current) return null;
    const file = files().find((entry) => entry.path === current.path);
    if (!file?.patch) return null;
    const index = diffLines([file.patch]);
    const { side } = current;
    const start = index.index(0, side, current.start);
    const end = index.index(0, side, current.end);
    return start === undefined || end === undefined ? null : diffSelection(file.patch)([file.path], { side, start, end });
  });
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
    if (!file.patch && !file.tooLarge) return true;
    return choices?.paths.get(file.path) ?? choices?.all ?? (diffSettings().filesCollapsed && !file.tooLarge && files().length > 3 && index > 0);
  };
  const changeCollapsed = (change: (current: Collapsed) => Collapsed) => {
    const key = displayedDiffKey();
    if (key) collapsed.update((map) => new Map(map).set(key, change(map.get(key) ?? { paths: new Map() })));
  };
  const allCollapsed = () => files().length > 0 && files().every(isCollapsed);
  const toggle = (file: PaneFile, index: number) =>
    changeCollapsed((current) => ({ ...current, paths: new Map(current.paths).set(file.path, !isCollapsed(file, index)) }));

  const rows = computed((): FileRow[] => files().flatMap((file, index) =>
    isCollapsed(file, index) || (!file.patch && !file.tooLarge) ? [{ file, kind: "header" }] : [{ file, kind: "header" }, { file, kind: "body" }]));
  const sticky = computed(() => rows().flatMap((row, index) => row.kind === "header" ? [index] : []));
  const list = signal<ListRef | null>(null);
  const viewportHeight = signal(640);
  const reveal = pending();
  const openFile = (path: string) => {
    changeCollapsed((current) => ({ ...current, paths: new Map(current.paths).set(path, false) }));
    reveal.frame(() => {
      const index = rows().findIndex((row) => row.file.path === path);
      if (index >= 0) list()?.scrollToIndex({ index, animated: false });
    });
  };
  const target = computed(() => {
    if (!list()) return null;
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
    if (key && path) openFile(path);
  });

  const showTree = () => tree().tree && files().length > 0;
  const toggleTree = () => tree.set({ tree: !tree().tree });
  const treeCommand: DiffCommand = {
    id: "diff-tree-toggle",
    label: () => tree().tree ? t("diff.hideTree") : t("diff.showTree"),
    menuLabel: () => t("diff.fileTree"),
    shortcut: shortcuts.diffTree,
    selected: () => tree().tree,
    disabled: () => files().length === 0,
    run: toggleTree,
  };
  const layoutMode = (): DiffLayout => minimumWidth() ? "stacked" : diffSettings().layout;
  const layout = layoutModes.map((value): DiffCommand => ({
    id: `diff-layout-${value}`,
    label: layoutLabels[value],
    menuLabel: () => value === "split" && minimumWidth() ? t("diff.splitNeedsWidth") : layoutLabels[value](),
    shortcut: layoutKeys[value],
    selected: () => layoutMode() === value,
    disabled: () => diffOffline() || (value === "split" && minimumWidth()),
    run: () => { if (diffSettings().layout !== value) persist(saveDiffSettings(diffEnvironment(), { layout: value })); },
  }));
  const options: DiffCommand[] = [
    { id: "diff-wrap", label: () => t("diff.wrap"), shortcut: shortcuts.diffWrap, selected: wrapLines,
      run: () => wrapOverride.set(!wrapLines()) },
    { id: "diff-whitespace", label: () => t("diff.ignoreWhitespace"), shortcut: shortcuts.diffWhitespace,
      selected: () => !fromHunks() && ignoreWhitespace(), disabled: fromHunks, run: () => whitespaceOverride.set(!ignoreWhitespace()) },
    { id: "diff-collapse-all", label: () => allCollapsed() ? t("diff.expandAll") : t("diff.collapseAll"),
      shortcut: shortcuts.diffCollapse, disabled: () => !files().length,
      run: () => changeCollapsed(() => ({ all: !allCollapsed(), paths: new Map() })) },
    treeCommand,
  ];
  const refreshCommand = { shortcut: shortcuts.refreshDiff, disabled: () => diffOffline() || !diffRequest(), run: refresh };
  keymap.bind(Object.fromEntries([...layout, ...options, refreshCommand].map((command) => [
    command.shortcut, () => { if (!searchOpen() && !command.disabled?.()) command.run(); },
  ])), { when: "notEditing" });

  return (
    <View testID="diff-panel" class="min-h-0 flex-1 flex-col">
      <If when={currentThread()}>
        {(thread) => <PanelBar testID="diff-toolbar">
          <ScopeMenu retry={() => void loadMenus("commits")} />
          <If when={scope() === "base"}><BaseMenu thread={thread()} retry={() => void loadMenus("refs")} /></If>
          <If when={selectionFallback()} else={
            <If when={stats()}>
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
            <Menu label={t("context.selectionActions")} trigger={<MenuIconTrigger icon="chat" size={24} iconSize={14}
              label={t("context.selectionActions")} testID="diff-selection-actions" />}>
              <SelectionMenu record={selection} testID="diff" />
            </Menu>
          </If>
          <Menu label={t("diff.options")} align="end" trigger={<MenuIconTrigger icon="settings" size={24} iconSize={14}
            label={t("diff.options")} testID="diff-options-trigger" />}>
            <MenuNote text={t("diff.layout")} />
            <DiffMenuItems items={layout} />
            <MenuSeparator />
            <DiffMenuItems items={options} />
          </Menu>
          <IconButton icon="file-tree" size={24} iconSize={14} label={treeCommand.label()} disabled={treeCommand.disabled?.()}
            selected={showTree()} onPress={toggleTree} testID={treeCommand.id} />
          <GitActions thread={thread()} disabled={!firstLoadFinished()} compact={props.width < 520} />
        </PanelBar>}
      </If>
      <If when={loaded()} else={
        <If when={currentThread()} else={<PanelNote centered text={t("workbench.launcher.noThread")} />}>
          {(thread) => <If when={diffError()} else={
            <If when={!availableCheckout(thread())} else={
              <If when={skeleton()}><DiffSkeleton count={stats()?.count ?? 5} /></If>
            }>
              <PanelNote text={checkoutNote(thread())} />
            </If>
          }>
            {(error) => <DiffError error={error()} retry={refresh} />}
          </If>}
        </If>
      }>
        <If when={files().length > 0} else={
          <PanelNote centered text={emptyText()} testID="diff-empty">
            <If when={(scope() === "turn" || scope() === "thread") && !fromHunks()}>
              <Txt size="small" tone="4" testID="diff-checkpoint-note">{t("diff.checkpointNote")}</Txt>
            </If>
          </PanelNote>
        }>
          <If when={loaded()?.truncated}><PanelNote text={t("diff.truncated")} /></If>
          <View class="relative min-h-0 min-w-0 flex-1 flex-row">
            <If when={showTree() && !minimumWidth()}>
              <View class="w-[180px] shrink-0 border-r border-line-1"><WorkbenchDiffFileTree files={files()} onPick={openFile} /></View>
            </If>
            <List ref={list.set} testID="workbench-diff" each={rows()} keyExtractor={(row) => `${row.kind}:${row.file.path}`}
              class="min-h-0 min-w-0 flex-1" stickyHeaderIndices={sticky()} estimatedItemSize={28} scrollbar={scrollbarTheme} smoothWheel
              onLayout={({ bounds }) => viewportHeight.set(Math.max(20, bounds.size.height - 28))}>
              {(row) => <If when={row().kind === "header"} else={
                <If when={row().file.patch} else={<LargeFileRow file={row().file} />}>
                  <DiffCode file={row().file} split={layoutMode() === "split"} viewportHeight={viewportHeight()} selection={range()} onSelection={select} />
                </If>
              }>
                <FileHeader file={row().file}
                  collapsed={isCollapsed(row().file, files().findIndex((file) => file.path === row().file.path))}
                  onToggle={() => toggle(row().file, files().findIndex((file) => file.path === row().file.path))} />
              </If>}
            </List>
            <If when={showTree() && minimumWidth()}>
              <View class="absolute inset-0">
                <Pressable shape="fill" label={t("diff.hideTree")} onPress={toggleTree}>
                  <View class="flex-1 bg-ink/10" />
                </Pressable>
              </View>
              <View class="absolute inset-y-0 left-0 w-[220px] border-r border-line-1 bg-raised shadow-lg" testID="diff-tree-overlay">
                <View class="h-7 flex-row items-center justify-between pl-3 pr-2">
                  <Txt size="small" tone="3">{tn("diff.files", files().length)}</Txt>
                  <IconButton icon="close" size={24} iconSize={14} label={t("common.close")} onPress={toggleTree} />
                </View>
                <WorkbenchDiffFileTree files={files()} onPick={(path) => { toggleTree(); openFile(path); }} />
              </View>
            </If>
          </View>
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
    <View class="flex-row items-center gap-2 px-3 py-1.5" testID="diff-error">
      <Txt size="small" tone="warning" grow>{text()}</Txt>
      <Button label={t("files.retry")} variant="outline" size="small" testID="diff-retry" disabled={diffOffline() || loading()} onPress={props.retry} />
    </View>
  );
}
