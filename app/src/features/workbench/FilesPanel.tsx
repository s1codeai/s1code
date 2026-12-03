import { effect, Scroll, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, projectOf, type ThreadView } from "../../store/client";
import { workspaceEntries, workspaceSearch, type WorkspaceEntryView, type WorkspaceSearchHitView } from "../../store/workbench";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { ContextMenu, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { SearchField } from "../../ui/TextField";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { copyText } from "../shell/feedback";
import { openInEditor } from "./editors";
import { openFileInWorkbench, workbenchPanes } from "../shell/state";
import { addToChat } from "./actions";
import { gitRevision } from "./git";
import { flattenTree, gitLetter, type DirState } from "./fileTree";

const dirs = signal<Map<string, DirState>>(new Map());
const expanded = signal<Map<string, Set<string>>>(new Map());
const query = signal("");
const hits = signal<WorkspaceSearchHitView[] | null>(null);
const searching = signal(false);
let loadedFor: string | null = null;
let searchSerial = 0;
let searchTimer: ReturnType<typeof setTimeout> | undefined;

const keyOf = (thread: ThreadView) => `${thread.envId}/${thread.threadId}`;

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
  if (next) current.add(path);
  else current.delete(path);
  expanded.update((map) => new Map(map).set(key, current));
  if (next && !dirs().get(path)?.entries) loadDir(thread, path);
}

function collapseAll(thread: ThreadView) {
  expanded.update((map) => new Map(map).set(keyOf(thread), new Set()));
}

function runSearch(thread: ThreadView, text: string) {
  query.set(text);
  if (searchTimer !== undefined) clearTimeout(searchTimer);
  const needle = text.trim();
  if (!needle) {
    hits.set(null);
    searching.set(false);
    return;
  }
  searching.set(true);
  searchTimer = setTimeout(() => {
    const token = ++searchSerial;
    workspaceSearch(thread.threadId, needle, 200, thread.envId)
      .then((view) => {
        if (token !== searchSerial) return;
        searching.set(false);
        hits.set(view.error ? [] : view.entries);
      })
      .catch(() => {
        if (token === searchSerial) searching.set(false);
      });
  }, 120);
}

function FileMenu(props: { thread: ThreadView; path: string; dir: boolean }) {
  const root = () => projectOf(props.thread)?.workspaceRoot ?? "";
  return (
    <>
      <If when={!props.dir}>
        <MenuItem label={t("files.open")} onSelect={() => openFileInWorkbench(props.path, undefined, true)} />
      </If>
      <MenuItem
        label={t("files.openInEditor")}
        onSelect={() => openInEditor(props.thread, undefined, props.path)}
      />
      <MenuItem
        label={t("files.revealInFinder")}
        onSelect={() => openInEditor(props.thread, "finder", props.path)}
      />
      <MenuSeparator />
      <MenuItem label={t("files.copyPath")} onSelect={() => copyText(root() ? `${root()}/${props.path}` : props.path)} />
      <MenuItem label={t("files.copyRelativePath")} onSelect={() => copyText(props.path)} />
      <MenuSeparator />
      <MenuItem label={t("files.addToChat")} onSelect={() => addToChat(`@${props.path}`)} />
    </>
  );
}

function activeFile(): string | null {
  const pane = workbenchPanes().find((candidate) => candidate.kind === "file");
  return pane?.kind === "file" ? pane.path : null;
}

function EntryRow(props: { thread: ThreadView; entry: WorkspaceEntryView; depth: number; open: boolean }) {
  const indent = () => 8 + props.depth * 14;
  const isDir = () => props.entry.kind === "dir";
  const letter = () => gitLetter(props.entry.git ?? null);
  return (
    <ContextMenu trigger={
      <Pressable
        shape="row"
        testID={isDir() ? `file-dir-${props.entry.path}` : `file-tree-${props.entry.path}`}
        label={props.entry.path}
        selected={!isDir() && activeFile() === props.entry.path}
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
    }>
      <FileMenu thread={props.thread} path={props.entry.path} dir={isDir()} />
    </ContextMenu>
  );
}

function Tree(props: { thread: ThreadView }) {
  const rows = () => flattenTree(dirs(), openSet(props.thread));
  const root = () => dirs().get("");
  return (
    <If
      when={!root()?.error}
      else={
        <View class="p-3">
          <Txt tone="3" size="small" testID="files-error">
            {t("files.unavailable")}
          </Txt>
        </View>
      }
    >
      <If
        when={root()?.entries}
        else={
          <View class="p-3">
            <Txt tone="3" size="small">
              {t("files.loading")}
            </Txt>
          </View>
        }
      >
        <If
          when={rows().length > 0}
          else={
            <View class="p-3">
              <Txt tone="3" size="small" testID="files-empty">
                {t("files.empty")}
              </Txt>
            </View>
          }
        >
          <Each of={rows()} key={(row) => row.entry.path}>
            {(row) => <EntryRow thread={props.thread} entry={row().entry} depth={row().depth} open={row().open} />}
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

function Results(props: { thread: ThreadView }) {
  return (
    <If
      when={hits() !== null && !searching()}
      else={
        <View class="p-3">
          <Txt tone="3" size="small">
            {t("files.searching")}
          </Txt>
        </View>
      }
    >
      <If
        when={(hits() ?? []).length > 0}
        else={
          <View class="p-3">
            <Txt tone="3" size="small" testID="files-no-match">
              {t("files.noMatch")}
            </Txt>
          </View>
        }
      >
        <Each of={hits() ?? []} key={(hit) => hit.path}>
          {(hit) => (
            <ContextMenu trigger={
              <Pressable
                shape="row"
                label={hit().path}
                testID={`file-hit-${hit().path}`}
                onPress={() => {
                  if (hit().kind === "dir") {
                    toggleDir(props.thread, hit().path, true);
                    runSearch(props.thread, "");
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
            }>
              <FileMenu thread={props.thread} path={hit().path} dir={hit().kind === "dir"} />
            </ContextMenu>
          )}
        </Each>
      </If>
    </If>
  );
}

export function FilesPanel() {
  effect(() => {
    currentThread()?.threadId;
    untracked(() => refreshFiles());
  });
  effect(() => {
    if (gitRevision() > 0) untracked(() => refreshFiles(true));
  });
  return (
    <If when={currentThread()}>
      {(thread) => (
        <View testID="files-panel" class="min-h-0 flex-1 flex-col">
          <View class="h-10 shrink-0 flex-row items-center gap-1 border-b border-line-1 px-1.5">
            <IconButton
              icon="refresh"
              size={26}
              iconSize={14}
              label={t("files.refresh")}
              tooltip={<Tip label={t("files.refresh")} placement="bottom" />}
              testID="files-refresh"
              onPress={() => refreshFiles(true)}
            />
            <SearchField variant="plain" value={query()} placeholder={t("files.search")} testID="files-filter" onChange={(value) => runSearch(thread(), value)} />
            <IconButton
              icon="chevron-right"
              size={26}
              iconSize={14}
              label={t("files.collapseAll")}
              tooltip={<Tip label={t("files.collapseAll")} placement="bottom" />}
              testID="files-collapse"
              onPress={() => collapseAll(thread())}
            />
          </View>
          <Scroll class="min-h-0 flex-1" contentClass="p-1.5">
            <If when={query().trim()} else={<Tree thread={thread()} />}>
              <Results thread={thread()} />
            </If>
          </Scroll>
        </View>
      )}
    </If>
  );
}
