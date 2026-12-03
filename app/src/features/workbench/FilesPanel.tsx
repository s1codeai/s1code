import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThreadId, workspaceFileRead, workspaceFiles, type FileListView, type FileTextView } from "../../store/client";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";

type FileEntryView = FileListView["files"][number];

const list = signal<FileEntryView[] | null>(null);
const truncated = signal(false);
const text = signal<FileTextView | null>(null);
const selected = signal<string | null>(null);
let activeThreadId: string | null = null;
let filesRequest = 0;
let fileRequest = 0;

function baseName(path: string): string {
  const index = path.lastIndexOf("/");
  return index < 0 ? path : path.slice(index + 1);
}

function dirName(path: string): string {
  const index = path.lastIndexOf("/");
  return index < 0 ? "" : path.slice(0, index);
}

function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(bytes >= 10 * 1024 ? 0 : 1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(bytes >= 10 * 1024 * 1024 ? 0 : 1)} MB`;
}

export function currentFilePath(): string | null {
  return selected();
}

export function resetFiles(threadId: string | null) {
  if (threadId === activeThreadId) return;
  activeThreadId = threadId;
  filesRequest += 1;
  fileRequest += 1;
  list.set(null);
  truncated.set(false);
  selected.set(null);
  text.set(null);
}

export function refreshFiles() {
  const threadId = currentThreadId();
  resetFiles(threadId);
  if (!threadId) return;
  const token = ++filesRequest;
  workspaceFiles(threadId)
    .then((view) => {
      if (token !== filesRequest || currentThreadId() !== threadId) return;
      if (!view) {
        list.set(null);
        truncated.set(false);
        return;
      }
      truncated.set(view.truncated);
      list.set(view.files);
    })
    .catch(() => {
      if (token !== filesRequest || currentThreadId() !== threadId) return;
      list.set(null);
      truncated.set(false);
    });
}

export function openFile(path: string) {
  const threadId = currentThreadId();
  if (!threadId) return;
  const token = ++fileRequest;
  selected.set(path);
  text.set(null);
  workspaceFileRead(threadId, path)
    .then((view) => {
      if (token !== fileRequest || currentThreadId() !== threadId || selected() !== path) return;
      if (view && view.path === path) text.set(view);
    })
    .catch(() => undefined);
}

function FileRow(props: { entry: FileEntryView }) {
  const active = () => selected() === props.entry.path;
  return (
    <Pressable
      shape="row"
      testID={`file-tree-${props.entry.path}`}
      label={props.entry.path}
      selected={active()}
      onPress={() => openFile(props.entry.path)}
    >
      <View class="h-7 w-full flex-row items-center gap-1.5 pl-5 pr-[7px]">
        <Txt size="small" tone={active() ? "1" : "2"} hoverTone="1" lines={1} grow>
          {baseName(props.entry.path)}
        </Txt>
        <Txt size="small" tone="4" tabular>
          {props.entry.binary ? t("files.binary") : formatSize(props.entry.sizeBytes)}
        </Txt>
      </View>
    </Pressable>
  );
}

function Directory(props: { path: string; entries: FileEntryView[] }) {
  return (
    <View class="w-full">
      <View class="h-6 flex-row items-center gap-1.5 px-[7px]">
        <Icon name="folder" size={12} tone="4" />
        <Txt size="small" tone="4" lines={1}>
          {props.path || "/"}
        </Txt>
      </View>
      <Each of={props.entries} key={(entry) => entry.path}>
        {(entry) => <FileRow entry={entry()} />}
      </Each>
    </View>
  );
}

export function FilesPanel() {
  const entries = () => list() ?? [];
  const folders = () => {
    const map = new Map<string, FileEntryView[]>();
    for (const entry of entries()) {
      const dir = dirName(entry.path);
      const bucket = map.get(dir);
      if (bucket) bucket.push(entry);
      else map.set(dir, [entry]);
    }
    return Array.from(map.entries());
  };
  return (
    <View testID="files-panel" class="w-full">
      <If
        when={entries().length > 0}
        else={
          <View class="p-3">
            <Txt tone="3" size="small" testID="files-empty">
              {t("files.empty")}
            </Txt>
          </View>
        }
      >
        <View class="border-b border-line-1 p-1.5">
          <Each of={folders()} key={(entry) => entry[0]}>
            {(entry) => <Directory path={entry()[0]} entries={entry()[1]} />}
          </Each>
          <If when={truncated()}>
            <View class="px-2 py-1">
              <Txt size="small" tone="4">
                {t("files.truncated")}
              </Txt>
            </View>
          </If>
        </View>
        <If when={text()}>
          {(view) => (
            <View class="w-full">
              <View class="flex-row items-center gap-2 px-3 pt-2">
                <Txt size="small" tone="2" lines={1} grow>
                  {view().path}
                </Txt>
                <Txt size="small" tone="4">
                  {view().binary ? t("files.binary") : view().sizeBytes < 1024 ? t("files.bytes", { size: view().sizeBytes }) : formatSize(view().sizeBytes)}
                </Txt>
              </View>
              <If
                when={!view().binary}
                else={
                  <View class="p-3">
                    <Txt size="small" tone="3">
                      {t("files.binaryBody")}
                    </Txt>
                  </View>
                }
              >
                <View class="px-3 py-2">
                  <Txt size="code" tone="2" testID="file-text">
                    {view().text}
                  </Txt>
                </View>
              </If>
              <If when={view().truncated}>
                <View class="px-3 pb-2">
                  <Txt size="small" tone="4">
                    {t("files.truncated")}
                  </Txt>
                </View>
              </If>
            </View>
          )}
        </If>
      </If>
    </View>
  );
}
