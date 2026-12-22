import { computed, Scroll, View, type InputRef } from "nsh";
import { t } from "nsh/i18n";
import { Chevron } from "../../ui/motion";
import { desktopText } from "../../i18n/locale";
import { watch } from "../../lib/reactive";
import { currentThread } from "../../store/selection";
import { absolutePath, rootOf } from "../../store/session";
import type { ThreadView, WorkspaceEntryView } from "../../store/types";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { ContextMenu, MenuItem, MenuSeparator } from "../../ui/Menu";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { Pressable } from "../../ui/Pressable";
import type { Tone } from "../../ui/styles";
import { SearchField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { VirtualRows } from "../../ui/VirtualRows";
import { copyText } from "../../shared/feedback";
import { fileTreeOpen, setFileTreeOpen, workbenchMinWidth } from "../../shared/layout";
import { canFileBack, canFileForward, fileGoBack, fileGoForward, openAssetPanel, openFileInWorkbench, recentFiles } from "../../shared/panes";
import { baseName } from "../thread/paths";
import { canOpenEditor, openInEditor, hasFileManager } from "./editors";
import { flattenTree, gitLetter } from "./fileTree";
import { collapseAll, dirs, fileCheckout, homeSearch, loadFile, openSet, refreshFiles, revealFile, toggleDir, treeSearch, treeSearchOpen, type Search } from "./files";
import { fileKind } from "../../store/assets";
import { downloadFile, openFile } from "../thread/openFile";
import { FileActions, FileBody, FileCrumbs, workspaceFile } from "./FileView";
import { availableCheckout, gitRevision, refreshGitState } from "./git";
import { SelectionMenu } from "./SelectionMenu";
import { mentionRecord } from "./selection";
import { scrollbarTheme } from "../../ui/scrollbar";

function FileMenu(props: { thread: ThreadView; path: string; dir: boolean }) {
  return (
    <>
      <If when={!props.dir}>
        <MenuItem label={t("files.open")} onSelect={() => openFileInWorkbench(props.path, undefined, true)} />
        <If when={fileKind(workspaceFile(props.path)) === "html"}>
          <MenuItem label={t("files.showSource")} testID="file-tree-source" onSelect={() => openAssetPanel(workspaceFile(props.path), true)} />
        </If>
        <MenuItem label={t("files.download")} onSelect={() => void downloadFile(workspaceFile(props.path))} />
      </If>
      <If when={canOpenEditor(props.thread)}>
        <MenuItem label={t("files.openInEditor")} onSelect={() => openInEditor(props.thread, undefined, props.path)} />
      </If>
      <If when={hasFileManager(props.thread)}>
        <MenuItem label={desktopText("files.revealInFinder")} onSelect={() => openInEditor(props.thread, "finder", props.path)} />
      </If>
      <If when={canOpenEditor(props.thread)}>
        <MenuSeparator />
      </If>
      <MenuItem label={t("files.copyPath")} onSelect={() => copyText(absolutePath(props.thread, props.path), "path")} />
      <MenuItem label={t("files.copyRelativePath")} onSelect={() => copyText(props.path, "relativePath")} />
      <MenuSeparator />
      <SelectionMenu record={() => mentionRecord(props.path)} testID="file-tree" />
    </>
  );
}

function letterTone(letter: string): Tone {
  if (letter === "A" || letter === "U") return "success";
  return letter === "D" ? "destructive" : "warning";
}

function EntryRow(props: { thread: ThreadView; entry: WorkspaceEntryView; depth: number; open: boolean; active: string | null }) {
  const indent = () => 6 + props.depth * 12;
  const isDir = () => props.entry.kind === "dir";
  const letter = () => gitLetter(props.entry.git ?? null);
  const entryIcon = (): IconName => {
    if (!isDir()) return "file";
    return props.open ? "folder-open" : "folder";
  };
  return (
    <ContextMenu
      trigger={
        <Pressable
          shape="row"
          testID={isDir() ? `file-dir-${props.entry.path}` : `file-tree-${props.entry.path}`}
          label={props.entry.path}
          expanded={isDir() ? props.open : undefined}
          selected={!isDir() && props.active === props.entry.path}
          onPress={() => {
            if (!isDir()) {
              openFile({ host: null, subject: workspaceFile(props.entry.path), testID: "file-tree" });
              return;
            }
            toggleDir(props.thread, props.entry.path);
          }}
        >
          <View class="h-[26px] w-full flex-row items-center gap-1.5 pr-2" classList={{ "opacity-45": props.entry.ignored }} style={{ paddingLeft: indent() }}>
            <If when={isDir()} else={<View class="w-3" />}>
              <Chevron open={props.open} size={12} tone="4" />
            </If>
            <If when={isDir()} else={<FileIcon path={props.entry.name} size={14} />}>
              <Icon name={entryIcon()} size={14} tone="3" />
            </If>
            <Txt size="small" tone="2" hoverTone="1" lines={1} grow>
              {props.entry.name}
            </Txt>
            <If when={letter()}>
              {(mark) => (
                <Txt size="small" tone={letterTone(mark())} tabular>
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

function Tree(props: { thread: ThreadView; active: string | null }) {
  const expanded = computed(() => openSet(props.thread));
  const rows = computed(() => flattenTree(dirs(), expanded()));
  const root = () => dirs().get("");
  return (
    <If when={!root()?.error} else={<PanelNote text={t("files.unavailable")} testID="files-error" />}>
      <If when={root()?.entries} else={<PanelNote text={t("files.loading")} />}>
        <If when={rows().length > 0} else={<PanelNote text={t("files.empty")} testID="files-empty" />}>
          <VirtualRows each={rows()} keyExtractor={(row) => row.entry.path} estimatedItemSize={26}>
            {(row) => <EntryRow thread={props.thread} entry={row().entry} depth={row().depth} open={row().open} active={props.active} />}
          </VirtualRows>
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

function FileHits(props: { thread: ThreadView; search: Search }) {
  return (
    <If when={props.search.hits() !== null && !props.search.searching()} else={<PanelNote text={t("files.searching")} />}>
      <If when={(props.search.hits() ?? []).length > 0} else={<PanelNote text={t("files.noMatch")} testID="files-no-match" />}>
        <VirtualRows each={props.search.hits() ?? []} keyExtractor={(hit) => hit.path} estimatedItemSize={26}>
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
                    } else openFile({ host: null, subject: workspaceFile(hit().path), testID: "file-hit" });
                  }}
                >
                  <View class="h-[26px] w-full flex-row items-center gap-1.5 px-2">
                    <If when={hit().kind === "dir"} else={<FileIcon path={hit().path} size={14} />}>
                      <Icon name="folder" size={14} tone="3" />
                    </If>
                    <Txt size="small" tone="2" hoverTone="1" lines={1}>
                      {baseName(hit().path)}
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
        </VirtualRows>
      </If>
    </If>
  );
}

function treeTitle(thread: ThreadView): string {
  const root = rootOf(thread) ?? "";
  return root.split("/").filter(Boolean).pop() ?? t("workbench.files");
}

const treeWidth = 232;

function FileSearchField(props: {
  thread: ThreadView;
  search: Search;
  home?: boolean;
  autoFocus?: boolean;
  inputRef?: (ref: InputRef) => void;
}) {
  const run = (value: string) => props.search.run(props.thread, value);
  let input: InputRef | undefined;
  return (
    <SearchField
      inputRef={(ref) => {
        input = ref;
        props.inputRef?.(ref);
      }}
      variant={props.home ? "box" : "plain"}
      autoFocus={props.autoFocus}
      value={props.search.query()}
      placeholder={props.home ? t("files.searchHome") : t("files.search")}
      testID={props.home ? "files-home-search" : "files-filter"}
      onChange={run}
      trailing={<If when={!!props.search.query()}>
        <IconButton icon="close" size={24} iconSize={14} label={t("files.clearSearch")} testID="files-clear-search" onPress={() => {
          run("");
          input?.focus();
        }} />
      </If>}
    />
  );
}

function TreePane(props: { thread: ThreadView; active: string | null; stacked: boolean; inlineSearch: boolean; refresh: () => void }) {
  return (
    <View testID="files-tree" class="shrink-0 flex-col border-line-1"
      classList={{
        "h-full border-l": !props.stacked,
        "w-full border-b": props.stacked,
        "h-36 max-h-[40%]": props.stacked && !!props.active,
        "h-[60%]": props.stacked && !props.active,
      }}
      style={props.stacked ? undefined : { width: treeWidth }}>
      <If
        when={props.inlineSearch}
        else={
          <View class="h-8 shrink-0 flex-row items-center gap-0.5 pl-3 pr-1">
            <Txt size="small" tone="3" lines={1} grow>
              {treeTitle(props.thread)}
            </Txt>
            <IconButton
              icon="refresh"
              size={24}
              iconSize={14}
              label={t("files.refresh")}
              tip
              testID="files-refresh"
              onPress={props.refresh}
            />
            <IconButton
              icon="collapse-all"
              size={24}
              iconSize={14}
              label={t("files.collapseAll")}
              tip
              testID="files-collapse"
              onPress={() => collapseAll(props.thread)}
            />
          </View>
        }
      >
        <View class="shrink-0 px-2 pt-1.5">
          <FileSearchField thread={props.thread} search={treeSearch} autoFocus />
        </View>
      </If>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-1.5 pb-1.5">
        <If when={props.inlineSearch && treeSearch.query().trim()} else={<Tree thread={props.thread} active={props.active} />}>
          <FileHits thread={props.thread} search={treeSearch} />
        </If>
      </Scroll>
    </View>
  );
}

function FilesHome(props: { thread: ThreadView; inlineSearch: boolean }) {
  const recents = () => recentFiles();
  return (
    <Scroll scrollbar={scrollbarTheme} smoothWheel testID="files-home" class="min-h-0 flex-1" contentClass="items-center px-6 pt-12 pb-6">
      <View class="w-full max-w-[420px] gap-4">
        <If when={props.inlineSearch}>
          <FileSearchField thread={props.thread} search={homeSearch} home />
        </If>
        <If
          when={props.inlineSearch && homeSearch.query().trim()}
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
                    <Pressable shape="row" label={path()} testID={`files-recent-${path()}`} onPress={() => openFile({ host: null, subject: workspaceFile(path()), testID: "file-recent" })}>
                      <View class="h-7 w-full flex-row items-center gap-2 px-2">
                        <FileIcon path={path()} size={14} />
                        <Txt size="small" tone="2" hoverTone="1" lines={1}>
                          {baseName(path())}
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
            <FileHits thread={props.thread} search={homeSearch} />
          </View>
        </If>
      </View>
    </Scroll>
  );
}

export function FilesPanel(props: { path: string | null; width: number }) {
  const doc = loadFile(() => props.path && fileKind(workspaceFile(props.path)) === "text" ? props.path : null);
  const compact = () => props.width < treeWidth + workbenchMinWidth;
  const stacked = () => props.width < 512;
  const fullSearch = () => fileTreeOpen() && compact() && (props.path === null || treeSearchOpen());
  const search = () => treeSearchOpen() ? treeSearch : homeSearch;
  const fullResults = () => fullSearch() && search().query().trim().length > 0;
  let fullSearchInput: InputRef | undefined;
  watch(fileCheckout, () => refreshFiles());
  const initialRevision = gitRevision();
  watch(gitRevision, (revision) => {
    if (revision !== initialRevision) refreshFiles(true);
  });
  watch(() => [fileCheckout(), props.path] as const, ([checkout, path]) => {
    const thread = currentThread();
    if (checkout && thread && path) revealFile(thread, path);
  });
  const toggleSearch = () => {
    if (fullSearch() && props.path === null) {
      fullSearchInput?.focus();
      return;
    }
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
              size={24}
              iconSize={14}
              label={t("chrome.back")}
              tip
              disabled={!canFileBack()}
              onPress={fileGoBack}
              testID="files-back"
            />
            <IconButton
              icon="chevron-right"
              size={24}
              iconSize={14}
              label={t("chrome.forward")}
              tip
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
              size={24}
              iconSize={14}
              selected={treeSearchOpen() && fileTreeOpen()}
              label={t("files.search")}
              tip
              onPress={toggleSearch}
              testID="files-search"
            />
            <IconButton
              icon="file-tree"
              size={24}
              iconSize={14}
              selected={fileTreeOpen()}
              label={fileTreeOpen() ? t("files.hideTree") : t("files.showTree")}
              tip
              onPress={() => setFileTreeOpen(!fileTreeOpen())}
              testID="files-tree-toggle"
            />
          </PanelBar>
          <If when={fullSearch()}>
            <View class="shrink-0 px-3 pt-2 pb-1">
              <FileSearchField thread={thread()} search={search()} home={search() === homeSearch} autoFocus={treeSearchOpen()} inputRef={(ref) => { fullSearchInput = ref; }} />
            </View>
          </If>
          <View class="min-h-0 flex-1" classList={{ hidden: fullResults(), "flex-col-reverse": stacked(), "flex-row": !stacked() }}>
            <View class="min-h-0 min-w-0 flex-1 flex-col">
              <If when={props.path} else={<FilesHome thread={thread()} inlineSearch={!fullSearch()} />}>
                {(path) => <FileBody path={path()} doc={doc} />}
              </If>
            </View>
            <If when={fileTreeOpen()}>
              <TreePane thread={thread()} active={props.path} stacked={stacked()} inlineSearch={!fullSearch() && treeSearchOpen()}
                refresh={() => {
                  refreshGitState();
                  if (!availableCheckout(thread())) refreshFiles(true);
                  if (props.path && !doc.loading()) doc.retry();
                }} />
            </If>
          </View>
          <If when={fullResults()}>
            <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-3 pb-2">
              <FileHits thread={thread()} search={search()} />
            </Scroll>
          </If>
        </View>
      )}
    </If>
  );
}
