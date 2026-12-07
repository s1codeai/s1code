import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { currentThread, currentTurns } from "../../store/selection";
import { threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Kbd } from "../../ui/Kbd";
import { Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator, MenuTrigger, SubMenu } from "../../ui/Menu";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { PatchView, type DiffFile, type DiffLineRange, type DiffViewRef } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import type { Tone } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { copyText } from "../../shared/feedback";
import { openFileInWorkbench, selectedFile } from "../../shared/panes";
import { shortcuts } from "../../shared/shortcuts";
import { DiffCounts } from "../thread/FileList";
import { baseName } from "../thread/paths";
import {
  baseFor,
  bases,
  commit,
  commits,
  diffRequest,
  emptyText,
  extra,
  fromHunks,
  fullPatch,
  hasCheckpoints,
  load,
  loadLargeHere,
  loaded,
  loading,
  loadMenus,
  options,
  panelTurns,
  refs,
  requestDiffScope,
  scope,
  scopeLabel,
  setOptions,
  totals,
  turnId,
} from "./diff";
import { refreshGitState } from "./git";
import { GitActions } from "./GitActions";
import { SelectionMenu } from "./SelectionMenu";
import { diffRecord } from "./selection";
import { trackSelection } from "./selectionState";

function ScopeMenu() {
  const turns = () => panelTurns();
  return (
    <Menu label={t("diff.scope.label")} width="narrow" testID="diff-scope" trigger={<MenuTrigger variant="inline" label={scopeLabel()} testID="diff-scope-trigger" />}>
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
      <If when={commits().length === 0 && scope() !== "turn" && scope() !== "thread"}>
        <MenuNote text={t("diff.scope.noCommits")} />
      </If>
    </Menu>
  );
}

function BaseMenu(props: { thread: ThreadView }) {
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
    <View class="min-w-0 shrink flex-row items-center gap-1">
      <Txt size="small" tone="4">
        {t("diff.against")}
      </Txt>
      <Menu label={t("diff.base")} width="narrow" testID="diff-base" trigger={<MenuTrigger variant="inline" label={current() || t("diff.auto")} testID="diff-base-trigger" />}>
        <MenuItem label={t("diff.auto")} description={refs()?.defaultBase ?? undefined} checkable checked={baseFor(props.thread) === undefined} onSelect={() => choose(null)} />
        <MenuSeparator />
        <Each of={(refs()?.branches ?? []).slice(0, 40)} key={(entry) => entry.name}>
          {(entry) => <MenuItem label={entry().name} checkable checked={baseFor(props.thread) === entry().name} onSelect={() => choose(entry().name)} />}
        </Each>
      </Menu>
    </View>
  );
}

function OptionsMenu(props: { onCollapseAll: () => void; onExpandAll: () => void; onRefresh: () => void }) {
  return (
    <Menu label={t("diff.options")} align="end" width="narrow" testID="diff-options" trigger={<MenuIconTrigger icon="more" iconSize={14} testID="diff-options-trigger" />}>
      <MenuNote text={t("diff.layout")} />
      <MenuItem label={t("diff.unified")} checkable checked={options().layout === "unified"} onSelect={() => setOptions({ layout: "unified" })} />
      <MenuItem label={t("diff.split")} checkable checked={options().layout === "split"} testID="diff-layout-split" onSelect={() => setOptions({ layout: "split" })} />
      <MenuSeparator />
      <MenuItem
        label={t("diff.ignoreWhitespace")}
        checkable
        checked={options().ignoreWhitespace}
        disabled={fromHunks()}
        onSelect={() => setOptions({ ignoreWhitespace: !options().ignoreWhitespace })}
      />
      <MenuItem label={t("diff.wrap")} checkable checked={options().wrap} onSelect={() => setOptions({ wrap: !options().wrap })} />
      <MenuSeparator />
      <MenuItem label={t("diff.collapseAll")} onSelect={props.onCollapseAll} />
      <MenuItem label={t("diff.expandAll")} onSelect={props.onExpandAll} />
      <MenuItem label={t("diff.refresh")} trailing={<Kbd keys={shortcuts.refreshDiff} />} onSelect={props.onRefresh} />
    </Menu>
  );
}

function statusLetter(status: string): string {
  if (status === "added" || status === "untracked") return "A";
  if (status === "deleted") return "D";
  if (status === "renamed") return "R";
  return "M";
}

function statusTone(status: string): Tone {
  if (status === "added") return "success";
  return status === "deleted" ? "destructive" : "warning";
}

function FileTree(props: { files: DiffFile[]; onPick: (path: string) => void }) {
  return (
    <View testID="diff-tree" class="h-full w-[220px] shrink-0 border-l border-line-1 p-1.5">
      <Each of={props.files} key={(file) => file.path}>
        {(file) => (
          <Pressable shape="row" label={file().path} testID={`diff-tree-${file().path}`} onPress={() => props.onPick(file().path)}>
            <View class="h-7 w-full flex-row items-center gap-1.5 px-2">
              <Txt size="small" tone="2" hoverTone="1" lines={1} grow>
                {baseName(file().path)}
              </Txt>
              <Txt size="small" tone={statusTone(file().status)}>
                {statusLetter(file().status)}
              </Txt>
            </View>
          </Pressable>
        )}
      </Each>
    </View>
  );
}

function FileHeader(props: { file: DiffFile; onToggle: () => void }) {
  return (
    <View class="h-8 w-full flex-row items-center gap-1.5 px-2.5" testID={`diff-file-${props.file.path}`}>
      <Pressable shape="inline" label={props.file.collapsed ? t("diff.expandFile") : t("diff.collapseFile")} onPress={props.onToggle}>
        <Icon name={props.file.collapsed ? "chevron-right" : "chevron-down"} size={12} tone="3" />
      </Pressable>
      <Pressable shape="inline" label={props.file.path} onPress={() => openFileInWorkbench(props.file.path)}>
        <Txt size="small" tone="2" hoverTone="1" lines={1}>
          {props.file.path}
        </Txt>
      </Pressable>
      <IconButton icon="copy" size={24} iconSize={14} label={t("files.copyPath")} onPress={() => copyText(props.file.path)} />
      <View class="flex-1" />
      <DiffCounts added={props.file.added} removed={props.file.deleted} />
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
  let view: DiffViewRef | undefined;
  let lastKey = "";
  const files = signal<DiffFile[]>([]);
  watch(diffRequest, (target) => {
    if (!target || target.key === lastKey) return;
    lastKey = target.key;
    load(target.thread);
  });
  watch(currentThread, (thread) => {
    if (thread) loadMenus(thread);
  });
  watch(() => ({ target: selectedFile(), patch: fullPatch() }), ({ target, patch }) => {
    if (!view || patch.length === 0) return;
    view.files().then((list) => files.set(list)).catch(() => {});
    if (target) view.scrollToFile(target);
  });
  const refresh = () => {
    const thread = currentThread();
    if (!thread) return;
    lastKey = "";
    refreshGitState(thread);
    load(thread);
    loadMenus(thread);
  };
  const tooLarge = () => (loaded()?.files ?? []).filter((file) => file.tooLarge && !extra().has(file.path));
  const showTree = () => options().tree && props.width >= 520 && files().length > 0;
  return (
    <View testID="diff-panel" class="min-h-0 flex-1 flex-col">
      <If when={currentThread()}>
        {(thread) => (
          <PanelBar>
            <ScopeMenu />
            <If when={scope() === "base"}>
              <BaseMenu thread={thread()} />
            </If>
            <View class="flex-1" />
            <If when={totals().added + totals().removed > 0}>
              <View testID="diff-totals">
                <DiffCounts added={totals().added} removed={totals().removed} />
              </View>
            </If>
            <IconButton icon="refresh" iconSize={14} label={t("diff.refresh")} tip={{ shortcut: shortcuts.refreshDiff }} onPress={refresh} testID="diff-refresh" />
            <If when={selection()}>
              <Menu label={t("context.selectionActions")} trigger={<MenuIconTrigger icon="chat" label={t("context.selectionActions")} testID="diff-selection-actions" />}>
                <SelectionMenu record={selection} testID="diff" />
              </Menu>
            </If>
            <OptionsMenu
              onRefresh={refresh}
              onCollapseAll={() => files().forEach((file) => view?.collapseFile(file.path))}
              onExpandAll={() => files().forEach((file) => view?.expandFile(file.path))}
            />
            <IconButton
              icon="file-tree"
              iconSize={14}
              selected={options().tree}
              label={options().tree ? t("diff.hideTree") : t("diff.showTree")}
              tip
              onPress={() => setOptions({ tree: !options().tree })}
              testID="diff-tree-toggle"
            />
          </PanelBar>
        )}
      </If>
      <If when={currentThread()}>
        {(thread) => <View class="shrink-0 items-end border-b border-line-1 px-2 py-1">
          <View class="w-[240px] max-w-full"><GitActions thread={thread()} changes /></View>
        </View>}
      </If>
      <If
        when={!loading() || loaded() !== null}
        else={<PanelNote centered text={t("files.loading")} />}
      >
        <If
          when={!loaded()?.error}
          else={<PanelNote centered text={loaded()?.error === "notARepository" ? t("diff.notRepo") : t("diff.unavailable")} testID="diff-error" />}
        >
          <If
            when={fullPatch().length > 0 || tooLarge().length > 0}
            else={
              <PanelNote centered text={emptyText()} testID="diff-empty">
                <If when={(scope() === "turn" || scope() === "thread") && !fromHunks()}>
                  <Txt size="small" tone="4" testID="diff-checkpoint-note">
                    {t("diff.checkpointNote")}
                  </Txt>
                </If>
              </PanelNote>
            }
          >
            <View class="min-h-0 flex-1 flex-row">
              <View class="min-h-0 min-w-0 flex-1 flex-col">
                <Each of={tooLarge()} key={(file) => file.path}>
                  {(file) => (
                    <View class="h-8 shrink-0 flex-row items-center gap-2 border-b border-line-1 px-3" testID={`diff-large-${file().path}`}>
                      <Txt size="small" tone="2" lines={1} grow>
                        {file().path}
                      </Txt>
                      <Txt size="small" tone="4">
                        {t("diff.tooLarge")}
                      </Txt>
                      <Pressable shape="chip" label={t("diff.loadFile")} onPress={() => loadLargeHere(file().path)}>
                        <Txt size="small" tone="2" hoverTone="1">
                          {t("diff.loadFile")}
                        </Txt>
                      </Pressable>
                    </View>
                  )}
                </Each>
                <If when={fullPatch().length > 0}>
                  <PatchView
                    testID="workbench-diff"
                    patch={fullPatch()}
                    onSelectionChange={(lines) => range.set(lines)}
                    layout={options().layout === "split" && props.width >= 640 ? "split" : "unified"}
                    softWrap={options().wrap}
                    viewRef={(ref) => {
                      view = ref;
                      ref.files().then((list) => files.set(list)).catch(() => {});
                      const target = selectedFile();
                      if (target) ref.scrollToFile(target);
                    }}
                    renderFileHeader={(file) => <FileHeader file={file} onToggle={() => view?.toggleFile(file.path)} />}
                  />
                </If>
              </View>
              <If when={showTree()}>
                <FileTree files={files()} onPick={(path) => view?.scrollToFile(path)} />
              </If>
            </View>
          </If>
        </If>
      </If>
    </View>
  );
}
