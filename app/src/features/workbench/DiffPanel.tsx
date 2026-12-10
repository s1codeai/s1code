import { computed, keymap, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { latest, watch } from "../../lib/reactive";
import { currentThread, currentTurns } from "../../store/selection";
import { isOnline, threadKey } from "../../store/session";
import { saveDiffSettings } from "../../store/settings";
import type { DiffLayout, ThreadView } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { isNarrow } from "../../ui/layout";
import { Kbd } from "../../ui/Kbd";
import { Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator, MenuTrigger, SubMenu } from "../../ui/Menu";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { PatchView, type DiffFile, type DiffLineRange, type DiffViewRef } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import { Segmented } from "../../ui/Segmented";
import type { Tone } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { searchOpen } from "../../shared/dialogs";
import { persist } from "../../shared/feedback";
import { openFileInWorkbench, selectedFile } from "../../shared/panes";
import { shortcuts } from "../../shared/shortcuts";
import { DiffCounts } from "../../shared/DiffCounts";
import { baseName } from "../thread/paths";
import {
  baseFor,
  bases,
  commit,
  diffEnvironment,
  diffRequest,
  diffSettings,
  diffScopeKey,
  emptyText,
  fromHunks,
  fullPatch,
  hasCheckpoints,
  history,
  ignoreWhitespace,
  largeFiles,
  load,
  loadLargeHere,
  loaded,
  loading,
  loadMenus,
  menuRequest,
  panelTurns,
  refs,
  requestDiffScope,
  scope,
  scopeLabel,
  totals,
  tree,
  turnId,
  whitespaceOverride,
  wrapLines,
  wrapOverride,
} from "./diff";
import { FilePanelError, FilePanelLoading } from "./FileView";
import { refreshGitState } from "./git";
import { GitActions } from "./GitActions";
import { SelectionMenu } from "./SelectionMenu";
import { diffRecord } from "./selection";
import { trackSelection } from "./selectionState";
import { CopyIconButton } from "../../shared/CopyButton";

function ScopeMenu(props: { retry: () => void }) {
  const turns = () => panelTurns();
  const commits = () => history()?.commits ?? [];
  return (
    <Menu label={t("diff.scope.label")} width="narrow" testID="diff-scope" trigger={<MenuTrigger variant="toolbar" label={scopeLabel()} testID="diff-scope-trigger" />}>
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
                label={t("diff.scope.turnNumber", { n: String(currentTurns().findIndex((turn) => turn.turnId === id()) + 1) })}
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
      <If when={scope() !== "turn" && scope() !== "thread" && !commits().length}>
        <If when={history()?.error} else={<MenuNote text={history() ? t("diff.scope.noCommits") : t("diff.loadingHistory")} />}>
          <MenuItem label={t("diff.retryHistory")} onSelect={props.retry} />
        </If>
      </If>
    </Menu>
  );
}

function BaseMenu(props: { thread: ThreadView; retry: () => void }) {
  const current = () => baseFor(props.thread) ?? loaded()?.baseRef ?? refs()?.defaultBase ?? "";
  const choose = (name: string | null) => {
    bases.update((map) => {
      const next = new Map(map);
      if (name === null) next.delete(threadKey(props.thread));
      else next.set(threadKey(props.thread), name);
      return next;
    });
  };
  return (
    <View class="min-w-0 shrink flex-row items-center">
      <Menu label={t("diff.base")} width="narrow" testID="diff-base" trigger={<MenuTrigger variant="toolbar" leading={<Txt size="small" tone="4">{t("diff.against")}</Txt>} label={current() || t("diff.auto")} testID="diff-base-trigger" />}>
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
  icon?: () => IconName;
  menuLabel?: () => string;
  disabled?: () => boolean;
  selected?: () => boolean;
};

const layoutModes: DiffLayout[] = ["stacked", "split"];
const layoutLabels: Record<DiffLayout, () => string> = {
  stacked: () => t("diff.stacked"),
  split: () => t("diff.split"),
};
const layoutIcons: Record<DiffLayout, IconName> = {
  stacked: "diff-stacked",
  split: "diff-split",
};
const layoutKeys: Record<DiffLayout, string> = {
  stacked: shortcuts.diffStacked,
  split: shortcuts.diffSplit,
};

function DiffIconControl(props: { item: DiffCommand; icon: IconName }) {
  return (
    <IconButton icon={props.icon} size={26} iconSize={14} label={props.item.label()} disabled={props.item.disabled?.()}
      selected={props.item.selected?.()} tip={{ shortcut: props.item.shortcut }} onPress={props.item.run} testID={props.item.id} />
  );
}

function DiffMenuItems(props: { items: DiffCommand[] }) {
  return (
    <Each of={props.items} key={(item) => item.id}>
      {(item) => <MenuItem label={item().menuLabel?.() ?? item().label()} checkable={item().selected !== undefined} checked={item().selected?.()}
        disabled={item().disabled?.()} trailing={<Kbd keys={item().shortcut} />} checkSlot closeOnSelect={item().selected === undefined}
        onSelect={item().run} testID={item().id} />}
    </Each>
  );
}

function DiffControls(props: { narrow: boolean; layout: DiffCommand[]; buttons: DiffCommand[] }) {
  const layoutValue = () => layoutModes.find((mode) => diffSettings().layout === mode) ?? "stacked";
  return (
    <If when={props.narrow} else={
      <View class="shrink-0 flex-row items-center gap-0.5">
        <Segmented<DiffLayout>
          label={t("diff.layout")}
          iconOnly
          value={layoutValue()}
          disabled={!isOnline(diffEnvironment())}
          options={layoutModes.map((mode) => ({
            value: mode,
            label: layoutLabels[mode](),
            icon: layoutIcons[mode],
            tooltip: <Tip label={layoutLabels[mode]()} shortcut={layoutKeys[mode]} />,
            testID: `diff-layout-${mode}`,
          }))}
          onChange={(mode) => props.layout.find((item) => item.id === `diff-layout-${mode}`)?.run()}
        />
        <View class="w-1" />
        <Each of={props.buttons} key={(item) => item.id}>
          {(item) => <If when={item().icon?.()}>{(icon) => <DiffIconControl item={item()} icon={icon()} />}</If>}
        </Each>
      </View>
    }>
      <Menu label={t("diff.options")} align="end" testID="diff-options"
        trigger={<MenuIconTrigger icon="more" size={26} iconSize={14} label={t("diff.options")} testID="diff-options-trigger" />}>
        <MenuNote text={t("diff.layout")} />
        <DiffMenuItems items={props.layout} />
        <MenuSeparator />
        <DiffMenuItems items={props.buttons} />
      </Menu>
    </If>
  );
}

const fileMarks: Record<DiffFile["status"], { letter: string; tone: Tone }> = {
  added: { letter: "A", tone: "success" },
  modified: { letter: "M", tone: "warning" },
  deleted: { letter: "D", tone: "destructive" },
  renamed: { letter: "R", tone: "warning" },
  copied: { letter: "C", tone: "success" },
};

function FileTree(props: { files: DiffFile[]; onPick: (path: string) => void; narrow: boolean }) {
  return (
    <Scroll testID="diff-tree" class="shrink-0" classList={{
      "h-full w-[180px] border-l border-line-1": !props.narrow,
      "max-h-36 border-b border-line-1": props.narrow,
    }} contentClass="p-1.5">
      <Each of={props.files} key={(file) => file.path}>
        {(file) => (
          <Pressable shape="row" label={file().path} testID={`diff-tree-${file().path}`} onPress={() => props.onPick(file().path)}>
            <View class="h-7 w-full flex-row items-center gap-1.5 px-2">
              <Txt size="small" tone="2" hoverTone="1" lines={1} grow>
                {file().path}
              </Txt>
              <Txt size="small" tone={fileMarks[file().status].tone}>
                {fileMarks[file().status].letter}
              </Txt>
            </View>
          </Pressable>
        )}
      </Each>
    </Scroll>
  );
}

function FileHeader(props: { file: DiffFile; onToggle: () => void }) {
  const label = () => props.file.collapsed ? t("diff.expandFile") : t("diff.collapseFile");
  const name = () => baseName(props.file.path);
  const folder = () => props.file.path.slice(0, -(name().length + 1));
  return (
    <View class="group h-5 w-full min-w-0 flex-row items-center gap-1 px-2 hover:bg-surface-1" testID={`diff-file-${props.file.path}`}>
      <IconButton
        icon={props.file.collapsed ? "chevron-right" : "chevron-down"}
        size={20} iconSize={14} tip label={label()} onPress={props.onToggle}
        testID={`diff-file-toggle-${props.file.path}`}
      />
      <View class="min-w-0 shrink flex-row items-center gap-1">
        <Pressable shape="line" label={props.file.path} tooltip={<Tip label={props.file.path} />} onPress={() => openFileInWorkbench(props.file.path)}>
          <Txt size="small" tone="2" hoverTone="1" lines={1}>
            {name()}
          </Txt>
        </Pressable>
        <If when={folder()}>{(path) => <Txt size="small" tone="4" lines={1} shrink>{path()}</Txt>}</If>
      </View>
      <View class="shrink-0 transition-opacity duration-100" classList={{
        "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100": !isNarrow(),
      }}>
        <CopyIconButton size={20} iconSize={14} label={t("files.copyPath")}
          testID={`diff-file-copy-${props.file.path}`} text={() => props.file.path} />
      </View>
      <Pressable shape="fill" label={label()} onPress={props.onToggle}>
        <View class="flex-1" />
        <DiffCounts added={props.file.added} removed={props.file.deleted} />
      </Pressable>
    </View>
  );
}

export function DiffPanel(props: { width: number }) {
  const range = signal<DiffLineRange | null>(null);
  const selection = () => {
    const lines = range();
    return lines ? diffRecord(fullPatch(), files().map((file) => file.path), lines) : null;
  };
  trackSelection(() => "changes", selection);
  const view = signal<DiffViewRef | null>(null);
  const files = signal<DiffFile[]>([]);
  let lastKey = "";
  let lastMenuKey = "";
  const fileListLoad = latest();
  let fileScope: string | null = null;
  let defaultCollapsed: boolean | null = null;
  let allOverride: boolean | null = null;
  let chosenPath: string | null = null;
  const collapseChoices = new Map<string, boolean>();
  const setCollapsed = (ref: DiffViewRef, file: DiffFile, collapsed: boolean) => {
    if (file.collapsed === collapsed) return file;
    if (collapsed) ref.collapseFile(file.path);
    else ref.expandFile(file.path);
    return { ...file, collapsed };
  };
  const setFileCollapsed = (file: DiffFile, collapsed: boolean) => {
    const ref = view();
    if (!ref) return;
    collapseChoices.set(file.path, collapsed);
    files.update((list) => list.map((entry) => entry.path === file.path ? setCollapsed(ref, entry, collapsed) : entry));
  };
  const openFile = (path: string) => {
    const ref = view();
    const file = files().find((entry) => entry.path === path);
    if (!ref || !file) return;
    setFileCollapsed(file, false);
    ref.scrollToFile(path);
  };
  watch(diffRequest, (target) => {
    if (!target || target.key === lastKey) return;
    lastKey = target.key;
    load(target.thread);
  });
  watch(computed(fullPatch), () => range.set(null));
  const reloadMenus = () => {
    const target = menuRequest();
    if (target) loadMenus(target);
  };
  watch(menuRequest, (target) => {
    if (!target || target.key === lastMenuKey) return;
    lastMenuKey = target.key;
    loadMenus(target);
  });
  watch(() => ({
    target: selectedFile(), patch: fullPatch(), ref: view(), key: diffScopeKey(), collapsed: diffSettings().filesCollapsed,
  }), ({ target, patch, ref, key, collapsed }) => {
    const fresh = fileListLoad();
    if (key !== fileScope || collapsed !== defaultCollapsed) {
      fileScope = key;
      defaultCollapsed = collapsed;
      allOverride = null;
      chosenPath = null;
      collapseChoices.clear();
      files.set([]);
    }
    if (!ref || !patch) {
      files.set([]);
      return;
    }
    void ref.files().then((list) => {
      if (!fresh()) return;
      const reveal = target !== chosenPath && list.some((entry) => entry.path === target);
      chosenPath = target;
      if (reveal && target) collapseChoices.set(target, false);
      files.set(list.map((file) => setCollapsed(ref, file, collapseChoices.get(file.path) ?? allOverride ?? collapsed)));
      if (reveal && target) ref.scrollToFile(target);
    }).catch((error: unknown) => {
      if (fresh()) console.error("Failed to read diff file headers", error);
    });
  });
  const refresh = () => {
    const thread = currentThread();
    if (!thread || loading()) return;
    refreshGitState(thread);
    load(thread);
  };
  const tooLarge = () => (loaded()?.files ?? []).filter((file) => file.tooLarge && largeFiles().get(file.path)?.kind !== "loaded");
  const showTree = () => tree().tree && files().length > 0;
  const narrow = () => props.width < 512;
  const allCollapsed = () => files().length > 0 && files().every((file) => file.collapsed);
  const toggleCollapsed = () => {
    const ref = view();
    if (!ref) return;
    const collapsed = !allCollapsed();
    allOverride = collapsed;
    collapseChoices.clear();
    files.update((list) => list.map((file) => setCollapsed(ref, file, collapsed)));
  };
  const layout: DiffCommand[] = layoutModes.map((value) => ({
    id: `diff-layout-${value}`,
    label: layoutLabels[value],
    shortcut: layoutKeys[value],
    selected: () => diffSettings().layout === value,
    disabled: () => !isOnline(diffEnvironment()),
    run: () => {
      if (diffSettings().layout !== value) persist(saveDiffSettings(diffEnvironment(), { layout: value }));
    },
  }));
  const refreshCommand: DiffCommand = {
    id: "diff-refresh",
    label: () => loading() ? t("diff.loading") : t("diff.refresh"),
    shortcut: shortcuts.refreshDiff,
    disabled: () => loading() || !currentThread(),
    run: refresh,
  };
  const buttons: DiffCommand[] = [
    {
      id: "diff-wrap",
      label: () => t("diff.wrap"),
      icon: () => "wrap-lines",
      shortcut: shortcuts.diffWrap,
      selected: wrapLines,
      run: () => wrapOverride.set(!wrapLines()),
    },
    {
      id: "diff-whitespace",
      label: () => t("diff.ignoreWhitespace"),
      icon: () => "ignore-whitespace",
      shortcut: shortcuts.diffWhitespace,
      selected: () => !fromHunks() && ignoreWhitespace(),
      disabled: fromHunks,
      run: () => whitespaceOverride.set(!ignoreWhitespace()),
    },
    {
      id: "diff-collapse-all",
      label: () => allCollapsed() ? t("diff.expandAll") : t("diff.collapseAll"),
      icon: () => allCollapsed() ? "expand-all" : "collapse-all",
      shortcut: shortcuts.diffCollapse,
      disabled: () => files().length === 0,
      run: toggleCollapsed,
    },
    {
      id: "diff-tree-toggle",
      label: () => tree().tree ? t("diff.hideTree") : t("diff.showTree"),
      menuLabel: () => t("diff.fileTree"),
      icon: () => "file-tree",
      shortcut: shortcuts.diffTree,
      selected: () => tree().tree,
      disabled: () => files().length === 0,
      run: () => tree.set({ tree: !tree().tree }),
    },
  ];
  keymap.bind(Object.fromEntries([...layout, ...buttons, refreshCommand].map((command) => [
    command.shortcut,
    () => {
      if (!searchOpen() && !command.disabled?.()) command.run();
    },
  ])), { when: "notEditing" });

  return (
    <View testID="diff-panel" class="min-h-0 flex-1 flex-col">
      <If when={currentThread()}>
        {(thread) => (
          <PanelBar testID="diff-toolbar">
            <View class="-ml-0.5 min-w-0 shrink flex-row items-center gap-0.5">
              <ScopeMenu retry={reloadMenus} />
              <If when={scope() === "base"}>
                <BaseMenu thread={thread()} retry={reloadMenus} />
              </If>
            </View>
            <View class="flex-1" />
            <DiffIconControl item={refreshCommand} icon="refresh" />
            <If when={selection()}>
              <Menu label={t("context.selectionActions")} trigger={<MenuIconTrigger icon="chat" label={t("context.selectionActions")} testID="diff-selection-actions" />}>
                <SelectionMenu record={selection} testID="diff" />
              </Menu>
            </If>
            <DiffControls narrow={narrow()} layout={layout} buttons={buttons} />
          </PanelBar>
        )}
      </If>
      <If when={currentThread()}>
        {(thread) => <View class="h-10 shrink-0 flex-row items-center gap-2 border-b border-line-1 pl-3 pr-2">
          <If when={totals().added + totals().removed > 0}>
            <View testID="diff-totals" class="min-w-0 shrink flex-row items-center gap-2">
              <Txt size="small" tone="3" lines={1} shrink>{tn("thread.filesChanged", loaded()?.files.length ?? 0)}</Txt>
              <DiffCounts added={totals().added} removed={totals().removed} />
            </View>
          </If>
          <View class="flex-1" />
          <View class="min-w-0 shrink flex-row justify-end"><GitActions thread={thread()} changes /></View>
        </View>}
      </If>
      <If when={loaded()} else={
        <If when={currentThread()} else={<PanelNote centered text={t("workbench.launcher.noThread")} />}>
          <FilePanelLoading label={t("diff.loading")} testID="diff-loading" />
        </If>
      }>
        {(diff) => (
          <If when={!diff().error} else={
            <FilePanelError
              text={diff().error === "notARepository" ? t("diff.notRepo") : t("diff.unavailable")}
              testID="diff-error"
              retryID="diff-retry"
              retry={diff().error === "notARepository" ? undefined : refresh}
              retrying={loading()}
            />
          }>
            <If when={fullPatch() || tooLarge().length} else={
              <PanelNote centered text={emptyText()} testID="diff-empty">
                <If when={(scope() === "turn" || scope() === "thread") && !fromHunks()}>
                  <Txt size="small" tone="4" testID="diff-checkpoint-note">
                    {t("diff.checkpointNote")}
                  </Txt>
                </If>
              </PanelNote>
            }>
              <View class="min-h-0 flex-1" classList={{ "flex-col": narrow(), "flex-row": !narrow() }}>
                <If when={showTree() && narrow()}>
                  <FileTree files={files()} onPick={openFile} narrow />
                </If>
                <View class="min-h-0 min-w-0 flex-1 flex-col">
                  <If when={diff().truncated}>
                    <PanelNote text={t("diff.truncated")} />
                  </If>
                  <Each of={tooLarge()} key={(file) => file.path}>
                    {(file) => {
                      const state = () => largeFiles().get(file().path)?.kind;
                      const label = () => state() === "error" ? t("files.retry") : t("diff.loadFile");
                      const note = () => {
                        if (state() === "error") return t("diff.unavailable");
                        if (state() === "loading") return t("diff.loading");
                        return t("diff.tooLarge");
                      };
                      return (
                        <View class="h-8 shrink-0 flex-row items-center gap-2 border-b border-line-1 px-3" testID={`diff-large-${file().path}`}>
                          <Txt size="small" tone="2" lines={1} grow>{file().path}</Txt>
                          <Txt size="small" tone={state() === "error" ? "destructive" : "4"}>
                            {note()}
                          </Txt>
                          <Pressable shape="chip" label={label()} disabled={loading() || state() === "loading"} onPress={() => loadLargeHere(file().path)}>
                            <Txt size="small" tone="2" hoverTone="1">{label()}</Txt>
                          </Pressable>
                        </View>
                      );
                    }}
                  </Each>
                  <If when={fullPatch()}>
                    <PatchView
                      testID="workbench-diff"
                      patch={fullPatch()}
                      onSelectionChange={(lines) => range.set(lines)}
                      layout={diffSettings().layout === "split" ? "split" : "unified"}
                      colorScheme={diffSettings().colorScheme}
                      softWrap={wrapLines()}
                      viewRef={(ref) => view.set(ref)}
                      renderFileHeader={(file) => <FileHeader file={file} onToggle={() => setFileCollapsed(file, !file.collapsed)} />}
                    />
                  </If>
                </View>
                <If when={showTree() && !narrow()}>
                  <FileTree files={files()} onPick={openFile} narrow={false} />
                </If>
              </View>
            </If>
          </If>
        )}
      </If>
    </View>
  );
}
