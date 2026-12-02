import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { currentThread, workspaceFileRead, workspaceFiles, type FileEntryView, type FileTextView } from "../../store/client";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";

const list = signal<FileEntryView[] | null>(null);
const root = signal("");
const truncated = signal(false);
const text = signal<FileTextView | null>(null);
const selected = signal<string | null>(null);
const loading = signal(false);

function baseName(path: string): string {
  const index = path.lastIndexOf("/");
  return index < 0 ? path : path.slice(index + 1);
}

function dirName(path: string): string {
  const index = path.lastIndexOf("/");
  return index < 0 ? "" : path.slice(0, index);
}

export function currentFilePath(): string | null {
  return selected();
}

export function refreshFiles() {
  const thread = currentThread();
  if (!thread) {
    list.set(null);
    return;
  }
  loading.set(true);
  workspaceFiles(thread.threadId)
    .then((view) => {
      loading.set(false);
      if (!view) return;
      root.set(view.root);
      truncated.set(view.truncated);
      list.set(view.files);
    })
    .catch(() => loading.set(false));
}

export function openFile(path: string) {
  const thread = currentThread();
  if (!thread) return;
  selected.set(path);
  text.set(null);
  workspaceFileRead(thread.threadId, path)
    .then((view) => {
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
      <View class="h-7 w-full flex-row items-center gap-1.5 px-[7px]">
        <Icon name="folder" size={12} tone="4" />
        <Txt size="small" tone={active() ? "1" : "2"} hoverTone="1" lines={1} grow>
          {baseName(props.entry.path)}
        </Txt>
        <Txt size="small" tone="4" tabular>
          {props.entry.binary ? t("files.binary") : String(props.entry.sizeBytes)}
        </Txt>
      </View>
    </Pressable>
  );
}

function Directory(props: { path: string; entries: FileEntryView[] }) {
  return (
    <View class="w-full">
      <View class="h-6 flex-row items-center px-[7px]">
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
  const folders = () => {
    const map = new Map<string, FileEntryView[]>();
    for (const entry of list() ?? []) {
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
        when={list()}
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
                  {view().binary ? t("files.binary") : t("files.bytes", { size: view().sizeBytes })}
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
