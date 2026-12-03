import { computed, effect, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import {
  currentThread,
  currentThreadId,
  workspaceFileRead,
  workspaceFiles,
  type FailureCode,
  type FileEntryView,
  type FileTextView,
} from "../../store/client";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Pressable } from "../../ui/Pressable";
import { SearchField } from "../../ui/TextField";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { reveal } from "../shell/feedback";
import { clearFileTarget, selectedFileTarget } from "../shell/state";
import { buildTreeRows, formatBytes, type TreeRow } from "./fileTree";

const list = signal<FileEntryView[] | null>(null);
const root = signal("");
const truncated = signal(false);
const listError = signal<FailureCode | null>(null);
const loadingList = signal(false);
const loadedThreadId = signal<string | null>(null);

const selected = signal<string | null>(null);
const highlightLine = signal<number | null>(null);
const text = signal<FileTextView | null>(null);
const loadingFile = signal(false);
const query = signal("");
const collapsed = signal<Set<string>>(new Set());

let listSerial = 0;
let fileSerial = 0;

function resetForThread(threadId: string | null) {
  loadedThreadId.set(threadId);
  list.set(null);
  root.set("");
  truncated.set(false);
  listError.set(null);
  loadingList.set(false);
  selected.set(null);
  highlightLine.set(null);
  text.set(null);
  loadingFile.set(false);
  query.set("");
  collapsed.set(new Set());
}

export function refreshFiles(force = false) {
  const thread = currentThread();
  if (!thread) {
    resetForThread(null);
    return;
  }
  if (!force && loadedThreadId() === thread.threadId && (list() !== null || loadingList())) return;
  if (loadedThreadId() !== thread.threadId) resetForThread(thread.threadId);
  const token = ++listSerial;
  const threadId = thread.threadId;
  loadingList.set(true);
  listError.set(null);
  workspaceFiles(threadId, thread.envId)
    .then((view) => {
      if (token !== listSerial || currentThreadId() !== threadId) return;
      loadingList.set(false);
      if (view.error) {
        listError.set(view.error);
        list.set(null);
        return;
      }
      root.set(view.root);
      truncated.set(view.truncated);
      list.set(view.files);
    })
    .catch(() => {
      if (token !== listSerial) return;
      loadingList.set(false);
      listError.set("internal");
    });
}

export function openFile(path: string, line?: number) {
  const thread = currentThread();
  if (!thread) return;
  const token = ++fileSerial;
  const threadId = thread.threadId;
  selected.set(path);
  highlightLine.set(line ?? null);
  text.set(null);
  loadingFile.set(true);
  workspaceFileRead(threadId, path, thread.envId)
    .then((view) => {
      if (token !== fileSerial || currentThreadId() !== threadId) return;
      loadingFile.set(false);
      if (view.path === path) text.set(view);
    })
    .catch(() => {
      if (token !== fileSerial) return;
      loadingFile.set(false);
    });
}

function toggleDir(path: string) {
  collapsed.update((current) => {
    const next = new Set(current);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    return next;
  });
}

function TreeRowView(props: { row: TreeRow }) {
  const indent = () => 8 + props.row.depth * 16;
  if (props.row.kind === "dir") {
    const dir = props.row;
    return (
      <Pressable shape="row" testID={`file-dir-${dir.path}`} label={dir.path} onPress={() => toggleDir(dir.path)}>
        <View class="h-7 w-full flex-row items-center gap-1.5 pr-2" style={{ paddingLeft: indent() }}>
          <Icon name={dir.open ? "chevron-down" : "chevron-right"} size={12} tone="4" />
          <Icon name={dir.open ? "folder-open" : "folder"} size={13} tone="3" />
          <Txt size="small" tone="2" hoverTone="1" lines={1} grow>
            {dir.name}
          </Txt>
        </View>
      </Pressable>
    );
  }
  const file = props.row;
  const active = () => selected() === file.path;
  return (
    <Pressable
      shape="row"
      testID={`file-tree-${file.path}`}
      label={file.path}
      selected={active()}
      onPress={() => openFile(file.path)}
    >
      <View class="h-7 w-full flex-row items-center gap-1.5 pr-2" style={{ paddingLeft: indent() + 18 }}>
        <Icon name="file" size={13} tone={active() ? "2" : "4"} />
        <Txt size="small" tone={active() ? "1" : "2"} hoverTone="1" lines={1} grow>
          {file.name}
        </Txt>
        <Txt size="small" tone="4" tabular>
          {file.entry.binary ? t("files.binary") : formatBytes(file.entry.sizeBytes)}
        </Txt>
      </View>
    </Pressable>
  );
}

function FileTree() {
  const rows = computed(() => buildTreeRows(list() ?? [], query(), collapsed()));
  return (
    <View class="min-h-0 flex-1 flex-col">
      <View class="h-9 shrink-0 flex-row items-center gap-1 border-b border-line-1 px-2">
        <SearchField
          variant="plain"
          value={query()}
          placeholder={t("files.filter")}
          testID="files-filter"
          onChange={(value) => query.set(value)}
        />
        <IconButton
          icon="refresh"
          size={24}
          iconSize={14}
          label={t("files.refresh")}
          tooltip={<Tip label={t("files.refresh")} placement="bottom" />}
          testID="files-refresh"
          onPress={() => refreshFiles(true)}
        />
      </View>
      <Scroll class="min-h-0 flex-1" contentClass="p-1.5">
        <If
          when={!loadingList()}
          else={
            <View class="p-3">
              <Txt tone="3" size="small">
                {t("files.loading")}
              </Txt>
            </View>
          }
        >
          <If
            when={!listError()}
            else={
              <View class="p-3">
                <Txt tone="3" size="small" testID="files-error">
                  {t("files.unavailable")}
                </Txt>
              </View>
            }
          >
            <If
              when={rows().length > 0}
              else={
                <View class="p-3">
                  <Txt tone="3" size="small" testID="files-empty">
                    {query().trim() ? t("files.noMatch") : t("files.empty")}
                  </Txt>
                </View>
              }
            >
              <Each of={rows()} key={(row) => `${row.kind}:${row.path}`}>
                {(row) => <TreeRowView row={row()} />}
              </Each>
              <If when={truncated()}>
                <View class="px-2 py-1.5">
                  <Txt size="small" tone="4">
                    {t("files.truncated")}
                  </Txt>
                </View>
              </If>
            </If>
          </If>
        </If>
      </Scroll>
    </View>
  );
}

function FileViewer(props: { showBack: boolean }) {
  const path = () => selected() ?? "";
  const lines = computed(() => {
    const view = text();
    if (!view || view.binary || view.error) return [];
    const normalized = view.text.endsWith("\n") ? view.text.slice(0, -1) : view.text;
    return normalized.length === 0 ? [] : normalized.split("\n");
  });
  const revealFile = () => {
    const base = root();
    if (base && path()) reveal(`${base}/${path()}`);
  };
  return (
    <View testID="file-viewer" class="min-h-0 flex-1 flex-col">
      <View class="h-9 shrink-0 flex-row items-center gap-1.5 border-b border-line-1 px-2">
        <If when={props.showBack}>
          <IconButton
            icon="back"
            size={24}
            iconSize={14}
            label={t("files.back")}
            tooltip={<Tip label={t("files.back")} placement="bottom" />}
            testID="files-back"
            onPress={() => {
              selected.set(null);
              highlightLine.set(null);
              text.set(null);
            }}
          />
        </If>
        <Txt size="small" tone="2" lines={1} grow testID="file-viewer-path">
          {path()}
        </Txt>
        <If when={text()}>
          {(view) => (
            <Txt size="small" tone="4" tabular>
              {view().binary ? t("files.binary") : formatBytes(view().sizeBytes)}
            </Txt>
          )}
        </If>
        <If when={root()}>
          <IconButton
            icon="external"
            size={24}
            iconSize={14}
            label={t("settings.workspace.reveal")}
            tooltip={<Tip label={t("settings.workspace.reveal")} placement="bottom" />}
            testID="files-reveal"
            onPress={revealFile}
          />
        </If>
      </View>
      <Scroll class="min-h-0 flex-1" testID="file-viewer-scroll">
        <If
          when={!loadingFile()}
          else={
            <View class="p-3">
              <Txt size="small" tone="3">
                {t("files.loading")}
              </Txt>
            </View>
          }
        >
          <If when={text()}>
            {(view) => (
              <If
                when={!view().error}
                else={
                  <View class="p-3">
                    <Txt size="small" tone="3" testID="file-read-error">
                      {t("files.readFailed")}
                    </Txt>
                  </View>
                }
              >
                <If
                  when={!view().binary}
                  else={
                    <View class="p-3">
                      <Txt size="small" tone="3" testID="file-binary">
                        {t("files.binaryBody")}
                      </Txt>
                    </View>
                  }
                >
                  <View class="w-full py-2" testID="file-text">
                    <Each of={lines()} key="index">
                      {(line, index) => {
                        const lineNo = () => index() + 1;
                        const active = () => highlightLine() === lineNo();
                        return (
                          <View
                            class="w-full flex-row items-start px-3"
                            classList={{ "bg-surface-3": active() }}
                            testID={active() ? `file-line-${lineNo()}` : undefined}
                          >
                            <View class="min-w-8 shrink-0 items-end pr-3">
                              <Txt size="code" tone={active() ? "2" : "4"} tabular>
                                {String(lineNo())}
                              </Txt>
                            </View>
                            <Txt size="code" tone={active() ? "1" : "2"} grow>
                              {line() || " "}
                            </Txt>
                          </View>
                        );
                      }}
                    </Each>
                  </View>
                  <If when={view().truncated}>
                    <View class="border-t border-line-1 px-3 py-2">
                      <Txt size="small" tone="4">
                        {t("files.truncated")}
                      </Txt>
                    </View>
                  </If>
                </If>
              </If>
            )}
          </If>
        </If>
      </Scroll>
    </View>
  );
}

export function FilesPanel(props: { wide: boolean }) {
  effect(() => {
    const id = currentThreadId();
    if (id !== loadedThreadId()) refreshFiles(true);
  });
  effect(() => {
    const target = selectedFileTarget();
    if (!target) return;
    openFile(target.path, target.line);
    clearFileTarget();
  });
  return (
    <View testID="files-panel" class="min-h-0 flex-1 flex-row">
      <If
        when={props.wide}
        else={
          <If when={selected() !== null} else={<FileTree />}>
            <FileViewer showBack />
          </If>
        }
      >
        <View class="h-full w-[240px] shrink-0 border-r border-line-1">
          <FileTree />
        </View>
        <View class="min-h-0 min-w-0 flex-1">
          <If
            when={selected() !== null}
            else={
              <View class="items-center p-6">
                <Txt size="small" tone="3">
                  {t("files.selectPrompt")}
                </Txt>
              </View>
            }
          >
            <FileViewer showBack={false} />
          </If>
        </View>
      </If>
    </View>
  );
}
