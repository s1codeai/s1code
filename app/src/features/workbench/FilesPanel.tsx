import { effect, Scroll, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread } from "../../store/selection";
import { rootOf } from "../../store/session";
import type { ThreadView, WorkspaceEntryView, SearchHitView } from "../../store/types";
import { workspaceEntries, workspaceSearch } from "../../store/workbench";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { ContextMenu, MenuItem, MenuSeparator } from "../../ui/Menu";
import { PanelBar } from "../../ui/PanelBar";
import { Pressable } from "../../ui/Pressable";
import { SearchField } from "../../ui/TextField";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { copyText } from "../../shared/feedback";
import { canFileBack, canFileForward, fileGoBack, fileGoForward, openFileInWorkbench, recentFiles } from "../../shared/panes";
import { fileTreeOpen, setFileTreeOpen } from "../../shared/layout";
import { SelectionMenu } from "./SelectionMenu";
import { mentionRecord } from "./selection";
import { openInEditor } from "./editors";
import { FileActions, FileBody, FileCrumbs, loadFile } from "./FileView";
import { gitRevision } from "./git";
import { flattenTree, gitLetter, type DirState } from "./fileTree";

const dirs = signal<Map<string, DirState>>(new Map());
const expanded = signal<Map<string, Set<string>>>(new Map());
const treeSearchOpen = signal(false);
let loadedFor: string | null = null;

const keyOf = (thread: ThreadView) => `${thread.envId}/${thread.threadId}`;

type Search = {
  query: () => string;
  hits: () => SearchHitView[] | null;
  searching: () => boolean;
  run: (thread: ThreadView, text: string) => void;
};

function createSearch(): Search {
  const query = signal("");
  const hits = signal<SearchHitView[] | null>(null);
  const searching = signal(false);
  let serial = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const run = (thread: ThreadView, text: string) => {
    query.set(text);
    if (timer !== undefined) clearTimeout(timer);
    const needle = text.trim();
    if (!needle) {
      hits.set(null);
      searching.set(false);
      return;
    }
    searching.set(true);
    timer = setTimeout(() => {
      const token = ++serial;
      workspaceSearch(thread.threadId, needle, 200, thread.envId)
        .then((view) => {
          if (token !== serial) return;
          searching.set(false);
          hits.set(view.error ? [] : view.entries);
        })
        .catch(() => {
          if (token === serial) searching.set(false);
        });
    }, 120);
  };
  return { query: () => query(), hits: () => hits(), searching: () => searching(), run };
}

const treeSearch = createSearch();
const homeSearch = createSearch();

function openSet(thread: ThreadView): Set<string> {
  return expanded().get(keyOf(thread)) ?? new Set();
}

function loadDir(thread: ThreadView, dir: string) {
  dirs.update((current) => new Map(current).set(dir, { entries: current.get(dir)?.entries ?? null, loading: true, error: null, truncated: false }));
  workspaceEntries(thread.threadId, dir, thread.envId)
    .then((view) => {
      if (loadedFor !== keyOf(thread)) return;
      dirs.update((current) =>
        new Map(current).set(dir, {
          entries: view.error ? null : view.entries,
          loading: false,
          error: view.error ?? null,
          truncated: view.truncated,
        }),
      );
      if (view.error || dir !== "") return;
      const chain = singleChain(view.entries);
      if (chain) toggleDir(thread, chain, true);
    })
    .catch(() => {
      dirs.update((current) => new Map(current).set(dir, { entries: null, loading: false, error: "internal", truncated: false }));
    });
}

function singleChain(entries: WorkspaceEntryView[]): string | null {
  const visible = entries.filter((entry) => !entry.ignored);
  return visible.length === 1 && visible[0]!.kind === "dir" ? visible[0]!.path : null;
}

export function refreshFiles(force = false) {
  const thread = currentThread();
  if (!thread) return;
  const key = keyOf(thread);
  if (!force && loadedFor === key) return;
  loadedFor = key;
  dirs.set(new Map());
  loadDir(thread, "");
  for (const dir of openSet(thread)) loadDir(thread, dir);
}

function toggleDir(thread: ThreadView, path: string, open?: boolean) {
  const key = keyOf(thread);
  const current = new Set(openSet(thread));
  const next = open ?? !current.has(path);
  if (next === current.has(path) && (!next || dirs().get(path)?.entries)) return;
  if (next) current.add(path);
  else current.delete(path);
  expanded.update((map) => new Map(map).set(key, current));
  if (next && !dirs().get(path)?.entries && !dirs().get(path)?.loading) loadDir(thread, path);
}

function revealFile(thread: ThreadView, path: string) {
  const parts = path.split("/");
  for (let index = 1; index < parts.length; index += 1) toggleDir(thread, parts.slice(0, index).join("/"), true);
}

function collapseAll(thread: ThreadView) {
  expanded.update((map) => new Map(map).set(keyOf(thread), new Set()));
}

function FileMenu(props: { thread: ThreadView; path: string; dir: boolean }) {
  const root = () => rootOf(props.thread) ?? "";
  return (
    <>
      <If when={!props.dir}>
        <MenuItem label={t("files.open")} onSelect={() => openFileInWorkbench(props.path, undefined, true)} />
      </If>
      <MenuItem label={t("files.openInEditor")} onSelect={() => openInEditor(props.thread, undefined, props.path)} />
      <MenuItem label={t("files.revealInFinder")} onSelect={() => openInEditor(props.thread, "finder", props.path)} />
      <MenuSeparator />
      <MenuItem label={t("files.copyPath")} onSelect={() => copyText(root() ? `${root()}/${props.path}` : props.path)} />
      <MenuItem label={t("files.copyRelativePath")} onSelect={() => copyText(props.path)} />
      <MenuSeparator />
      <SelectionMenu record={() => mentionRecord(props.path)} testID="file-tree" />
    </>
  );
}

function EntryRow(props: { thread: ThreadView; entry: WorkspaceEntryView; depth: number; open: boolean; active: string | null }) {
  const indent = () => 6 + props.depth * 12;
  const isDir = () => props.entry.kind === "dir";
  const letter = () => gitLetter(props.entry.git ?? null);
  return (
    <ContextMenu
      trigger={
        <Pressable
          shape="row"
          testID={isDir() ? `file-dir-${props.entry.path}` : `file-tree-${props.entry.path}`}
          label={props.entry.path}
          selected={!isDir() && props.active === props.entry.path}
          onPress={() => (isDir() ? toggleDir(props.thread, props.entry.path) : openFileInWorkbench(props.entry.path))}
        >
          <View class="h-[26px] w-full flex-row items-center gap-1.5 pr-2" classList={{ "opacity-45": props.entry.ignored }} style={{ paddingLeft: indent() }}>
            <If when={isDir()} else={<View class="w-3" />}>
              <Icon name={props.open ? "chevron-down" : "chevron-right"} size={12} tone="4" />
            </If>
            <Icon name={isDir() ? (props.open ? "folder-open" : "folder") : "file"} size={14} tone="3" />
            <Txt size="small" tone="2" hoverTone="1" lines={1} grow>
              {props.entry.name}
            </Txt>
            <If when={letter()}>
              {(mark) => (
                <Txt size="small" tone={mark() === "A" || mark() === "U" ? "success" : mark() === "D" ? "destructive" : "warning"} tabular>
                  {mark()}
                </Txt>
              )}
            </If>
            <If when={isDir() && props.entry.changedInside}>
              <View class="size-1.5 rounded-full bg-warning" />
            </If>
          </View>
        </Pressable>
      }
    >
      <FileMenu thread={props.thread} path={props.entry.path} dir={isDir()} />
    </ContextMenu>
  );
}

function Note(props: { text: string; testID?: string }) {
  return (
    <View class="p-3">
      <Txt tone="3" size="small" testID={props.testID}>
        {props.text}
      </Txt>
    </View>
  );
}

function Tree(props: { thread: ThreadView; active: string | null }) {
  const rows = () => flattenTree(dirs(), openSet(props.thread));
  const root = () => dirs().get("");
  return (
    <If when={!root()?.error} else={<Note text={t("files.unavailable")} testID="files-error" />}>
      <If when={root()?.entries} else={<Note text={t("files.loading")} />}>
        <If when={rows().length > 0} else={<Note text={t("files.empty")} testID="files-empty" />}>
          <Each of={rows()} key={(row) => row.entry.path}>
            {(row) => <EntryRow thread={props.thread} entry={row().entry} depth={row().depth} open={row().open} active={props.active} />}
          </Each>
          <If when={root()?.truncated}>
            <View class="px-2 py-1.5">
              <Txt size="small" tone="4">
                {t("files.truncated")}
              </Txt>
            </View>
          </If>
        </If>
      </If>
    </If>
  );
}

function Results(props: { thread: ThreadView; search: Search }) {
  return (
    <If when={props.search.hits() !== null && !props.search.searching()} else={<Note text={t("files.searching")} />}>
      <If when={(props.search.hits() ?? []).length > 0} else={<Note text={t("files.noMatch")} testID="files-no-match" />}>
        <Each of={props.search.hits() ?? []} key={(hit) => hit.path}>
          {(hit) => (
            <ContextMenu
              trigger={
                <Pressable
                  shape="row"
                  label={hit().path}
                  testID={`file-hit-${hit().path}`}
                  onPress={() => {
                    if (hit().kind === "dir") {
                      toggleDir(props.thread, hit().path, true);
                      setFileTreeOpen(true);
                      treeSearchOpen.set(false);
                      props.search.run(props.thread, "");
                    } else openFileInWorkbench(hit().path);
                  }}
                >
                  <View class="h-[26px] w-full flex-row items-center gap-1.5 px-2">
                    <Icon name={hit().kind === "dir" ? "folder" : "file"} size={14} tone="3" />
                    <Txt size="small" tone="2" hoverTone="1" lines={1}>
                      {hit().path.split("/").pop() ?? hit().path}
                    </Txt>
                    <Txt size="small" tone="4" lines={1} grow>
                      {hit().path}
                    </Txt>
                  </View>
                </Pressable>
              }
            >
              <FileMenu thread={props.thread} path={hit().path} dir={hit().kind === "dir"} />
            </ContextMenu>
          )}
        </Each>
      </If>
    </If>
  );
}

function workspaceName(thread: ThreadView): string {
  const root = rootOf(thread) ?? "";
  return root.split("/").filter(Boolean).pop() ?? t("workbench.files");
}

function TreePane(props: { thread: ThreadView; active: string | null }) {
  return (
    <View testID="files-tree" class="h-full w-[232px] shrink-0 flex-col border-l border-line-1">
      <If
        when={treeSearchOpen()}
        else={
          <View class="h-8 shrink-0 flex-row items-center gap-0.5 pl-3 pr-1">
            <Txt size="small" tone="3" lines={1} grow>
              {workspaceName(props.thread)}
            </Txt>
            <IconButton
              icon="refresh"
              size={24}
              iconSize={14}
              label={t("files.refresh")}
              tooltip={<Tip label={t("files.refresh")} placement="bottom" />}
              testID="files-refresh"
              onPress={() => refreshFiles(true)}
            />
            <IconButton
              icon="collapse-all"
              size={24}
              iconSize={14}
              label={t("files.collapseAll")}
              tooltip={<Tip label={t("files.collapseAll")} placement="bottom" />}
              testID="files-collapse"
              onPress={() => collapseAll(props.thread)}
            />
          </View>
        }
      >
        <View class="shrink-0 px-2 pt-1.5">
          <SearchField
            variant="plain"
            autoFocus
            value={treeSearch.query()}
            placeholder={t("files.search")}
            testID="files-filter"
            onChange={(value) => treeSearch.run(props.thread, value)}
          />
        </View>
      </If>
      <Scroll class="min-h-0 flex-1" contentClass="px-1.5 pb-1.5">
        <If when={treeSearchOpen() && treeSearch.query().trim()} else={<Tree thread={props.thread} active={props.active} />}>
          <Results thread={props.thread} search={treeSearch} />
        </If>
      </Scroll>
    </View>
  );
}

function FilesHome(props: { thread: ThreadView }) {
  const recents = () => recentFiles();
  return (
    <Scroll testID="files-home" class="min-h-0 flex-1" contentClass="items-center px-6 pt-12 pb-6">
      <View class="w-full max-w-[420px] gap-4">
        <SearchField
          value={homeSearch.query()}
          placeholder={t("files.searchHome")}
          testID="files-home-search"
          onChange={(value) => homeSearch.run(props.thread, value)}
        />
        <If
          when={homeSearch.query().trim()}
          else={
            <View class="gap-0.5">
              <If when={!fileTreeOpen()}>
                <Pressable shape="row" label={t("files.browse")} testID="files-browse" onPress={() => setFileTreeOpen(true)}>
                  <View class="h-7 w-full flex-row items-center gap-2 px-2">
                    <Icon name="folder" size={14} tone="3" />
                    <Txt size="small" tone="2" hoverTone="1">
                      {t("files.browse")}
                    </Txt>
                  </View>
                </Pressable>
              </If>
              <If when={recents().length > 0}>
                <View class="px-2 pb-1 pt-3">
                  <Txt size="small" tone="4">
                    {t("files.recents")}
                  </Txt>
                </View>
                <Each of={recents()}>
                  {(path) => (
                    <Pressable shape="row" label={path()} testID={`files-recent-${path()}`} onPress={() => openFileInWorkbench(path())}>
                      <View class="h-7 w-full flex-row items-center gap-2 px-2">
                        <Icon name="file" size={14} tone="3" />
                        <Txt size="small" tone="2" hoverTone="1" lines={1}>
                          {path().split("/").pop() ?? path()}
                        </Txt>
                        <Txt size="small" tone="4" lines={1} grow>
                          {path().split("/").slice(0, -1).join("/")}
                        </Txt>
                      </View>
                    </Pressable>
                  )}
                </Each>
              </If>
            </View>
          }
        >
          <View>
            <Results thread={props.thread} search={homeSearch} />
          </View>
        </If>
      </View>
    </Scroll>
  );
}

export function FilesPanel(props: { path: string | null }) {
  const doc = loadFile(() => props.path);
  effect(() => {
    if (currentThread()) untracked(() => refreshFiles());
  });
  effect(() => {
    if (gitRevision() > 0) untracked(() => refreshFiles(true));
  });
  effect(() => {
    const thread = currentThread();
    const path = props.path;
    if (thread && path) untracked(() => revealFile(thread, path));
  });
  const toggleSearch = () => {
    const next = !treeSearchOpen();
    treeSearchOpen.set(next);
    if (next) setFileTreeOpen(true);
  };
  return (
    <If when={currentThread()}>
      {(thread) => (
        <View testID="files-panel" class="min-h-0 flex-1 flex-col">
          <PanelBar testID="files-bar">
            <IconButton
              icon="chevron-left"
              size={28}
              iconSize={14}
              label={t("chrome.back")}
              tooltip={<Tip label={t("chrome.back")} placement="bottom" />}
              disabled={!canFileBack()}
              onPress={fileGoBack}
              testID="files-back"
            />
            <IconButton
              icon="chevron-right"
              size={28}
              iconSize={14}
              label={t("chrome.forward")}
              tooltip={<Tip label={t("chrome.forward")} placement="bottom" />}
              disabled={!canFileForward()}
              onPress={fileGoForward}
              testID="files-forward"
            />
            <If when={props.path} else={<View class="flex-1" />}>
              {(path) => (
                <>
                  <View class="min-w-0 flex-1 flex-row pl-1">
                    <FileCrumbs path={path()} />
                  </View>
                  <FileActions path={path()} doc={doc} />
                </>
              )}
            </If>
            <IconButton
              icon="search"
              size={28}
              iconSize={14}
              selected={treeSearchOpen() && fileTreeOpen()}
              label={t("files.search")}
              tooltip={<Tip label={t("files.search")} placement="bottom" />}
              onPress={toggleSearch}
              testID="files-search"
            />
            <IconButton
              icon="file-tree"
              size={28}
              iconSize={14}
              selected={fileTreeOpen()}
              label={fileTreeOpen() ? t("files.hideTree") : t("files.showTree")}
              tooltip={<Tip label={fileTreeOpen() ? t("files.hideTree") : t("files.showTree")} placement="bottom" />}
              onPress={() => setFileTreeOpen(!fileTreeOpen())}
              testID="files-tree-toggle"
            />
          </PanelBar>
          <View class="min-h-0 flex-1 flex-row">
            <View class="min-w-0 flex-1 flex-col">
              <If when={props.path} else={<FilesHome thread={thread()} />}>
                {(path) => <FileBody path={path()} doc={doc} />}
              </If>
            </View>
            <If when={fileTreeOpen()}>
              <TreePane thread={thread()} active={props.path} />
            </If>
          </View>
        </View>
      )}
    </If>
  );
}
