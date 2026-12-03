import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { currentThread, projectOf } from "../../store/client";
import { Frame } from "../../ui/Frame";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { chooseWorkbenchTab, openWorkbench, selectedFile, selectWorkbenchFile, workbenchTab } from "../shell/state";
import { relativePath } from "./paths";
import type { FileChange } from "./rows";

function openChange(path?: string) {
  if (workbenchTab() !== null) {
    chooseWorkbenchTab("changes");
    if (path !== undefined) selectWorkbenchFile(path);
  } else {
    openWorkbench("changes", path);
  }
}

export function DiffCounts(props: { added: number; removed: number }) {
  return (
    <View class="shrink-0 flex-row gap-[5px]">
      <If when={props.added > 0 || props.removed === 0}>
        <Txt tone="success" tabular>
          {t("diff.added", { count: props.added })}
        </Txt>
      </If>
      <If when={props.removed > 0}>
        <Txt tone="destructive" tabular>
          {t("diff.removed", { count: props.removed })}
        </Txt>
      </If>
    </View>
  );
}

export function FileRow(props: { file: FileChange; testID?: string }) {
  const root = () => projectOf(currentThread())?.workspaceRoot;
  const selected = () => workbenchTab() === "changes" && selectedFile() === props.file.path;
  return (
    <Pressable
      shape="row"
      testID={props.testID}
      label={relativePath(props.file.path, root())}
      selected={selected()}
      onPress={() => openChange(props.file.path)}
    >
      <View class="h-7 flex-row items-center gap-2 px-[7px]">
        <Txt tone={selected() ? "1" : "2"} hoverTone="1" lines={1} grow>
          {relativePath(props.file.path, root())}
        </Txt>
        <DiffCounts added={props.file.added} removed={props.file.removed} />
      </View>
    </Pressable>
  );
}

export function FileList(props: { files: FileChange[] }) {
  return (
    <Frame kind="files" testID="file-list">
      <View class="h-7 flex-row items-center px-[7px]">
        <Txt tone="3" grow>
          {tn("thread.filesChanged", props.files.length)}
        </Txt>
        <Pressable shape="inline" label={t("thread.review")} onPress={() => openChange(props.files[0]?.path)} testID="review-files">
          <Txt tone="2" hoverTone="1">
            {t("thread.review")}
          </Txt>
        </Pressable>
      </View>
      <Each of={props.files} key={(file) => file.path}>
        {(file) => <FileRow file={file()} testID={`file-${file().path}`} />}
      </Each>
    </Frame>
  );
}
