import { computed, Scroll, signal, View, type InputRef, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { ControlRow } from "../../ui/ControlRow";
import { watch } from "../../lib/reactive";
import { currentThread } from "../../store/selection";
import { projectOf, threadKey } from "../../store/session";
import type { ThreadView, WorkspaceEntryView } from "../../store/types";
import { Button } from "../../ui/Button";
import { FileIcon } from "../../ui/FileIcon";
import { FoldMark, foldRow } from "../../ui/FoldMark";
import { Icon } from "../../ui/Icon";
import { IconButton, MicroButton } from "../../ui/IconButton";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { Pressable } from "../../ui/Pressable";
import type { Tone } from "../../ui/styles";
import { RefreshButton } from "../../ui/RefreshButton";
import { SkeletonRows } from "../../ui/Skeleton";
import { SearchField } from "../../ui/TextField";
import { Txt } from "../../ui/Txt";
import { ScrollRows, VirtualRows } from "../../ui/VirtualRows";
import { failureText } from "../../shared/failures";
import { fileTreeOpen, setFileTreeOpen } from "../../shared/layout";
import { canFileBack, canFileForward, fileGoBack, fileGoForward, openFileInWorkbench } from "../../shared/panes";
import { baseName } from "../thread/paths";
import { flattenTree, gitLetter, type TreeRow } from "./fileTree";
import { collapseAll, dirs, fileCheckout, filesLoading, filesOnline, loadDir, loadFile, openSet, refreshFiles, revealFile, toggleDir, treeSearch } from "./files";
import { fileKind } from "../../store/assets";
import { openFile } from "../thread/openFile";
import { FileMenu } from "./FileItems";
import { FileActions, FileBody, FileCrumbs, FileMoreMenu, workspaceFile } from "./FileView";
import { availableCheckout, gitRevision, refreshGitState } from "./git";
import { scrollbarTheme } from "../../ui/scrollbar";

function letterTone(letter: string): Tone {
  if (letter === "A" || letter === "U") return "success";
  return letter === "D" ? "destructive" : "warning";
}

const rowInset = 8;
const indent = 16;

function EntryRow(props: { thread: ThreadView; entry: WorkspaceEntryView; depth: number; open: boolean; active: string | null; onOpen: (path: string) => void }) {
  const isDir = () => props.entry.kind === "dir";
  const letter = () => gitLetter(props.entry.git ?? null);
  return (
    <FileMenu
      subject={workspaceFile(props.entry.path)}
      dir={isDir()}
      open={isDir() ? undefined : () => openFileInWorkbench(props.entry.path, undefined, true)}
      trigger={
        <Pressable
          shape="row"
          testID={isDir() ? `file-dir-${props.entry.path}` : `file-tree-${props.entry.path}`}
          label={props.entry.path}
          expanded={isDir() ? props.open : undefined}
          selected={!isDir() && props.active === props.entry.path}
          onPress={() => {
            if (isDir()) toggleDir(props.thread, props.entry.path);
            else props.onOpen(props.entry.path);
          }}
        >
          <View class={`${foldRow} h-7 w-full flex-row items-center gap-2 pr-2`} classList={{ "opacity-45": props.entry.ignored }}
            style={{ paddingLeft: rowInset + props.depth * indent }}>
            <If when={isDir()} else={<FileIcon path={props.entry.name} />}>
              <FoldMark open={props.open}><Icon name={props.open ? "folder-open" : "folder"} tone="3" /></FoldMark>
            </If>
            <Txt size="small" tone="2" hoverTone="1" lines={1} grow>
              {props.entry.name}
            </Txt>
            <View class="w-3 shrink-0 items-center">
              <If when={letter()} else={
                <If when={isDir() && props.entry.changedInside}>
                  <View class="size-1.5 rounded-full bg-warning" />
                </If>
              }>
                {(mark) => <Txt size="small" tone={letterTone(mark())} tabular>{mark()}</Txt>}
              </If>
            </View>
          </View>
        </Pressable>
      }
    />
  );
}

function Inside(props: { depth: number; children: JSX.Element }) {
  return <View class="h-7 w-full flex-row items-center gap-2 pr-2" style={{ paddingLeft: rowInset + props.depth * indent }}>{props.children}</View>;
}

function Tree(props: { thread: ThreadView; active: string | null; onOpen: (path: string) => void }) {
  const expanded = computed(() => openSet(props.thread));
  const rows = computed(() => flattenTree(dirs(), expanded()));
  const root = () => dirs().get("");
  const unread = () => {
    if (root()?.error) return t("files.unavailable");
    return filesOnline() ? undefined : failureText("disconnected");
  };
  return (
      <If when={root()?.entries} else={
        <If when={unread()} else={<SkeletonRows look="tree" inset={rowInset} count={6} label={t("files.loading")} testID="files-loading" />}>
          {(text) => (
            <PanelNote centered text={text()} testID="files-error">
              <If when={filesOnline()}>
                <Button variant="outline" size="small" label={t("files.retry")} busy={filesLoading()} testID="files-retry" onPress={() => refreshFiles(true)} />
              </If>
            </PanelNote>
          )}
        </If>
      }>
        <If when={rows().length > 0} else={<PanelNote centered text={t("files.empty")} testID="files-empty" />}>
          <Each of={[`files:${threadKey(props.thread)}`]} key={(place) => place}>
            {(place) => (
              <ScrollRows testID="files-tree-scroll" each={rows()} keyExtractor={(row) => row.key} estimatedItemSize={28} place={place()}
                footer={
                  <If when={root()?.truncated}>
                    <View class="px-2 py-1.5">
                      <Txt size="small" tone="4">
                        {t("files.truncated")}
                      </Txt>
                    </View>
                  </If>
                }>
                {(row) => <Row thread={props.thread} row={row()} active={props.active} onOpen={props.onOpen} />}
              </ScrollRows>
            )}
          </Each>
        </If>
      </If>
  );
}

function Row(props: { thread: ThreadView; row: TreeRow; active: string | null; onOpen: (path: string) => void }) {
  const entry = () => (props.row.kind === "entry" ? props.row : undefined);
  const failed = () => (props.row.kind === "failed" ? props.row : undefined);
  return (
    <If when={entry()} else={
      <If when={failed()} else={<SkeletonRows look="tree" inset={rowInset + props.row.depth * indent} count={1} />}>
        {(row) => (
          <Inside depth={row().depth}>
            <Txt size="small" tone="3" lines={1} shrink>{t("files.unavailable")}</Txt>
            <Button size="small" label={t("files.retry")} testID={`file-retry-${row().dir}`} onPress={() => loadDir(props.thread, row().dir, true)} />
          </Inside>
        )}
      </If>
    }>
      {(row) => <EntryRow thread={props.thread} entry={row().entry} depth={row().depth} open={row().open} active={props.active} onOpen={props.onOpen} />}
    </If>
  );
}

function FileHits(props: { thread: ThreadView; onOpen: (path: string) => void }) {
  return (
    <If when={treeSearch.hits() !== null && !treeSearch.failed()} else={
      <If when={treeSearch.failed()} else={<SkeletonRows look="tree" inset={rowInset} count={6} label={t("files.searching")} testID="files-searching" />}>
        <PanelNote centered text={t("files.searchFailed")} testID="files-search-failed">
          <Button variant="outline" size="small" label={t("files.retry")} onPress={() => treeSearch.run(props.thread, treeSearch.query())} />
        </PanelNote>
      </If>
    }>
      <If when={(treeSearch.hits() ?? []).length > 0} else={<PanelNote centered text={treeSearch.searching() ? t("files.searching") : t("files.noMatch")} testID="files-no-match" />}>
        <VirtualRows each={treeSearch.hits() ?? []} keyExtractor={(hit) => hit.path} estimatedItemSize={28}>
          {(hit) => (
            <FileMenu
              subject={workspaceFile(hit().path)}
              dir={hit().kind === "dir"}
              open={hit().kind === "dir" ? undefined : () => openFileInWorkbench(hit().path, undefined, true)}
              trigger={
                <Pressable
                  shape="row"
                  label={hit().path}
                  testID={`file-hit-${hit().path}`}
                  onPress={() => {
                    if (hit().kind === "dir") {
                      revealFile(props.thread, `${hit().path}/`);
                      treeSearch.run(props.thread, "");
                    } else props.onOpen(hit().path);
                  }}
                >
                  <View class="h-7 w-full flex-row items-center gap-2 px-2">
                    <If when={hit().kind === "dir"} else={<FileIcon path={hit().path} />}>
                      <Icon name="folder" tone="3" />
                    </If>
                    <Txt size="small" tone="2" hoverTone="1" lines={1}>
                      {baseName(hit().path)}
                    </Txt>
                    <Txt size="small" tone="4" lines={1} grow>
                      {hit().path.split("/").slice(0, -1).join("/")}
                    </Txt>
                  </View>
                </Pressable>
              }
            />
          )}
        </VirtualRows>
      </If>
    </If>
  );
}

const treeWidth = 232;
const splitMinWidth = 512;

function TreePane(props: { thread: ThreadView; active: string | null; fills: boolean; shown: boolean; refresh: () => void; onOpen: (path: string) => void }) {
  const run = (value: string) => treeSearch.run(props.thread, value);
  const searching = () => treeSearch.query().trim().length > 0;
  let input: InputRef | undefined;
  return (
    <View testID="files-tree" class="h-full min-h-0 flex-col"
      classList={{ hidden: !props.shown, "min-w-0 flex-1": props.fills, "shrink-0 border-l border-line-1": !props.fills }}
      style={props.fills ? undefined : { width: treeWidth }}>
      <View class="h-10 shrink-0 flex-row items-center gap-1 pl-3 pr-2.5">
        <SearchField
          inputRef={(ref) => { input = ref; }}
          variant="plain"
          value={treeSearch.query()}
          placeholder={t("files.search")}
          testID="files-filter"
          onChange={run}
        />
        <If when={treeSearch.query()} else={
          <ControlRow height={24}>
            <RefreshButton label={t("files.refresh")} testID="files-refresh" refreshing={filesLoading()} offline={!filesOnline()} onPress={props.refresh} />
            <IconButton icon="collapse-all" label={t("files.collapseAll")} tip testID="files-collapse"
              disabled={openSet(props.thread).size === 0} onPress={() => collapseAll(props.thread)} />
          </ControlRow>
        }>
          <View class="w-6 items-center">
            <MicroButton icon="close" round tip={false} label={t("files.clearSearch")} testID="files-clear-search" onPress={() => {
              run("");
              input?.focus();
            }} />
          </View>
        </If>
      </View>
      <If when={searching()} else={<Tree thread={props.thread} active={props.active} onOpen={props.onOpen} />}>
        <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-2 pb-2">
          <FileHits thread={props.thread} onOpen={props.onOpen} />
        </Scroll>
      </If>
    </View>
  );
}

export function FilesPanel(props: { path: string | null; width: number }) {
  const doc = loadFile(() => props.path && fileKind(workspaceFile(props.path)) === "text" ? props.path : null);
  const narrow = () => props.width < splitMinWidth;
  const treeOverFile = signal(false);
  const treeShown = () => props.path === null || (narrow() ? treeOverFile() : fileTreeOpen());
  const treeFills = () => props.path === null || narrow();
  const treeMounted = computed<boolean>((last: boolean | undefined) => treeShown() || (last === true && fileTreeOpen()));
  watch(() => [fileCheckout(), filesOnline()] as const, () => refreshFiles());
  const initialRevision = gitRevision();
  watch(gitRevision, (revision) => {
    if (revision !== initialRevision) refreshFiles(true);
  });
  watch(() => [fileCheckout(), filesOnline(), props.path] as const, ([checkout, online, path]) => {
    const thread = currentThread();
    if (checkout && online && thread && path) revealFile(thread, path);
  });
  watch(computed(() => props.path), () => treeOverFile.set(false));
  const open = (path: string) => {
    treeOverFile.set(false);
    openFile({ host: null, subject: workspaceFile(path), testID: "file-tree" });
  };
  const toggleTree = () => {
    if (narrow()) treeOverFile.set(!treeOverFile());
    else setFileTreeOpen(!fileTreeOpen());
  };
  return (
    <If when={currentThread()}>
      {(thread) => (
        <View testID="files-panel" class="min-h-0 flex-1 flex-col">
          <PanelBar testID="files-bar" lead="icon">
            <IconButton
              icon="chevron-left"
              label={t("chrome.back")}
              tip
              disabled={!canFileBack()}
              onPress={fileGoBack}
              testID="files-back"
            />
            <IconButton
              icon="chevron-right"
              label={t("chrome.forward")}
              tip
              disabled={!canFileForward()}
              onPress={fileGoForward}
              testID="files-forward"
            />
            <View class="min-w-0 flex-1 flex-row pl-1">
              <If when={props.path} else={<Txt size="small" lines={1}>{projectOf(thread())?.name ?? t("workbench.files")}</Txt>}>
                {(path) => <FileCrumbs path={path()} doc={doc} />}
              </If>
            </View>
            <If when={props.path}>{(path) => <FileActions path={path()} doc={doc} />}</If>
            <FileMoreMenu thread={thread()} path={props.path} doc={doc} onOpen={open} />
            <If when={props.path}>
              <IconButton
                icon="file-tree"
                selected={treeShown()}
                label={treeShown() ? t("files.hideTree") : t("files.showTree")}
                tip
                onPress={toggleTree}
                testID="files-tree-toggle"
              />
            </If>
          </PanelBar>
          <View class="min-h-0 flex-1 flex-row">
            <If when={props.path}>
              {(path) => (
                <View class="min-h-0 min-w-0 flex-1 flex-col" classList={{ hidden: treeShown() && treeFills() }}>
                  <FileBody path={path()} doc={doc} />
                </View>
              )}
            </If>
            <If when={treeMounted()}>
              <TreePane thread={thread()} active={props.path} fills={treeFills()} shown={treeShown()} onOpen={open}
                refresh={() => {
                  refreshGitState();
                  if (!availableCheckout(thread())) refreshFiles(true);
                  if (props.path && !doc.loading()) doc.retry();
                }} />
            </If>
          </View>
        </View>
      )}
    </If>
  );
}
