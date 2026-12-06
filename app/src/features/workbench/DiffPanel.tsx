import { effect, signal, Storage, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { currentItemIds, currentThread, currentTurns, item } from "../../store/selection";
import { rootOf } from "../../store/session";
import type { ItemView, ThreadView, DiffScope as GitScope, GitCommitView, GitDiffFileView, GitDiffOptions, GitRefsView } from "../../store/types";
import { gitCommits, gitDiff, gitRefs } from "../../store/workbench";
import { Icon } from "../../ui/Icon";
import { Kbd } from "../../ui/Kbd";
import { DiffCounts } from "../thread/FileList";
import { IconButton } from "../../ui/IconButton";
import { Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator, MenuTrigger, SubMenu } from "../../ui/Menu";
import { PatchView, type DiffFile, type DiffLineRange, type DiffViewRef } from "../../ui/PatchView";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { copyText } from "../../shared/feedback";
import { openFileInWorkbench, selectedFile } from "../../shared/panes";
import { gitRevision, refreshGit } from "./git";
import { turnPatch, turnsWithEdits, type PatchEdit } from "./patch";
import { PanelBar } from "../../ui/PanelBar";

import { SelectionMenu } from "./SelectionMenu";
import { diffRecord } from "./selection";
import { trackSelection } from "./selectionState";

export type DiffScope = "base" | "uncommitted" | "turn" | "thread" | "commit";

type Options = { layout: "unified" | "split"; ignoreWhitespace: boolean; wrap: boolean; tree: boolean };
type Loaded = { patch: string; files: GitDiffFileView[]; baseRef: string | null; error: string | null };

const optionsKey = "diff-options";
const scope = signal<DiffScope>("base");
const turnId = signal<string | null>(null);
const commit = signal<GitCommitView | null>(null);
const bases = signal<Map<string, string>>(new Map());
const options = signal<Options>({ layout: "unified", ignoreWhitespace: true, wrap: false, tree: false });
const loaded = signal<Loaded | null>(null);
const loading = signal(false);
const refs = signal<GitRefsView | null>(null);
const commits = signal<GitCommitView[]>([]);
const extra = signal<Map<string, string>>(new Map());
let serial = 0;
let restored = false;

const keyOf = (thread: ThreadView) => `${thread.envId}/${thread.threadId}`;

export function requestDiffScope(next: DiffScope, turn: string | null = null) {
  scope.set(next);
  turnId.set(turn);
}

function setOptions(change: Partial<Options>) {
  const next = { ...options(), ...change };
  options.set(next);
  Storage.setItem(optionsKey, JSON.stringify(next)).catch(() => {});
}

function restoreOptions() {
  if (restored) return;
  restored = true;
  Storage.getItem(optionsKey)
    .then((saved) => {
      if (!saved) return;
      const value = JSON.parse(saved) as Partial<Options>;
      options.set({ ...options(), ...value });
    })
    .catch(() => {});
}

function edits(): PatchEdit[] {
  return currentItemIds()
    .map((id) => item(id))
    .filter((value): value is ItemView => value !== undefined && value.kind === "editDiff" && value.status === "completed")
    .map((value) => ({ path: value.newPath ?? value.path, turnId: value.turnId, hunks: value.hunks }));
}

function baseFor(thread: ThreadView): string | undefined {
  return bases().get(keyOf(thread));
}

function panelTurns(): string[] {
  const edited = new Set(turnsWithEdits(edits()));
  return currentTurns()
    .filter((turn) => (turn.checkpointFiles ? turn.checkpointFiles.length > 0 : edited.has(turn.turnId)))
    .map((turn) => turn.turnId);
}

function chosenTurn(): string | null {
  return turnId() ?? currentTurns().at(-1)?.turnId ?? null;
}

function hunkSignature(turn: string | null): string {
  return edits()
    .filter((edit) => edit.turnId === turn)
    .map((edit) => `${edit.path}:${JSON.stringify(edit.hunks)}`)
    .join(",");
}

function hasCheckpoints(): boolean {
  return currentTurns().some((turn) => turn.checkpointFiles != null);
}

function fromHunks(): boolean {
  if (scope() !== "turn") return false;
  const chosen = chosenTurn();
  return chosen === null || currentTurns().find((turn) => turn.turnId === chosen)?.checkpointFiles == null;
}

function request(thread: ThreadView, path?: string): GitDiffOptions {
  return {
    scope: scope() as GitScope,
    base: scope() === "base" ? baseFor(thread) : undefined,
    commit: scope() === "commit" ? commit()?.sha : undefined,
    turnId: scope() === "turn" ? chosenTurn() ?? undefined : undefined,
    ignoreWhitespace: options().ignoreWhitespace,
    path,
  };
}

function load(thread: ThreadView) {
  const token = ++serial;
  extra.set(new Map());
  if (fromHunks()) {
    const chosen = chosenTurn();
    loaded.set({ patch: chosen ? turnPatch(edits(), chosen, rootOf(thread)) : "", files: [], baseRef: null, error: null });
    loading.set(false);
    return;
  }
  loading.set(true);
  gitDiff(thread.threadId, request(thread), thread.envId)
    .then((view) => {
      if (token !== serial) return;
      loading.set(false);
      const missing = view.error === "notFound" && (scope() === "turn" || scope() === "thread");
      loaded.set({ patch: missing ? "" : view.patch, files: missing ? [] : view.files, baseRef: view.baseRef ?? null, error: missing ? null : view.error ?? null });
    })
    .catch(() => {
      if (token !== serial) return;
      loading.set(false);
      loaded.set({ patch: "", files: [], baseRef: null, error: "internal" });
    });
}

function loadLarge(thread: ThreadView, path: string) {
  const token = serial;
  gitDiff(thread.threadId, request(thread, path), thread.envId)
    .then((view) => {
      if (token === serial && !view.error && view.patch.length > 0) extra.update((current) => new Map(current).set(path, view.patch));
    })
    .catch(() => {});
}

function loadMenus(thread: ThreadView) {
  gitRefs(thread.threadId, thread.envId).then((view) => refs.set(view)).catch(() => {});
  gitCommits(thread.threadId, baseFor(thread), thread.envId).then((view) => commits.set(view.commits)).catch(() => {});
}

function fullPatch(): string {
  const base = loaded()?.patch ?? "";
  const added = [...extra().values()].join("");
  return base + added;
}

function scopeLabel(): string {
  if (scope() === "uncommitted") return t("diff.scope.uncommitted");
  if (scope() === "turn") return turnId() ? t("diff.scope.turn") : t("diff.scope.latestTurn");
  if (scope() === "thread") return t("diff.scope.thread");
  if (scope() === "commit") return commit()?.short ?? t("diff.scope.commit");
  return t("diff.scope.base");
}

function emptyText(): string {
  if (scope() === "uncommitted") return t("diff.empty.uncommitted");
  if (scope() === "turn") return t("diff.empty.turn");
  if (scope() === "thread") return t("diff.empty.thread");
  if (scope() === "commit") return t("diff.empty.commit");
  return t("diff.empty.base", { base: loaded()?.baseRef ?? "base" });
}

function totals(): { added: number; removed: number } {
  const files = loaded()?.files ?? [];
  if (files.length > 0) return files.reduce((sum, file) => ({ added: sum.added + file.additions, removed: sum.removed + file.deletions }), { added: 0, removed: 0 });
  let added = 0;
  let removed = 0;
  for (const line of fullPatch().split("\n")) {
    if (line.startsWith("+") && !line.startsWith("+++")) added += 1;
    else if (line.startsWith("-") && !line.startsWith("---")) removed += 1;
  }
  return { added, removed };
}

function ScopeMenu(props: { thread: ThreadView }) {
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
      <If when={props.thread && commits().length === 0 && scope() !== "turn" && scope() !== "thread"}>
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
      if (name === null) next.delete(keyOf(props.thread));
      else next.set(keyOf(props.thread), name);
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
    <Menu label={t("diff.options")} align="end" width="narrow" testID="diff-options" trigger={<MenuIconTrigger icon="more" size={28} iconSize={14} testID="diff-options-trigger" />}>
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
      <MenuItem label={t("diff.refresh")} trailing={<Kbd keys="mod+r" />} onSelect={props.onRefresh} />
    </Menu>
  );
}

function statusLetter(status: string): string {
  if (status === "added" || status === "untracked") return "A";
  if (status === "deleted") return "D";
  if (status === "renamed") return "R";
  return "M";
}

function FileTree(props: { files: DiffFile[]; onPick: (path: string) => void }) {
  return (
    <View testID="diff-tree" class="h-full w-[220px] shrink-0 border-l border-line-1 p-1.5">
      <Each of={props.files} key={(file) => file.path}>
        {(file) => (
          <Pressable shape="row" label={file().path} testID={`diff-tree-${file().path}`} onPress={() => props.onPick(file().path)}>
            <View class="h-7 w-full flex-row items-center gap-1.5 px-2">
              <Txt size="small" tone="2" hoverTone="1" lines={1} grow>
                {file().path.split("/").pop() ?? file().path}
              </Txt>
              <Txt size="small" tone={file().status === "added" ? "success" : file().status === "deleted" ? "destructive" : "warning"}>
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
  restoreOptions();
  let view: DiffViewRef | undefined;
  let lastKey = "";
  const files = signal<DiffFile[]>([]);
  effect(() => {
    const thread = currentThread();
    const key = [
      thread?.threadId,
      scope(),
      turnId(),
      commit()?.sha,
      thread ? baseFor(thread) : undefined,
      options().ignoreWhitespace,
      gitRevision(),
      fromHunks() ? hunkSignature(chosenTurn()) : "",
      scope() === "turn" || scope() === "thread" ? currentTurns().map((turn) => turn.checkpointFiles?.length ?? -1).join(",") : "",
    ].join("|");
    if (!thread || key === lastKey) return;
    lastKey = key;
    untracked(() => load(thread));
  });
  effect(() => {
    const thread = currentThread();
    if (thread) untracked(() => loadMenus(thread));
  });
  effect(() => {
    const target = selectedFile();
    const patch = fullPatch();
    if (!view || patch.length === 0) return;
    untracked(() => {
      view?.files().then((list) => files.set(list)).catch(() => {});
      if (target) view?.scrollToFile(target);
    });
  });
  const refresh = () => {
    const thread = currentThread();
    if (!thread) return;
    lastKey = "";
    refreshGit(thread);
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
            <ScopeMenu thread={thread()} />
            <If when={scope() === "base"}>
              <BaseMenu thread={thread()} />
            </If>
            <View class="flex-1" />
            <If when={totals().added + totals().removed > 0}>
              <View testID="diff-totals">
                <DiffCounts added={totals().added} removed={totals().removed} />
              </View>
            </If>
            <IconButton icon="refresh" size={28} iconSize={14} label={t("diff.refresh")} tooltip={<Tip label={t("diff.refresh")} shortcut="mod+r" placement="bottom" />} onPress={refresh} testID="diff-refresh" />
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
              size={28}
              iconSize={14}
              selected={options().tree}
              label={options().tree ? t("diff.hideTree") : t("diff.showTree")}
              tooltip={<Tip label={options().tree ? t("diff.hideTree") : t("diff.showTree")} placement="bottom" />}
              onPress={() => setOptions({ tree: !options().tree })}
              testID="diff-tree-toggle"
            />
          </PanelBar>
        )}
      </If>
      <If
        when={!loading() || loaded() !== null}
        else={
          <View class="items-center p-6">
            <Txt size="small" tone="3">
              {t("files.loading")}
            </Txt>
          </View>
        }
      >
        <If
          when={!loaded()?.error}
          else={
            <View class="items-center p-6">
              <Txt size="small" tone="3" testID="diff-error">
                {loaded()?.error === "notARepository" ? t("diff.notRepo") : t("diff.unavailable")}
              </Txt>
            </View>
          }
        >
          <If
            when={fullPatch().length > 0 || tooLarge().length > 0}
            else={
              <View class="items-center p-6">
                <Txt size="small" tone="3" testID="diff-empty">
                  {emptyText()}
                </Txt>
                <If when={(scope() === "turn" || scope() === "thread") && !fromHunks()}>
                  <Txt size="small" tone="4" testID="diff-checkpoint-note">
                    {t("diff.checkpointNote")}
                  </Txt>
                </If>
              </View>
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
                      <Pressable shape="chip" label={t("diff.loadFile")} onPress={() => loadLarge(currentThread()!, file().path)}>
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
